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

fn alive(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| stat.rsplit(") ").next().map(|rest| !rest.starts_with('Z')))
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
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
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
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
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
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits up to 3 s for `pid` to die. Kills it, the test's own `sleep`, if it does not.
async fn outlived(pid: &str) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while alive(pid) && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let survived = alive(pid);
    if survived {
        let _ = std::process::Command::new("/usr/bin/kill")
            .args(["-KILL", pid])
            .status();
    }
    survived
}

const WRAPPER: &str = "trap 'echo term > \"$TERM_FILE\"; exit 0' TERM\n\
                       /usr/bin/sleep 300 &\necho $! > \"$PID_FILE\"\nwait\n";

/// The installed `t3` is a shell wrapper around the real CLI. On a timeout the whole process
/// group must go, not only the wrapper.
#[tokio::test]
async fn a_timed_out_cli_is_stopped_with_its_whole_process_group() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cli = stand_in(dir.path(), WRAPPER).with_timeout(Duration::from_millis(500));
    let result = issue_session(&cli, &[], Duration::from_secs(60)).await;
    assert!(
        matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
        "{result:?}"
    );
    let child = written(dir.path(), "PID_FILE").await;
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
    .with_timeout(Duration::from_millis(300));
    let result = cli.stdout("listing", &["x"], Slot::untracked()).await;
    let pid = written(dir.path(), "PID_FILE").await;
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
    let cli = stand_in(dir.path(), WRAPPER);
    let call = issue_session(&cli, &[], Duration::from_secs(60));
    let _ = tokio::time::timeout(Duration::from_millis(500), call).await;
    let child = written(dir.path(), "PID_FILE").await;
    assert!(
        !outlived(&child).await,
        "the wrapper's child {child} outlived the dropped call"
    );
    assert!(
        dir.path().join("TERM_FILE").exists(),
        "the wrapper got no SIGTERM"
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

/// A command past its output bound is stopped before the call returns, not left to run to its
/// timeout or to a stop that starts after the call ended. The stand-in ignores SIGTERM, so it
/// dies only at the SIGKILL that ends the stop's grace.
#[tokio::test]
async fn output_past_its_bound_stops_the_command_at_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let over = MAX_CLI_STDERR + 1;
    let cli = stand_in(
        dir.path(),
        &format!(
            "trap '' TERM\necho $$ > \"$PID_FILE\"\n/usr/bin/head -c {over} /dev/zero >&2\n\
             exec /usr/bin/sleep 300\n"
        ),
    )
    .with_timeout(Duration::from_secs(6));
    let started = std::time::Instant::now();
    let result = cli.stdout("listing", &["x"], Slot::untracked()).await;
    let took = started.elapsed();
    let pid = written(dir.path(), "PID_FILE").await;
    let dead_at_return = !alive(&pid);
    let survived = outlived(&pid).await;
    assert!(
        matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail != "timed out"),
        "{result:?}"
    );
    assert!(dead_at_return, "the call returned with {pid} still alive");
    assert!(
        took < GRACE + Duration::from_secs(1),
        "stopped after {took:?}"
    );
    assert!(!survived, "the command {pid} outlived its overflow");
}

/// A call dropped while its command is being stopped does not start a second stop with a grace
/// of its own: the command dies at the first stop's SIGKILL.
#[tokio::test]
async fn a_call_dropped_during_its_stop_does_not_stop_the_command_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let over = MAX_CLI_STDERR + 1;
    let cli = stand_in(
        dir.path(),
        &format!(
            "trap '' TERM\necho $$ > \"$PID_FILE\"\n/usr/bin/head -c {over} /dev/zero >&2\n\
             exec /usr/bin/sleep 300\n"
        ),
    );
    let started = std::time::Instant::now();
    let call = cli.stdout("listing", &["x"], Slot::untracked());
    // Dropped well into the stop's grace.
    let dropped = tokio::time::timeout(GRACE * 3 / 4, call).await;
    assert!(
        dropped.is_err(),
        "the stop ended before the drop: {dropped:?}"
    );
    let pid = written(dir.path(), "PID_FILE").await;
    while alive(&pid) && started.elapsed() < GRACE * 3 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let died = started.elapsed();
    let survived = outlived(&pid).await;
    assert!(!survived, "the command {pid} outlived its stop");
    assert!(
        died < GRACE + Duration::from_millis(700),
        "died after {died:?}: a second stop started its own grace"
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
    .with_timeout(Duration::from_millis(1500));
    let call = tokio::spawn(async move { issue_session(&cli, &[], Duration::from_secs(60)).await });
    let leader = written(dir.path(), "LEADER_FILE").await;
    let detached = written(dir.path(), "PID_FILE").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let unreaped = std::path::Path::new("/proc").join(&leader).exists();
    let result = call.await.expect("the call ran");
    let reaped_after = !std::path::Path::new("/proc").join(&leader).exists();
    let _ = std::process::Command::new("/usr/bin/kill")
        .args(["-KILL", &detached])
        .status();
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
