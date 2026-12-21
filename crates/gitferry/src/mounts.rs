//! Tests that need a mount: each runs a probe test of this binary in a user and mount namespace of
//! its own, where an unprivileged user may mount a tmpfs.

use std::ffi::OsStr;
use std::path::Path;

/// Set, and not empty, by CI where the namespace must work: a test that cannot make one then
/// fails, not skips.
pub(crate) const REQUIRED: &str = "FOLDBOTS_GITFERRY_MOUNTS";

/// Runs `script` under `sh -c` in a new user and mount namespace, with `$1` the folder `dir` and
/// `$2` this test binary, and with `probe` set to `dir` in its cleared environment. The script
/// mounts what it needs and ends by running the probe test. `false`: no namespace here, which is
/// a failure where [`REQUIRED`] is set.
pub(crate) fn in_namespace(probe: &str, dir: &Path, script: &str) -> bool {
    let exe = std::env::current_exe().expect("exe");
    let unshare = |args: &[&OsStr]| {
        std::process::Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount"])
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env(probe, dir)
            .output()
    };
    if !unshare(&["true".as_ref()]).is_ok_and(|out| out.status.success()) {
        assert!(
            std::env::var_os(REQUIRED).is_none_or(|v| v.is_empty()),
            "no unprivileged mount namespace here, and {REQUIRED} says this test must run: \
             allow them (sysctl kernel.apparmor_restrict_unprivileged_userns=0 on Ubuntu)"
        );
        eprintln!(
            "skipped: no unprivileged mount namespace here; set {REQUIRED}=1 to fail instead"
        );
        return false;
    }
    let out = unshare(&[
        "sh".as_ref(),
        "-c".as_ref(),
        script.as_ref(),
        "sh".as_ref(),
        dir.as_os_str(),
        exe.as_os_str(),
    ])
    .expect("unshare");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    true
}
