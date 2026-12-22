//! The command line against stand-in `t3` scripts: timeouts, drops, bounds, and the process
//! group of each command.

use super::*;

#[test]
fn debug_shows_variable_names_and_no_values() {
    let cli = T3Cli::new("/opt/t3", "/tmp/profile").var("API_KEY", "tok-secret-123");
    let shown = format!("{cli:?}");
    assert!(shown.contains("API_KEY"), "{shown}");
    assert!(!shown.contains("tok-secret-123"), "{shown}");
}

/// How long a test waits for what must happen, before it fails instead of hanging. No test that
/// passes waits for it.
const HANG: Duration = Duration::from_secs(60);

/// A timeout no machine is slow enough to reach: a test that means a command to time out moves
/// the clock past it with [`pass`], once the stand-in is where the test needs it.
const TIMEOUT: Duration = Duration::from_secs(3600);

/// Moves the runtime's clock on by `time`, at once.
async fn pass(time: Duration) {
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

/// What `call` returned. One that does not end is dropped, which stops its command, and fails the
/// test.
async fn ended<T>(mut call: tokio::task::JoinHandle<T>) -> T {
    if let Ok(result) = tokio::time::timeout(HANG, &mut call).await {
        return result.expect("the call ran");
    }
    call.abort();
    tokio::time::sleep(GRACE * 2).await;
    panic!("the call did not end within {HANG:?}");
}

/// Whether `pid` runs: neither a zombie (`Z`) nor on its way out of the table (`X`), which a
/// zombie is for a moment while it is reaped.
fn alive(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| {
            stat.rsplit(") ")
                .next()
                .map(|rest| !rest.starts_with(['Z', 'X']))
        })
        .unwrap_or(false)
}

/// A stand-in `t3` in `dir` that runs `body`, its environment pointing `PID_FILE`,
/// `LEADER_FILE`, and `TERM_FILE` into `dir`.
///
/// A test thread that forks while another writes its script keeps the script open for
/// writing in the child until the child execs, and running the script then fails with
/// ETXTBSY. So this returns once the script has run, with `probe`, which makes it exit.
fn stand_in(dir: &std::path::Path, body: &str) -> T3Cli {
    let script = dir.join("t3");
    std::fs::write(
        &script,
        format!("#!/bin/sh\n[ \"$1\" != probe ] || exit 0\n{body}"),
    )
    .expect("script");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .expect("script mode");
    let deadline = std::time::Instant::now() + HANG;
    while let Err(error) = std::process::Command::new(&script).arg("probe").status() {
        assert!(
            error.kind() == std::io::ErrorKind::ExecutableFileBusy
                && std::time::Instant::now() < deadline,
            "the stand-in does not run: {error}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    ["PID_FILE", "LEADER_FILE", "TERM_FILE"]
        .into_iter()
        .fold(T3Cli::new(&script, dir), |cli, name| {
            cli.var(name, dir.join(name))
        })
}

/// The contents of `dir/name` once the stand-in has written it.
async fn written(dir: &std::path::Path, name: &str) -> String {
    let deadline = std::time::Instant::now() + HANG;
    loop {
        if let Ok(text) = std::fs::read_to_string(dir.join(name))
            && text.ends_with('\n')
        {
            return text.trim().to_owned();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the stand-in never wrote {name}"
        );
        nap().await;
    }
}

/// A moment of real time, also while the runtime's clock stands still.
async fn nap() {
    std::thread::sleep(Duration::from_millis(5));
    tokio::task::yield_now().await;
}

/// Waits up to [`HANG`] for `pid` to die. Kills it, the test's own `sleep`, if it does not.
async fn outlived(pid: &str) -> bool {
    let deadline = std::time::Instant::now() + HANG;
    while alive(pid) && std::time::Instant::now() < deadline {
        nap().await;
    }
    let survived = alive(pid);
    if survived {
        let _ = std::process::Command::new("/usr/bin/kill")
            .args(["-KILL", pid])
            .status();
    }
    survived
}

/// A process outside the command's group, which no stop reaches: killed when the test ends, also
/// when it fails.
struct Killed(String);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/kill")
            .args(["-KILL", &self.0])
            .status();
    }
}

/// Starts a child, and tidies up at a SIGTERM. It waits in short sleeps: a shell runs its trap
/// between two commands, while a signal that lands just before a `wait` is not seen until that
/// ends. A shell says on its standard error that a signal ended its command, and dies of it when
/// the call has closed the pipe, so that goes nowhere. It ends by itself, as its child does.
const WRAPPER: &str = "exec 2>/dev/null\ntrap 'echo term > \"$TERM_FILE\"; exit 0' TERM\n\
                       /usr/bin/sleep 300 &\necho $! > \"$PID_FILE\"\n\
                       n=0; while [ $n -lt 2400 ]; do n=$((n+1)); /usr/bin/sleep 0.05; done\n";

/// The installed `t3` is a shell wrapper around the real CLI. On a timeout the whole process
/// group must go, not only the wrapper.
#[tokio::test]
async fn a_timed_out_cli_is_stopped_with_its_whole_process_group() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(dir.path(), WRAPPER).with_timeout(TIMEOUT);
    let call = tokio::spawn(async move { issue_session(&cli, &[], Duration::from_secs(60)).await });
    let child = written(dir.path(), "PID_FILE").await;
    pass(TIMEOUT).await;
    let result = ended(call).await;
    assert!(
        matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
        "{result:?}"
    );
    assert!(
        !outlived(&child).await,
        "the wrapper's child {child} outlived the timeout"
    );
}

/// A timed-out command is gone when the call returns, not left to a stop that starts after the
/// call ended. The stand-in ignores SIGTERM, so it dies only at the SIGKILL after the grace.
#[tokio::test]
async fn a_timed_out_command_is_gone_when_the_call_returns() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(
        dir.path(),
        "trap '' TERM\necho $$ > \"$PID_FILE\"\nexec /usr/bin/sleep 300\n",
    )
    .with_timeout(TIMEOUT);
    let call = tokio::spawn(async move { cli.stdout("listing", &["x"], Slot::untracked()).await });
    let pid = written(dir.path(), "PID_FILE").await;
    pass(TIMEOUT).await;
    let result = ended(call).await;
    let dead_at_return = !alive(&pid);
    let survived = outlived(&pid).await;
    assert!(
        matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
        "{result:?}"
    );
    assert!(dead_at_return, "the call returned with {pid} still alive");
    assert!(!survived, "the command {pid} outlived its timeout");
}

/// A caller that drops the call, as an outer timeout does, stops the group like a timeout
/// does: SIGTERM first, so the wrapper can tidy up, and nothing of the group left after.
#[tokio::test]
async fn a_dropped_cli_call_stops_its_whole_process_group() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(dir.path(), WRAPPER).with_timeout(TIMEOUT);
    let call = tokio::spawn(async move { issue_session(&cli, &[], Duration::from_secs(60)).await });
    let child = written(dir.path(), "PID_FILE").await;
    // The clock stands still while the wrapper lives, so its grace lasts as long as it needs.
    tokio::time::pause();
    call.abort();
    assert!(call.await.is_err_and(|e| e.is_cancelled()));
    // Written only at a SIGTERM.
    written(dir.path(), "TERM_FILE").await;
    assert!(
        !outlived(&child).await,
        "the wrapper's child {child} outlived the dropped call"
    );
}

#[tokio::test]
async fn standard_error_past_its_bound_fails_the_command() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(
        dir.path(),
        "/usr/bin/head -c \"$STDERR_BYTES\" /dev/zero >&2\necho out\n",
    );
    for (bytes, fits) in [(MAX_CLI_STDERR, true), (MAX_CLI_STDERR + 1, false)] {
        let cli = cli.clone().var("STDERR_BYTES", bytes.to_string());
        let result = cli.stdout("listing", &["x"], Slot::untracked()).await;
        assert_eq!(result.is_ok(), fits, "{bytes}: {result:?}");
    }
}

/// A stand-in that writes past the bound on standard error, notes a SIGTERM and goes on, so it
/// dies only at the SIGKILL that ends the stop's grace. It ends by itself too, as `WRAPPER` does,
/// and what the shell says goes nowhere, as there.
fn overflowing(dir: &std::path::Path) -> T3Cli {
    let over = MAX_CLI_STDERR + 1;
    let body = format!(
        "exec 3>&2 2>/dev/null\ntrap 'echo term >> \"$TERM_FILE\"' TERM\n\
         echo $$ > \"$PID_FILE\"\n/usr/bin/head -c {over} /dev/zero >&3\n\
         n=0; while [ $n -lt 2400 ]; do n=$((n+1)); /usr/bin/sleep 0.05; done\n"
    );
    stand_in(dir, &body).with_timeout(TIMEOUT)
}

/// A command past its output bound is stopped at once, and before the call returns, not left to
/// run to its timeout or to a stop that starts after the call ended.
#[tokio::test]
async fn output_past_its_bound_stops_the_command_at_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = overflowing(dir.path());
    // Only the test moves the clock: it stands still while a blocking task waits for the
    // command's end. So what the call does late, by the clock, it does not do here.
    tokio::time::pause();
    let call = tokio::spawn(async move { cli.stdout("listing", &["x"], Slot::untracked()).await });
    let pid = written(dir.path(), "PID_FILE").await;
    // Asked to end, with no time passed.
    written(dir.path(), "TERM_FILE").await;
    let returned_early = call.is_finished();
    // The clock's timers count in milliseconds.
    tokio::time::advance(GRACE + Duration::from_millis(2)).await;
    let survived = outlived(&pid).await;
    tokio::time::resume();
    let result = ended(call).await;
    assert!(
        matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail != "timed out"),
        "{result:?}"
    );
    assert!(!returned_early, "the call returned with {pid} still alive");
    assert!(!survived, "the command {pid} outlived its grace");
}

/// A call dropped while its command is being stopped does not start a second stop with a grace
/// of its own: the command dies at the first stop's SIGKILL.
#[tokio::test]
async fn a_call_dropped_during_its_stop_does_not_stop_the_command_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = overflowing(dir.path());
    // Only the test moves the clock: it stands still while a blocking task waits for the
    // command's end.
    tokio::time::pause();
    let call = tokio::spawn(async move { cli.stdout("listing", &["x"], Slot::untracked()).await });
    let pid = written(dir.path(), "PID_FILE").await;
    written(dir.path(), "TERM_FILE").await;
    // The stop's grace runs.
    tokio::time::advance(GRACE * 3 / 4).await;
    assert!(alive(&pid), "the stop ended before the drop");
    call.abort();
    assert!(call.await.is_err_and(|e| e.is_cancelled()));
    // Past the first stop's grace, short of one that began at the drop.
    tokio::time::advance(GRACE / 2).await;
    assert!(
        !outlived(&pid).await,
        "{pid} outlived the first stop's grace: a second stop started its own"
    );
}

/// A leader that leaves a helper behind, with its output closed, and exits: the helper goes
/// with the call, since nothing else would ever stop it.
#[tokio::test]
async fn a_helper_left_behind_by_its_leader_goes_with_the_call() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(
        dir.path(),
        "/usr/bin/sleep 300 </dev/null >/dev/null 2>&1 &\necho $! > \"$PID_FILE\"\necho out\n",
    );
    let result = cli.stdout("listing", &["x"], Slot::untracked()).await;
    assert_eq!(result.ok().as_deref(), Some(&b"out\n"[..]));
    let helper = written(dir.path(), "PID_FILE").await;
    assert!(
        !outlived(&helper).await,
        "the helper {helper} outlived its leader's call"
    );
}

/// A leader that exits while a descendant in a session of its own holds its output open stays
/// unreaped until its group has been stopped. Until it is reaped, its id, which is the group's
/// id, cannot pass to another process, so the group stop cannot signal someone else.
#[tokio::test]
async fn a_leader_is_not_reaped_while_its_group_may_still_be_signalled() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(
        dir.path(),
        "echo $$ > \"$LEADER_FILE\"\n/usr/bin/setsid /usr/bin/sleep 300 &\n\
         echo $! > \"$PID_FILE\"\n",
    )
    .with_timeout(TIMEOUT);
    let call = tokio::spawn(async move { issue_session(&cli, &[], Duration::from_secs(60)).await });
    let leader = written(dir.path(), "LEADER_FILE").await;
    let _detached = Killed(written(dir.path(), "PID_FILE").await);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let unreaped = std::path::Path::new("/proc").join(&leader).exists();
    pass(TIMEOUT).await;
    let result = ended(call).await;
    let reaped_after = !std::path::Path::new("/proc").join(&leader).exists();
    assert!(
        unreaped,
        "the leader {leader} was reaped while its group could still be signalled"
    );
    assert!(
        matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
        "{result:?}"
    );
    assert!(reaped_after, "the leader {leader} was never reaped");
}
