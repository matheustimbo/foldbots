//! The program killed with SIGKILL at every step of an update, one run per step, and started again each time:
//! the state it tells is true, one update ran, and the others have one notice of it. The updater is one the
//! test plays behind the two real files, and lives on while the service is dead.
//!
//! The steps are the service's own, as in `crash.rs`: they fall after the notice is written and before the
//! order is, after the order, and in each phase. The program that starts in the middle of the change is
//! killed at each of its steps too.

use crate::support;

use client_contract::*;
use rustix::process::Signal;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use support::client::*;
use support::process::{Install, Process};
use support::updater::Desk;
use support::*;

/// Never reached.
const NEVER: u64 = u64::MAX;

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// To its end. The first service is killed at this step of its own.
    Goes(u64),
    /// To its end. The one that starts in the middle of the change is killed.
    Changes(u64),
    /// It is left while it is fetched.
    IsLeft(u64),
}

struct Trial {
    install: Install,
    folder: tempfile::TempDir,
    desk: Desk,
    service: Process,
    client: Option<Client>,
    /// Every run any frame told of.
    runs: BTreeSet<String>,
    crashes: usize,
}

struct Lost;

impl Trial {
    async fn new(kill_at: u64) -> Self {
        let install = Install::new();
        let folder = tempfile::Builder::new()
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir()
            .expect("a folder");
        let config = serde_json::json!({
            "store": install.store(),
            "listen": "127.0.0.1:0",
            "space": "Casa",
            "machine": "torre",
            "update": { "folder": folder.path() },
        });
        install.write_config(&config.to_string(), 0o600);
        drop(central::Store::open(&install.store(), central::Clock::system()).expect("a store"));
        support::device::authorise(&install.store(), &["owner", "other"]);
        // The desk goes by the clock of the computer, as the program does.
        let now = Arc::new(AtomicI64::new(0));
        let real = || SystemTime::now().duration_since(UNIX_EPOCH).expect("now");
        now.store(real().as_millis() as i64, Ordering::SeqCst);
        let desk = Desk::new(&now);
        tokio::spawn(async move {
            loop {
                now.store(real().as_millis() as i64, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let service = Self::program(&install, kill_at).await;
        Self {
            install,
            folder,
            desk,
            service,
            client: None,
            runs: BTreeSet::new(),
            crashes: 0,
        }
    }

    async fn program(install: &Install, kill_at: u64) -> Process {
        let kill_at = kill_at.to_string();
        install.start(&["--lab", "--lab-kill-at", &kill_at]).await
    }

    /// Asks once, on the connection there is or a new one.
    async fn try_ask(&mut self, sent: &CommandEnvelope) -> Result<Reply, Lost> {
        if self.client.is_none() {
            let socket = open(self.service.addr.ok_or(Lost)?, "owner").await;
            self.client = Some(Client::over(socket.map_err(|_| Lost)?));
            let hello = envelope(Command::Hello(Hello {
                contract_version: CONTRACT_VERSION,
            }));
            Box::pin(self.try_ask(&hello)).await?;
        }
        let client = self.client.as_mut().ok_or(Lost)?;
        let text = serde_json::to_string(sent).expect("json");
        let mut asked = client.try_send(text).await.map_err(|_| Lost);
        while asked.is_ok() {
            match client.next().await {
                Ok(ServiceFrame::Reply(r)) if r.command_id == sent.command_id => {
                    return Ok(r.reply);
                }
                Ok(frame) => {
                    let run = update_in(&frame).and_then(|update| update.run.as_ref());
                    self.runs.extend(run.map(|run| run.run_id.0.clone()));
                }
                Err(_) => asked = Err(Lost),
            }
        }
        self.client = None;
        Err(Lost)
    }

    /// Asks until there is an answer. A service that was killed is started again, once.
    async fn ask(&mut self, command: Command) -> Reply {
        let sent = envelope(command);
        loop {
            if let Ok(reply) = self.try_ask(&sent).await {
                return reply;
            }
            // It also drops every connection when the updater comes.
            tokio::time::sleep(Duration::from_millis(50)).await;
            if let Some(status) = self.service.child.try_wait().expect("asked") {
                assert!(!status.success(), "it stopped on its own");
                self.crashes += 1;
                assert_eq!(self.crashes, 1, "it crashed on its own");
                self.service = Self::program(&self.install, NEVER).await;
            }
        }
    }

    /// Reads the updates until they are as `is` says.
    async fn until(&mut self, what: &str, is: impl Fn(&Update) -> bool) -> Update {
        let started = std::time::Instant::now();
        loop {
            if let Reply::StateRead(state) = self.ask(Command::ReadState).await
                && let Some(update) = state.update
            {
                let run = update.run.as_ref().map(|run| run.run_id.0.clone());
                self.runs.extend(run);
                if is(&update) {
                    return *update;
                }
            }
            assert!(started.elapsed() < HANG, "never: {what}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Runs one update to its end, and says whether the service crashed on the way.
    async fn run(how: How) -> bool {
        let (first, second) = match how {
            How::Goes(at) | How::IsLeft(at) => (at, NEVER),
            How::Changes(at) => (NEVER, at),
        };
        let mut trial = Self::new(first).await;
        let sits = trial.desk.sit_at(trial.folder.path());
        let offer = trial
            .until("an offer", |update| update.offer.is_some())
            .await;
        let offer = offer.offer.expect("one").offer_id;
        let yes = Command::StartUpdate(StartUpdate { offer_id: offer });
        let started = trial.ask(yes.clone()).await;
        let resent = trial.crashes > 0 && started == ALREADY;
        assert!(started == ACCEPTED || resent, "{started:?}");
        let run = trial.until("a run", |update| update.run.is_some()).await;
        let run = run.run.expect("one");
        assert_eq!(run.by.expect("a device").client_id.0, "client_owner");
        // The updater has it, also when the service died before it wrote it.
        trial.desk.until_ordered(1).await;

        if let How::IsLeft(_) = how {
            let leave = Command::LeaveUpdate(LeaveUpdate {
                run_id: run.run_id.clone(),
            });
            let left = trial.ask(leave).await;
            assert!([ACCEPTED, ALREADY].contains(&left), "{left:?}");
            let update = trial.until("left", |update| update.left.is_some()).await;
            assert_eq!(update.left.expect("one").run.run_id, run.run_id);
            assert_eq!((update.phase, update.last), (UpdatePhase::Idle, None));
        } else {
            for phase in [UpdatePhase::Building, UpdatePhase::Changing] {
                trial.desk.goes(phase.clone());
                trial.until("a phase", |update| update.phase == phase).await;
            }
            // The script ends the service, and starts the new one before it says that it runs.
            trial.client = None;
            if trial.service.child.try_wait().expect("asked").is_none() {
                trial.service.signal(Signal::TERM);
            }
            let ended = soon(trial.service.child.wait()).await.expect("ended");
            trial.crashes += usize::from(!ended.success());
            trial.service = Self::program(&trial.install, second).await;
            if second == NEVER {
                trial
                    .until("the change", |u| u.phase == UpdatePhase::Changing)
                    .await;
            }
            trial.desk.updated();
            let update = trial.until("an end", |update| update.last.is_some()).await;
            let last = update.last.expect("one");
            assert_eq!(last.run.run_id, run.run_id);
            assert_eq!((last.result, update.run), (UpdateResult::Updated, None));
            // Whoever sends the yes again starts nothing: no offer is there, and nothing is asked for.
            let again = trial.ask(yes).await;
            assert_eq!(again, rejected(CommandRejection::OfferGone));
        }
        trial.client = None;
        if trial.service.child.try_wait().expect("asked").is_none() {
            trial.service.signal(Signal::TERM);
        }
        let ended = soon(trial.service.child.wait()).await.expect("ended");
        trial.crashes += usize::from(!ended.success());
        assert!(trial.crashes <= 1, "it crashed on its own");
        assert_eq!(trial.runs, BTreeSet::from([run.run_id.0]), "one run");
        assert_eq!(trial.desk.begun().len(), 1, "one update ran");
        assert!(!sits.is_finished(), "an order was not as the page has it");
        sits.abort();
        let store = trial.install.store();
        let count = |table: &str| count(&store, &format!("SELECT count(*) FROM {table}"));
        assert_eq!((count("update_notices"), count("update_run")), (1, 0));
        trial.crashes == 1
    }
}

/// Runs `each` for 1, 2, 3 and so on, several at a time, until one ends with no crash. Returns how many did.
async fn until_none(each: impl Fn(u64) -> How) -> usize {
    let together = std::thread::available_parallelism().map_or(4, |cores| cores.get().clamp(4, 24));
    let mut running = tokio::task::JoinSet::new();
    let (mut next, mut crashed, mut over) = (1, 0, false);
    loop {
        while !over && running.len() < together {
            running.spawn(Trial::run(each(next)));
            next += 1;
        }
        let Some(ran) = running.join_next().await else {
            return crashed;
        };
        if ran.expect("a run") {
            crashed += 1;
        } else {
            over = true;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "many processes: run it with `mise run central`"]
async fn a_kill_at_any_step_of_an_update_runs_it_once_and_tells_the_truth() {
    let crashed = until_none(How::Goes).await;
    println!("killed at {crashed} steps of the service that asked for the update");
    assert!(crashed >= 20, "only {crashed}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "many processes: run it with `mise run central`"]
async fn a_kill_of_the_service_that_starts_in_the_middle_of_the_change_loses_nothing() {
    let crashed = until_none(How::Changes).await;
    println!("killed at {crashed} steps of the service that the update started");
    assert!(crashed >= 6, "only {crashed}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "many processes: run it with `mise run central`"]
async fn a_kill_at_any_step_of_an_update_that_is_left_leaves_it_once() {
    let crashed = until_none(How::IsLeft).await;
    println!("killed at {crashed} steps of the service while the update was left");
    assert!(crashed >= 20, "only {crashed}");
}
