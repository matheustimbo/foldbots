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

use crate::support;

use client_contract::*;
use rustix::process::Signal;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;
use support::client::*;
use support::device::{Call, Machine, assert_refused, key_of, pair_body, paired, posted, token_of};
use support::http::try_say;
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
    /// What every start of the service has beside the lab and the step.
    args: &'static [&'static str],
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

fn lab<'a>(args: &[&'a str], kill_at: &'a str) -> Vec<&'a str> {
    [&["--lab", "--lab-kill-at", kill_at], args].concat()
}

impl Owner {
    async fn new(kill_at: &str, kill_after_frames: Option<usize>) -> Self {
        Self::with(&[], kill_at, kill_after_frames).await
    }

    async fn with(
        args: &'static [&'static str],
        kill_at: &str,
        kill_after_frames: Option<usize>,
    ) -> Self {
        let install = Install::new();
        // The store is made before the service runs: the steps that a test counts are the service's own.
        drop(central::Store::open(&install.store(), central::Clock::system()).expect("a store"));
        support::device::authorise(&install.store(), &["owner"]);
        let service = install.start(&lab(args, kill_at)).await;
        let mut owner = Self {
            install,
            args,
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
        let socket = open(addr, "owner").await;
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
        self.service = self.install.start(&lab(self.args, NEVER)).await;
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
        self.judge_told(at);
        self.crashes == 1
    }

    /// What the client was told is what the store says happened.
    fn judge_told(&self, at: &str) {
        let store = self.install.store();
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
    }

    // ---------- tasks ----------

    /// The tasks of the bot that ended, or that did not, the oldest first.
    async fn tasks(&mut self, ended: bool) -> Vec<Task> {
        let read = Command::ReadTasks(ReadTasks {
            bot_id: None,
            ended,
            before: None,
        });
        match self.read(read).await {
            Reply::TasksRead(page) => page.tasks.to_vec(),
            other => panic!("not a page of tasks: {other:?}"),
        }
    }

    /// Reads until so many tasks ended.
    async fn ended(&mut self, count: usize) {
        while self.tasks(true).await.len() < count {
            if self.next().await.is_err() {
                self.recover().await;
            }
        }
    }

    /// Every way a task of the lab goes.
    async fn run_tasks(&mut self) {
        let scripts = ["task", "task-cut", "task-limit", "task-fail"];
        for (ended, script) in (1..).zip(scripts) {
            self.command(post("ch_bento", script)).await;
            self.ended(ended).await;
        }
        for (ended, script) in (5..).zip(["task-left", "task-hold"]) {
            self.command(post("ch_bento", script)).await;
            let task = loop {
                let left = suspended_for(SuspendReason::StepsLeft);
                match &self.tasks(false).await[..] {
                    [task] if script == "task-hold" || task.state == left => {
                        break task.task_id.clone();
                    }
                    _ => {}
                }
                if self.next().await.is_err() {
                    self.recover().await;
                }
            };
            self.command(Command::CancelTask(CancelTask { task_id: task }))
                .await;
            self.ended(ended).await;
        }
    }

    async fn judge_tasks(mut self, at: &str) -> bool {
        let tasks = self.tasks(true).await;
        let ends: Vec<_> = tasks
            .iter()
            .map(|task| {
                let done = task.steps.iter().filter(|s| s.done_at.is_some()).count();
                (task.attempt, done, task.outcome.clone().expect("ended"))
            })
            .collect();
        let failed = TaskOutcome::Failed(FailedTask {
            why: TaskFailure::BotFailed,
            said_why: Some(false),
        });
        let expected = [
            (1, 4, TaskOutcome::Done),
            (2, 4, TaskOutcome::Done),
            (1, 4, TaskOutcome::Done),
            (3, 2, failed),
            (1, 2, TaskOutcome::Cancelled),
            (1, 0, TaskOutcome::Cancelled),
        ];
        assert_eq!(ends, expected, "{at}");
        assert_eq!(self.tasks(false).await, [], "{at}");
        // The engine takes the last word to stop.
        loop {
            self.stop().await;
            let store = self.install.store();
            if count(&store, "SELECT count(*) FROM deliveries") == 0 {
                break;
            }
            self.service = self.install.start(&lab(self.args, NEVER)).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(self.crashes <= 1, "{at}: it crashed on its own");
        let store = self.install.store();
        for (what, sql, expected) in [
            ("no turn without an end", "SELECT count(*) FROM turns", 0),
            // One reply for each of the four that did not fail and were not held, one cut by the kill included.
            (
                "no work twice",
                "SELECT count(*) FROM messages WHERE text LIKE 'I did %'",
                4,
            ),
            // The new tries are one of the cut one, one of the limited one, and two of the failed one.
            ("each try once", "SELECT sum(turns) FROM tasks", 6 + 4),
            (
                "one end each",
                "SELECT count(*) FROM events WHERE event ->> '$.type' = 'taskChanged'
                   AND event ->> '$.task.state.state' = 'finished'",
                6,
            ),
        ] {
            assert_eq!(count(&store, sql), expected, "{at}: {what}");
        }
        self.judge_told(at);
        self.crashes == 1
    }
}

impl Owner {
    /// How the last message ended, and its files once none is on its way.
    async fn files(&mut self) -> (MessageState, Vec<MessageFile>) {
        loop {
            let page = self.page().await;
            let last = page.last().expect("a message");
            let read = Command::ReadMessageFiles(ReadMessageFiles {
                channel_id: ch("ch_bento"),
                message_id: last.message_id.clone(),
            });
            let Reply::MessageFilesRead(read) = self.read(read).await else {
                panic!("no files");
            };
            assert_eq!(last.file_count.unwrap_or(0) as usize, read.files.len());
            if read.files.iter().all(|f| f.state != FileState::Coming) {
                return (last.state.clone(), read.files.to_vec());
            }
            if self.next().await.is_err() {
                self.recover().await;
            }
        }
    }

    /// A bot shows a picture, and one that is not there.
    async fn run_files(&mut self) {
        for (count, script) in (2..).zip(["picture", "no-picture"]) {
            self.command(post("ch_bento", script)).await;
            self.replies(count).await;
            let (ended, files) = self.files().await;
            let states: Vec<_> = files.iter().map(|f| f.state.clone()).collect();
            let expected = match script {
                "picture" => FileState::Ready,
                _ => FileState::Missing,
            };
            // A message that the kill cut may have ended before its picture.
            let cut = self.crashes > 0 && ended == MessageState::Failed && states.is_empty();
            assert!(
                cut || states == [expected],
                "{script}: {ended:?} {states:?}"
            );
        }
    }

    async fn judge_files(mut self, at: &str) -> bool {
        self.stop().await;
        assert!(self.crashes <= 1, "{at}: it crashed on its own");
        let store = self.install.store();
        for (what, sql, expected) in [
            ("a file twice", "SELECT count(*) > 2 FROM files", 0),
            (
                "words without the file they stand for",
                "SELECT count(*) FROM messages WHERE text LIKE '%Four tiles%'
                   AND ord NOT IN (SELECT message_ord FROM files)",
                0,
            ),
            (
                "a file is ready when its bytes are there, and only then",
                "SELECT count(*) FROM files LEFT JOIN file_bytes USING (ord)
                 WHERE (state = 'ready') <> (bytes IS NOT NULL)",
                0,
            ),
            (
                "no bytes without a file",
                "SELECT count(*) FROM file_bytes WHERE ord NOT IN (SELECT ord FROM files)",
                0,
            ),
            (
                "no file without a message",
                "SELECT count(*) FROM files WHERE message_ord NOT IN (SELECT ord FROM messages)",
                0,
            ),
            (
                "a file at other words than its own",
                "SELECT count(*) FROM files JOIN messages ON messages.ord = message_ord
                 WHERE substr(text, at + 1, files.length) <> 'Four tiles in a row'",
                0,
            ),
        ] {
            assert_eq!(count(&store, sql), expected, "{at}: {what}");
        }
        self.judge_told(at);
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

fn suspended_for(reason: SuspendReason) -> TaskState {
    TaskState::Suspended(Suspension { reason })
}

/// Each wait of a task is short, so that the service makes every try by itself.
const TASKS: &[&str] = &["--lab-tasks", "20"];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "hundreds of processes: run it with `mise run central`"]
async fn a_kill_at_any_step_leaves_each_task_done_once_and_with_an_end() {
    let crashed = until_none(|step| async move {
        let mut owner = Owner::with(TASKS, &step.to_string(), None).await;
        owner.run_tasks().await;
        owner.judge_tasks(&format!("step {step}")).await
    })
    .await;
    println!("{crashed} kill points of tasks");
    assert!(crashed >= 200, "only {crashed} kill points");
}

/// The pictures of the owner's message in a crash: the start of a PNG, and a byte that tells them apart.
fn own_picture(which: u8) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x03\x08\x02\0\0\0".to_vec();
    png.push(which);
    png
}

impl Owner {
    /// Sends a picture until the service says that it has it.
    async fn upload(&mut self, bytes: &[u8]) -> AttachmentRef {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let bearer = format!("Authorization: Bearer {}\r\n", token_of("owner"));
        let body = json!({ "key": key_of("owner"), "bytes": STANDARD.encode(bytes) }).to_string();
        loop {
            if let Some(addr) = self.service.addr {
                let request = posted(addr, "/upload", &bearer, &body);
                if let Some(answer) = try_say(addr, request.as_bytes()).await {
                    assert_eq!(answer.status, 200);
                    return serde_json::from_slice(&answer.body).expect("a reference");
                }
            }
            self.recover().await;
        }
    }

    /// Two pictures in one message, after which the bot answers.
    async fn run_uploads(&mut self) {
        let mut attachments = vec![];
        for which in [1, 2] {
            attachments.push(self.upload(&own_picture(which)).await);
        }
        let Command::PostMessage(mut message) = post("ch_bento", "hello") else {
            unreachable!()
        };
        message.attachments = list(attachments);
        self.command(Command::PostMessage(message)).await;
        self.replies(2).await;
    }

    async fn judge_uploads(mut self, at: &str) -> bool {
        self.stop().await;
        assert!(self.crashes <= 1, "{at}: it crashed on its own");
        let store = self.install.store();
        for (what, sql, expected) in [
            (
                "one message with two pictures, in their order, each with its own bytes",
                "SELECT count(*) FROM messages JOIN files ON message_ord = messages.ord
                 JOIN file_bytes ON file_bytes.ord = files.ord
                 WHERE command_id IS NOT NULL AND files.state = 'ready'
                   AND substr(text, at + 1, files.length) = '📷'
                   AND substr(bytes, -1) = CASE at WHEN 6 THEN x'01' ELSE x'02' END",
                2,
            ),
            ("no other file", "SELECT count(*) FROM files", 2),
            ("no other bytes", "SELECT count(*) FROM file_bytes", 2),
            (
                "none both sent and waiting",
                "SELECT count(*) FROM uploads WHERE id IN (SELECT file_id FROM files)",
                0,
            ),
            // The one whose answer was lost, and which goes after a day.
            (
                "more waiting than one crash leaves",
                "SELECT count(*) > 1 FROM uploads",
                0,
            ),
        ] {
            assert_eq!(count(&store, sql), expected, "{at}: {what}");
        }
        self.judge_told(at);
        self.crashes == 1
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "hundreds of processes: run it with `mise run central`"]
async fn a_kill_at_any_step_leaves_the_owners_pictures_in_their_message_once() {
    let crashed = until_none(|step| async move {
        let mut owner = Owner::new(&step.to_string(), None).await;
        owner.run_uploads().await;
        owner.judge_uploads(&format!("step {step}")).await
    })
    .await;
    println!("{crashed} kill points of the owner's pictures");
    assert!(crashed >= 30, "only {crashed} kill points");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "hundreds of processes: run it with `mise run central`"]
async fn a_kill_at_any_step_leaves_no_file_without_its_bytes_and_no_bytes_without_a_file() {
    let crashed = until_none(|step| async move {
        let mut owner = Owner::new(&step.to_string(), None).await;
        owner.run_files().await;
        owner.judge_files(&format!("step {step}")).await
    })
    .await;
    println!("{crashed} kill points of files");
    assert!(crashed >= 60, "only {crashed} kill points");
}

// ---------- devices ----------

/// Something the owner wants of the devices, by their names.
#[derive(Clone, Copy, Debug)]
enum Goal {
    /// Let in by a link of that device, or of the computer's own command.
    In(&'static str, Option<&'static str>),
    /// Asks a second time by the same link, as if the answer was lost.
    Again(&'static str),
    /// Removed by that device, or by the command.
    Out(&'static str, Option<&'static str>),
}

/// Each device of the list, in its order: its name, the one it stands under, and whether who let it in left.
type Line = Vec<(String, Option<String>, bool)>;

impl Goal {
    fn name(self) -> &'static str {
        match self {
            Self::In(name, _) | Self::Again(name) | Self::Out(name, _) => name,
        }
    }

    /// The list once this is so.
    fn applied(self, line: &Line) -> Line {
        let mut line = line.clone();
        match self {
            Self::In(name, by) => line.push((name.into(), by.map(Into::into), false)),
            Self::Again(_) => {}
            Self::Out(name, _) => {
                let at = line.iter().position(|(n, ..)| n == name).expect("listed");
                let (_, author, _) = line.remove(at);
                for (_, by, left) in &mut line {
                    if by.as_deref() == Some(name) {
                        by.clone_from(&author);
                        *left = true;
                    }
                }
            }
        }
        line
    }
}

/// The owner with several devices. What they know of each survives every crash of the service.
struct Home {
    install: Install,
    service: Process,
    known: BTreeMap<&'static str, Machine>,
    removed: Vec<Machine>,
    line: Line,
    /// The code handed out last.
    code: Option<String>,
    crashes: usize,
}

impl Home {
    async fn new(kill_at: &str) -> Self {
        let install = Install::new();
        let service = install.start(&["--lab", "--lab-kill-at", kill_at]).await;
        let mut home = Self {
            install,
            service,
            known: BTreeMap::new(),
            removed: vec![],
            line: vec![],
            code: None,
            crashes: 0,
        };
        if home.service.addr.is_none() {
            home.restart().await;
        }
        home
    }

    async fn restart(&mut self) {
        let status = soon(self.service.child.wait()).await.expect("ended");
        assert!(!status.success(), "it stopped on its own");
        self.crashes += 1;
        self.service = self.install.start(&["--lab", "--lab-kill-at", NEVER]).await;
        assert!(self.service.addr.is_some(), "it does not come back");
    }

    async fn call(&self, order: Value) -> Result<(Call, Value), Lost> {
        let socket = self.install.store().with_file_name("control.sock");
        let mut call = Call::connect(&socket).await.ok_or(Lost)?;
        call.say(format!("{order}\n").as_bytes()).await;
        let told = call.told().await.ok_or(Lost)?;
        assert_ne!(told["told"], "failed");
        Ok((call, told))
    }

    /// Sends a command on a new connection of this device.
    async fn command(&self, by: &str, command: Command) -> Result<Reply, Lost> {
        let device = &self.known[by];
        let headers = [
            ("sec-websocket-protocol", &protocols(by)[..]),
            ("authorization", &device.bearer()),
        ];
        let socket = open_with(self.service.addr(), &headers).await;
        let mut client = Client::over(socket.map_err(|_| Lost)?);
        let hello = Command::Hello(Hello {
            contract_version: CONTRACT_VERSION,
        });
        let mut last = None;
        for sent in [envelope(hello), envelope(command)] {
            let text = serde_json::to_string(&sent).expect("json");
            client.try_send(text).await.map_err(|_| Lost)?;
            last = loop {
                match client.next().await.map_err(|_| Lost)? {
                    ServiceFrame::Reply(r) if r.command_id == sent.command_id => {
                        break Some(r.reply);
                    }
                    _ => {}
                }
            };
        }
        last.ok_or(Lost)
    }

    async fn pair(&self, name: &str) -> Result<support::http::Answered, Lost> {
        let addr = self.service.addr();
        let code = self.code.as_deref().expect("a code");
        let asked = posted(addr, "/pair", "", &pair_body(code, name));
        try_say(addr, asked.as_bytes()).await.ok_or(Lost)
    }

    async fn attempt(&mut self, goal: Goal) -> Result<(), Lost> {
        match goal {
            Goal::In(name, by) => {
                let mut held = None;
                self.code = Some(match by {
                    None => {
                        let (call, told) = self.call(json!({ "order": "pair" })).await?;
                        held = Some(call);
                        told["code"].as_str().expect("a code").to_owned()
                    }
                    Some(by) => match self.command(by, Command::MakeDeviceLink).await? {
                        Reply::DeviceLinkMade(made) => made.code.0,
                        other => panic!("no link: {other:?}"),
                    },
                });
                let device = paired(&self.pair(name).await?, name);
                self.known.insert(name, device);
                drop(held);
            }
            Goal::Again(name) => {
                let device = paired(&self.pair(name).await?, name);
                assert_eq!(device.id, self.known[name].id);
                self.known.insert(name, device);
            }
            Goal::Out(name, by) => {
                let client_id = self.known[name].id.clone();
                match by {
                    None => {
                        let remove = json!({ "order": "remove", "clientId": client_id });
                        assert_eq!(self.call(remove).await?.1["told"], "removed");
                    }
                    Some(by) => {
                        let remove = Command::RemoveDevice(RemoveDevice { client_id });
                        let reply = self.command(by, remove).await?;
                        assert!(matches!(reply, Reply::DevicesRemoved(_)), "{reply:?}");
                    }
                }
            }
        }
        Ok(())
    }

    async fn listed(&self) -> Line {
        let Ok((_, told)) = self.call(json!({ "order": "devices" })).await else {
            panic!("no list after a crash");
        };
        let devices: Vec<Device> = serde_json::from_value(told["devices"].clone()).expect("a list");
        let name = |id: &ClientId| {
            let author = devices.iter().find(|d| d.client_id == *id);
            author.expect("an author of the list").name.to_string()
        };
        let line = |d: &Device| {
            let left = d.author_removed.expect("the service tells");
            (d.name.to_string(), d.added_by.as_ref().map(name), left)
        };
        devices.iter().map(line).collect()
    }

    /// Reaches a goal over whatever crash comes on the way.
    async fn reach(&mut self, goal: Goal, at: &str) {
        let (before, after) = (self.line.clone(), goal.applied(&self.line));
        let name = goal.name();
        let ended = self.attempt(goal).await;
        if ended.is_err() {
            self.restart().await;
            let addr = self.service.addr();
            // All of it, or nothing.
            let found = self.listed().await;
            let applied = found == after;
            assert!(
                applied || found == before,
                "{at}: half of {goal:?}: {found:?}"
            );
            // The link went with the service, used or not.
            if self.code.is_some() {
                let stranger = self.pair("stranger").await.ok().expect("an answer");
                assert_refused(&stranger, 404, EntryRefusal::LinkUnknown);
            }
            for (other, device) in &self.known {
                let refused = device.refused(addr).await;
                let removed = Some(EntryRefusal::DeviceRemoved);
                match goal {
                    Goal::Out(..) if *other == name && applied => assert_eq!(refused, removed),
                    // The new credential may have taken its place, and nobody has that one.
                    Goal::Again(_) if *other == name => {
                        assert!(matches!(refused, None | Some(EntryRefusal::NotPaired)));
                    }
                    _ => assert_eq!(refused, None, "{at}: {other}"),
                }
            }
            // Who lost the answer gets in by a new link, as the device it is.
            let again = match goal {
                Goal::Out(..) if applied => None,
                Goal::Out(..) => Some(goal),
                Goal::In(name, by) => Some(Goal::In(name, by)),
                Goal::Again(name) => Some(Goal::In(name, None)),
            };
            if let Some(again) = again {
                assert!(self.attempt(again).await.is_ok(), "{at}: a second crash");
            }
        }
        if let Goal::Out(..) = goal {
            self.removed.extend(self.known.remove(name));
        }
        self.line = after;
    }

    /// A kill that comes while it stops, or came after the last thing it did, is a crash too.
    async fn stop(&mut self) {
        if self.service.child.try_wait().expect("asked").is_none() {
            self.service.signal(Signal::TERM);
        }
        let ended = soon(self.service.child.wait()).await.expect("ended");
        self.crashes += usize::from(!ended.success());
    }

    async fn judge(mut self, at: &str) -> bool {
        self.stop().await;
        self.service = self.install.start(&["--lab", "--lab-kill-at", NEVER]).await;
        assert_eq!(self.listed().await, self.line, "{at}");
        let addr = self.service.addr();
        for device in self.known.values() {
            assert_eq!(device.refused(addr).await, None, "{at}: {}", device.name);
        }
        for device in &self.removed {
            let let_in_again = self.known.contains_key(&device.name[..]);
            let why = match let_in_again {
                true => EntryRefusal::NotPaired,
                false => EntryRefusal::DeviceRemoved,
            };
            assert_eq!(device.refused(addr).await, Some(why), "{at}");
        }
        self.stop().await;
        assert!(self.crashes <= 1, "{at}: it crashed on its own");
        let store = self.install.store();
        for (what, sql) in [
            (
                "an author that is not in the list",
                "SELECT count(*) FROM devices WHERE added_by NOT IN
                   (SELECT client_id FROM devices WHERE gone IS NULL)",
            ),
            (
                "a hole in the events",
                "SELECT (SELECT seq FROM space) - count(*) + (SELECT min(seq) - 1 FROM events) FROM events",
            ),
            (
                "a broken file",
                "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'",
            ),
        ] {
            assert_eq!(count(&store, sql), 0, "{at}: {what}");
        }
        self.crashes == 1
    }
}

/// No half device, no half removal, and no link that still opens.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "hundreds of processes: run it with `mise run central`"]
async fn a_kill_at_any_step_of_letting_in_and_removing_leaves_whole_devices() {
    let crashed = until_none(|step| async move {
        let at = format!("step {step}");
        let mut home = Home::new(&step.to_string()).await;
        for goal in [
            Goal::In("laptop", None),
            Goal::In("phone", Some("laptop")),
            Goal::Again("phone"),
            Goal::In("tablet", Some("phone")),
            Goal::Out("phone", Some("laptop")),
            Goal::Out("laptop", None),
            Goal::In("phone", Some("tablet")),
        ] {
            home.reach(goal, &at).await;
        }
        home.judge(&at).await
    })
    .await;
    println!("{crashed} kill points with devices");
    assert!(crashed >= 60, "only {crashed} kill points");
}
