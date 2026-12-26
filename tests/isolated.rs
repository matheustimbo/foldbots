//! Run a test that changes or measures process-wide state in its own process.

use std::process::Command;

/// The parent waits for exactly this test to pass. Only the child runs its body.
pub fn in_child(env: &[(&str, &str)]) -> bool {
    const CHILD: &str = "FOLDBOTS_ISOLATED_TEST";
    let thread = std::thread::current();
    let name = thread.name().expect("the test runner names each thread");
    if std::env::var(CHILD).as_deref() == Ok(name) {
        return true;
    }

    let output = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, name)
        .envs(env.iter().copied())
        .output()
        .expect("run the test in a child");
    let stdout = String::from_utf8_lossy(&output.stdout);
    eprint!("{stdout}{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "{name} failed: {}", output.status);
    assert!(
        stdout.contains("test result: ok. 1 passed"),
        "{name} did not run"
    );
    false
}
