//! The judging queue, counted. Each test gives its exits a budget of their own, the size of the
//! process's, with a gate that holds every judgment until the test lets it go, so what is in
//! flight is read, not timed, and no other test's judgments share it.
//!
//! The tests run on one thread. A task the exit wakes is queued before the test's own next turn,
//! so after a few yields the test sees what that task did.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

use super::probe::{Probe, State};
use super::*;
use crate::upstream::UpstreamAuth;

struct NoTools;

impl ToolsEndpoint for NoTools {
    async fn call(&self, _: &BotId, _: Request<Bytes>) -> Response<ExitBody> {
        status(StatusCode::OK)
    }
}

fn gated_budget() -> &'static Judging {
    Box::leak(Box::new(Judging {
        budget: Semaphore::const_new(JUDGING_BUDGET),
        probe: Probe::gated(),
    }))
}

struct Lab {
    dir: tempfile::TempDir,
    judging: &'static Judging,
}

impl Lab {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("tempdir"),
            judging: gated_budget(),
        }
    }

    fn exit(&self, bot: &str) -> Exit {
        let config = ExitConfig {
            bot: BotId::new(bot),
            dir: self.dir.path().join(bot),
            // Never reached: every body here is refused.
            upstream: Upstream::new("http://127.0.0.1:9", UpstreamAuth::BotSupplied)
                .expect("upstream"),
            limits: Limits::default(),
            policy: ModelPolicy::default(),
        };
        Exit::open_judged_by(config, NoTools, self.judging).expect("open exit")
    }

    fn state(&self) -> State {
        self.judging.probe.state()
    }

    async fn until(&self, what: &str, done: impl Fn(&State) -> bool) {
        let waiting = async {
            while !done(&self.state()) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(60), waiting)
            .await
            .is_err()
        {
            panic!("{what}: not within 60 s; {:?}", self.state());
        }
    }
}

/// A test that fails with judgments at the gate lets them go, or the runtime would wait for them
/// forever as it shuts down.
impl Drop for Lab {
    fn drop(&mut self) {
        self.judging.probe.let_through(usize::MAX);
    }
}

/// Lets every task the exits woke run before the test goes on.
async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

/// A model call near [`MAX_MODEL_BODY`] that the rule reads whole and refuses at its last field,
/// so nothing goes upstream.
fn near_the_cap() -> Bytes {
    let tail = br#"","refused_at_the_end":1}"#;
    let mut body = br#"{"model":""#.to_vec();
    body.resize(MAX_MODEL_BODY - 1024 - tail.len(), b'x');
    body.extend_from_slice(tail);
    Bytes::from(body)
}

/// Sends a model call on a new connection and returns the connection, its answer unread.
async fn call(exit: &Exit, body: &Bytes) -> UnixStream {
    let mut stream = UnixStream::connect(exit.socket()).await.expect("connect");
    let head = format!(
        "POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.expect("write head");
    stream.write_all(body).await.expect("write body");
    stream
}

async fn answer(mut stream: UnixStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n") {
        let n = stream.read(&mut byte).await.expect("read answer");
        assert!(n > 0, "closed before an answer: {head:?}");
        head.push(byte[0]);
    }
    String::from_utf8_lossy(&head).trim_end().to_owned()
}

const REFUSED: &str = "HTTP/1.1 403 Forbidden";

/// Four bots send calls near the cap at once. The budget holds two such judgments, so two run
/// and two wait, and as each ends one more starts: never more than two at once.
#[tokio::test]
async fn judgments_in_flight_never_exceed_what_the_budget_holds() {
    let lab = Lab::new();
    let body = near_the_cap();
    let exits: Vec<Exit> = ["bot-a", "bot-b", "bot-c", "bot-d"]
        .iter()
        .map(|bot| lab.exit(bot))
        .collect();
    let mut calls = tokio::task::JoinSet::new();
    for exit in &exits {
        let stream = call(exit, &body).await;
        calls.spawn(answer(stream));
    }

    // Two judging, and the budget left too small for a third: the other two wait for it.
    let one = judge::cost(body.len());
    lab.until("two judgments that fill the budget", |state| {
        state.judging > 2
            || (state.arrived == 4
                && state.judging == 2
                && lab.judging.budget.available_permits() < one)
    })
    .await;
    settle().await;
    assert_eq!(lab.state().judging, 2, "{:?}", lab.state());

    for ended in 1..=4 {
        lab.judging.probe.let_through(1);
        lab.until("one judgment ends and the next starts", |state| {
            state.left == ended && state.judging == (4 - ended).min(2)
        })
        .await;
        settle().await;
        assert!(lab.state().judging <= 2, "{:?}", lab.state());
    }
    while let Some(answer) = calls.join_next().await {
        assert_eq!(answer.expect("call"), REFUSED);
    }
    assert_eq!(lab.state().most_judging, 2);
}

/// One bot sends a second call while its first is judged. The second waits for the bot's turn,
/// so the bot holds one place in the queue, not two.
#[tokio::test]
async fn a_bot_with_many_calls_holds_one_place_in_the_judging_queue() {
    let lab = Lab::new();
    let body = near_the_cap();
    let exit = lab.exit("hostile");

    let first = call(&exit, &body).await;
    lab.until("the first judged", |state| state.judging == 1)
        .await;
    let second = call(&exit, &body).await;
    lab.until("the second at the turn", |state| state.arrived == 2)
        .await;
    settle().await;
    assert_eq!(lab.state().most_places(&exit.bot), 1, "{:?}", lab.state());

    lab.judging.probe.let_through(2);
    assert_eq!(answer(first).await, REFUSED);
    assert_eq!(answer(second).await, REFUSED);
    assert_eq!(lab.state().most_places(&exit.bot), 1, "{:?}", lab.state());
}

/// The same when the bot hangs up on its first call while it is judged: the judgment keeps the
/// bot's place until it ends, and the bot's next call waits for it.
#[tokio::test]
async fn a_bot_that_hangs_up_mid_judgment_holds_one_place_in_the_judging_queue() {
    let lab = Lab::new();
    let body = near_the_cap();
    let exit = lab.exit("hostile");

    let first = call(&exit, &body).await;
    lab.until("the first judged", |state| state.judging == 1)
        .await;
    let second = call(&exit, &body).await;
    lab.until("the second at the turn", |state| state.arrived == 2)
        .await;
    drop(first);
    lab.until("the exit notices the hang-up", |state| state.left == 1)
        .await;
    settle().await;
    assert_eq!(lab.state().most_places(&exit.bot), 1, "{:?}", lab.state());

    lab.judging.probe.let_through(2);
    assert_eq!(answer(second).await, REFUSED);
    assert_eq!(lab.state().most_places(&exit.bot), 1, "{:?}", lab.state());
}
