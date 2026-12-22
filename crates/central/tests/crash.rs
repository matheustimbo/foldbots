//! The service killed with SIGKILL at every step of its work, one run per step, then started
//! again: nothing it acknowledged is lost, nothing is applied twice, no `seq` is given twice.
//!
//! The steps come from the service itself: the start of each unit of work, the moment before its
//! commit, the moment after, and the moment its events and its reply left (`central::Step`). So
//! the points are counted, not timed. A second test kills from outside, after each frame a
//! client receives, while the core is anywhere.
//!
//! SIGKILL ends the process, not the machine: what this shows about the disk is that the store
//! recovers from a write-ahead log cut anywhere, not that the disk kept what it was told to.

mod support;

use client_contract::*;
use rustix::process::Signal;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;
use support::client::*;
use support::process::{Install, Process};
use support::*;

/// Never reached, but it takes the pauses out of the lab's scripts.
const NEVER: &str = "18446744073709551615";
/// Runs at the same time: each is two or three processes that mostly wait for the disk.
fn together() -> usize {
    std::thread::available_parallelism().map_or(4, |cores| cores.get().clamp(4, 24))
}

/// The owner's side of the run: it survives every crash of the service, and sends again what was
/// not acknowledged.
struct Owner {
    install: Install,
    service: Process,
    /// None after the connection broke, until the service is back.
    client: Option<Client>,
    client_id: Option<ClientId>,
    /// Every event seen, by `seq`.
    seen: BTreeMap<u64, Value>,
    /// Every command acknowledged, in order.
    acknowledged: Vec<CommandEnvelope>,
    kill_after_frames: Option<usize>,
    frames: usize,
    crashes: usize,
}

struct Lost;

impl Owner {
    async fn new(kill_at: &str, kill_after_frames: Option<usize>) -> Self {
        let install = Install::new();
        let service = install.start(&["--lab", "--lab-kill-at", kill_at]).await;
        let mut owner = Self {
            install,
            service,
            client: None,
            client_id: None,
            seen: BTreeMap::new(),
            acknowledged: vec![],
            kill_after_frames,
            frames: 0,
            crashes: 0,
        };
        if owner.greet().await.is_err() {
            owner.recover().await;
        }
        owner
    }

    /// Connects and says hello. Fails when the service ends meanwhile.
    async fn greet(&mut self) -> Result<(), Lost> {
        let addr = self.service.addr.ok_or(Lost)?;
        let socket = open(addr, Some(&protocols("owner")), None).await;
        self.client = Some(Client::over(socket.map_err(|_| Lost)?));
        let hello = envelope(Command::Hello(Hello {
            contract_version: CONTRACT_VERSION,
        }));
        match self.exchange(&hello).await? {
            Reply::Welcome(w) => {
                let known = self.client_id.get_or_insert(w.client_id.clone());
                assert_eq!(*known, w.client_id, "another client after a crash");
                Ok(())
            }
            other => panic!("not welcomed: {other:?}"),
        }
    }

    /// The next frame, with every event checked against all that came before it.
    async fn next(&mut self) -> Result<ServiceFrame, Lost> {
        let client = self.client.as_mut().ok_or(Lost)?;
        let Ok(frame) = client.next().await else {
            self.client = None;
            return Err(Lost);
        };
        if let ServiceFrame::Event(e) = &frame {
            let value = serde_json::to_value(e).expect("json");
            let newest = self.seen.keys().next_back().copied().unwrap_or(0);
            assert!(e.seq.0 > newest, "seq {} was given before", e.seq.0);
            self.seen.insert(e.seq.0, value);
        }
        self.frames += 1;
        if self.kill_after_frames == Some(self.frames) {
            self.service.signal(Signal::KILL);
        }
        Ok(frame)
    }

    async fn exchange(&mut self, sent: &CommandEnvelope) -> Result<Reply, Lost> {
        let client = self.client.as_mut().ok_or(Lost)?;
        let text = serde_json::to_string(sent).expect("json");
        if client.try_send(text).await.is_err() {
            self.client = None;
            return Err(Lost);
        }
        loop {
            match self.next().await? {
                ServiceFrame::Reply(r) if r.command_id == sent.command_id => return Ok(r.reply),
                _ => {}
            }
        }
    }

    /// Starts the service again, and checks that all it acknowledged is still so.
    async fn recover(&mut self) {
        let status = soon(self.service.child.wait()).await.expect("ended");
        assert!(!status.success(), "it stopped on its own");
        self.crashes += 1;
        self.client = None;
        self.service = self.install.start(&["--lab", "--lab-kill-at", NEVER]).await;
        assert!(self.greet().await.is_ok(), "it does not come back");
        let Ok(Reply::StateRead(state)) = self.exchange(&envelope(Command::ReadState)).await else {
            panic!("no state after a crash");
        };
        let newest = self.seen.keys().next_back().copied().unwrap_or(0);
        assert!(state.position.0 >= newest, "an event that was sent is gone");
        for sent in self.acknowledged.clone() {
            let again = self.exchange(&sent).await.ok();
            assert_eq!(again, Some(ALREADY), "an acknowledged command is gone");
        }
    }

    /// Sends a command until it is acknowledged, and says whether it was a repeat that was.
    async fn command(&mut self, command: Command) {
        let sent = envelope(command);
        let mut resent = false;
        loop {
            match self.exchange(&sent).await {
                Ok(reply) => {
                    // A resend may find that the first one was applied before the crash.
                    let fits = reply == ACCEPTED || (resent && reply == ALREADY);
                    assert!(fits, "{reply:?} to {sent:?}");
                    self.acknowledged.push(sent);
                    return;
                }
                Err(Lost) => {
                    self.recover().await;
                    resent = true;
                }
            }
        }
    }

    async fn read(&mut self, command: Command) -> Reply {
        loop {
            match self.exchange(&envelope(command.clone())).await {
                Ok(reply) => return reply,
                Err(Lost) => self.recover().await,
            }
        }
    }

    async fn state(&mut self) -> StateRead {
        match self.read(Command::ReadState).await {
            Reply::StateRead(state) => state,
            other => panic!("not a state: {other:?}"),
        }
    }

    async fn page(&mut self) -> Vec<Message> {
        let read = Command::ReadMessages(ReadMessages {
            channel_id: ch("ch_bento"),
            before: None,
        });
        match self.read(read).await {
            Reply::MessagesRead(page) => page.messages.to_vec(),
            other => panic!("not a page: {other:?}"),
        }
    }

    /// Reads until the bot has nothing left to do: `count` of its messages ended.
    async fn replies(&mut self, count: usize) -> Vec<Message> {
        loop {
            let page = self.page().await;
            let of_bot = |m: &&Message| matches!(m.author, Author::Bot(_));
            let written: Vec<Message> = page.iter().filter(of_bot).cloned().collect();
            let ended = |m: &Message| m.state != MessageState::Writing;
            if written.len() >= count && written.iter().all(ended) {
                return page;
            }
            // Something is still to come: an event says when.
            if self.next().await.is_err() {
                self.recover().await;
            }
        }
    }

    /// Every kind of command that changes something, every kind of work of a bot.
    async fn run(&mut self) {
        // The seed's "Good morning" is the first message of the bot.
        self.command(post("ch_bento", "hello")).await;
        self.replies(2).await;
        self.command(post("ch_bento", "ask")).await;
        let request = loop {
            let state = self.state().await;
            if let Some(request) = state.requests.first() {
                break request.request_id.clone();
            }
            if self.next().await.is_err() {
                self.recover().await;
            }
        };
        let read = Command::ReadRequest(ReadRequest {
            request_id: request.clone(),
        });
        let Reply::RequestRead(read) = self.read(read).await else {
            panic!("not a request");
        };
        self.command(answer(&request, approve(&read.approval_token)))
            .await;
        let page = self.replies(3).await;
        let last = page.last().expect("a message").message_id.clone();
        self.command(mark("ch_bento", &last)).await;
        self.command(Command::RenameBot(RenameBot {
            bot_id: bento(),
            name: text("Benny"),
        }))
        .await;
        self.command(post("ch_bento", "fail")).await;
        self.replies(4).await;
        self.command(post("ch_bento", "bye")).await;
        self.replies(5).await;

        let state = self.state().await;
        assert_eq!(state.bots[0].name.as_str(), "Benny");
        assert_eq!(state.channels[0].read_up_to, Some(last));
        assert!(state.requests.is_empty());
        let read = Command::ReadEndedRequests(ReadEndedRequests {
            channel_id: ch("ch_bento"),
            before: None,
        });
        let Reply::EndedRequestsRead(ended) = self.read(read).await else {
            panic!("not a page of requests");
        };
        assert_eq!(ended.requests.len(), 1);
        assert_eq!(ended.requests[0].request.request_id, request);
    }

    /// Stops the service. A kill that comes while it stops is a crash like any other.
    async fn stop(&mut self) {
        loop {
            self.client = None;
            // It may have been killed after the last thing the run did.
            if self.service.child.try_wait().expect("asked").is_none() {
                self.service.signal(Signal::TERM);
            }
            if soon(self.service.child.wait())
                .await
                .expect("ended")
                .success()
            {
                return;
            }
            self.recover().await;
        }
    }

    /// The bot's last reply ends before the service records that the bot has the message, so a
    /// stop between the two leaves that one delivery, and no other, for the next start. The bot
    /// then gets it again, and what is judged after this shows that it did nothing twice.
    async fn settle(&mut self, at: &str) {
        let store = self.install.store();
        let left = |only: &str| count(&store, &format!("SELECT count(*) FROM deliveries {only}"));
        let mut pause = Duration::from_millis(20);
        let started = std::time::Instant::now();
        while left("") > 0 {
            let last = left("WHERE json_extract(body, '$.Message.text') = 'bye'");
            assert_eq!((left(""), last), (1, 1), "{at}: an older delivery is left");
            assert!(started.elapsed() < HANG, "{at}: it is never taken");
            self.service = self.install.start(&["--lab", "--lab-kill-at", NEVER]).await;
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(5));
            self.stop().await;
        }
    }

    /// Judges what the service left on the disk. Says whether it crashed on the way.
    async fn judge(mut self, at: &str) -> bool {
        self.stop().await;
        assert!(self.crashes <= 1, "{at}: it crashed on its own");
        self.settle(at).await;
        let store = self.install.store();
        let count = |sql: &str| count(&store, sql);
        for (what, sql, expected) in [
            (
                "each post once",
                "SELECT count(*) FROM messages WHERE command_id IS NOT NULL",
                4,
            ),
            // One for each of the four posts but `ask`, one for the answer, and the seed's.
            (
                "one reply each",
                "SELECT count(*) FROM messages WHERE bot_id = 'bot_bento'",
                5,
            ),
            (
                "none being written",
                "SELECT count(*) FROM messages WHERE state = 'writing'",
                0,
            ),
            (
                "one request, answered once",
                "SELECT count(*) FROM requests WHERE resolution IS NOT NULL",
                1,
            ),
            ("one request", "SELECT count(*) FROM requests", 1),
            (
                "the request at its place, for good",
                "SELECT count(*) FROM requests JOIN messages ON message_id = summary ->> '$.place.after'
                 WHERE messages.text = 'ask' AND summary ->> '$.kind' = 'runCommand'",
                1,
            ),
            (
                "a reason for every failure",
                "SELECT count(*) FROM messages WHERE (state = 'failed') <> (failure IS NOT NULL)",
                0,
            ),
            (
                "one resolution",
                "SELECT count(*) FROM events WHERE json_extract(event, '$.type') = 'botRequestResolved'",
                1,
            ),
            (
                "nothing left to deliver",
                "SELECT count(*) FROM deliveries",
                0,
            ),
            (
                "seq without a hole or a repeat",
                "SELECT (SELECT seq FROM space) - count(*) + (SELECT min(seq) - 1 FROM events) FROM events",
                0,
            ),
            (
                "a whole file",
                "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'",
                0,
            ),
        ] {
            assert_eq!(count(sql), expected, "{at}: {what}");
        }
        // What the client was told is what the store says happened.
        let sql = rusqlite::Connection::open(&store).expect("the store");
        for (seq, seen) in &self.seen {
            let (at_time, event): (String, String) = sql
                .query_row(
                    "SELECT at, event FROM events WHERE seq = ?1",
                    [*seq as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap_or_else(|e| panic!("{at}: event {seq} is gone: {e}"));
            let event: Value = serde_json::from_str(&event).expect("json");
            assert_eq!(
                (&seen["at"], &seen["event"]),
                (&Value::from(at_time), &event)
            );
        }
        for sent in &self.acknowledged {
            let outcome: String = sql
                .query_row(
                    "SELECT outcome FROM commands WHERE command_id = ?1",
                    [&sent.command_id.0],
                    |r| r.get(0),
                )
                .unwrap_or_else(|e| panic!("{at}: a command is gone: {e}"));
            assert_eq!(outcome, "accepted", "{at}");
        }
        self.crashes == 1
    }
}

/// Runs `each` for 1, 2, 3 and so on, several at a time, until it says no crash came. Returns
/// how many crashed.
async fn until_none<F>(each: impl Fn(usize) -> F) -> usize
where
    F: Future<Output = bool> + Send + 'static,
{
    let mut running = tokio::task::JoinSet::new();
    let (mut next, mut crashed, mut over) = (1, 0, false);
    loop {
        while !over && running.len() < together() {
            running.spawn(each(next));
            next += 1;
        }
        match running.join_next().await {
            None => return crashed,
            Some(ran) => match ran.expect("a run") {
                true => crashed += 1,
                false => over = true,
            },
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "hundreds of processes: run it with `mise run central`"]
async fn a_kill_at_any_step_loses_nothing_and_repeats_nothing() {
    let crashed = until_none(|step| async move {
        let mut owner = Owner::new(&step.to_string(), None).await;
        owner.run().await;
        owner.judge(&format!("step {step}")).await
    })
    .await;
    println!("{crashed} kill points");
    assert!(crashed >= 200, "only {crashed} kill points");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "hundreds of processes: run it with `mise run central`"]
async fn a_kill_from_outside_after_any_frame_loses_nothing_and_repeats_nothing() {
    let crashed = until_none(|frame| async move {
        let mut owner = Owner::new(NEVER, Some(frame)).await;
        owner.run().await;
        owner.judge(&format!("frame {frame}")).await
    })
    .await;
    println!("{crashed} kills from outside");
    assert!(crashed >= 40, "only {crashed} kills");
}
