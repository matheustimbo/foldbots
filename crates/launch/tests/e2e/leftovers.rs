//! What the suites' scripts do at the end of a run, `scripts/leftovers.sh`, over runs that leave
//! something.

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use rustix::process::Signal;

use crate::lab::{self, Lab, eventually, finish, text};

/// Each leaves something of the lab in `$LAB`, and what the end of the run says of it. A process
/// writes its number beside the lab. It names the lab only once it is the program it was started
/// to be, a moment after the shell left it behind, so the run waits for that ([`NAMED`]): its end
/// looks once, and a process that names the lab after that look is one the run could not clean.
const LEFT: &[(&str, &str, &str)] = &[
    ("nothing", ":", "x run left nothing behind"),
    (
        "a-process-that-goes-by-itself",
        "A=\"$LAB/x\" setsid sleep 1 >/dev/null 2>&1 & named $!",
        "x run left nothing behind",
    ),
    (
        "a-process-by-its-environment",
        "SETTLE=1; A=\"$LAB/x\" setsid sleep 300 >/dev/null 2>&1 & echo $! >\"$LAB.pid\"; named $!",
        "leftover process",
    ),
    (
        "a-process-by-its-command-line",
        "SETTLE=1; (exec -a \"$LAB/x\" sleep 300) >/dev/null 2>&1 & echo $! >\"$LAB.pid\"; named $!",
        "leftover process",
    ),
    (
        "a-mount-in-another-namespace",
        "SETTLE=1; mkdir \"$LAB/at\"; mkfifo \"$LAB.up\"
         unshare -Urm sh -c 'mount -t tmpfs none \"$1/at\" && : >\"$1.up\"; exec sleep 300' sh \"$LAB\" >/dev/null 2>&1 &
         echo $! >\"$LAB.pid\"; read -r _ <\"$LAB.up\" || :",
        "leftover mount",
    ),
    ("a-file", "touch \"$LAB/kept\"", "leftover files"),
    (
        "a-folder-no-one-may-enter",
        "mkdir -p \"$LAB/x/y\"; chmod 000 \"$LAB/x/y\" \"$LAB/x\"",
        "leftover files",
    ),
];

/// Waits until the process `$1` names the lab, on its command line or in its environment.
const NAMED: &str = r#"named() {
  local tries=0
  until grep -qaF "$LAB" "/proc/$1/environ" "/proc/$1/cmdline" 2>/dev/null; do
    tries=$((tries + 1)); [ "$tries" -lt 500 ] || return 1; sleep 0.02
  done
}"#;

/// The end of a run says each thing the run left, fails for it and cleans it up. It waits for what
/// is about to go, and not for ever for what is not.
pub fn leftovers_are_seen() {
    let lab = Lab::new();
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/leftovers.sh");
    let end = |(name, leaves, _): &(&str, &str, &str)| {
        let script = format!(
            "set -euo pipefail\nsource \"$1\"\nLAB=\"$2/$3\"\nmkdir \"$LAB\"\nguard x\n{NAMED}\n{leaves}\n"
        );
        Command::new("bash")
            .args(["-c", &script, "a-run"])
            .arg(&library)
            // In two, or the script would name its own lab.
            .arg(lab.root.join("tmp"))
            .arg(name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("bash")
    };
    let runs: Vec<_> = LEFT.iter().map(end).collect();
    let outs: Vec<Output> = runs
        .into_iter()
        .map(|run| finish(run, Duration::from_secs(120)))
        .collect();

    let mut wrong = Vec::new();
    for ((name, _, says), out) in LEFT.iter().zip(&outs) {
        let at = lab.root.join("tmp").join(name);
        let clean = says.ends_with("nothing behind");
        let said = text(out);
        if out.status.success() != clean || !said.contains(says) || at.exists() {
            wrong.push(format!("{name}: {:?}: {said}", out.status));
        }
        let Ok(pid) = fs::read_to_string(at.with_extension("pid")) else {
            continue;
        };
        let pid: u32 = pid.trim().parse().expect("a process ID");
        let gone = || fs::read(format!("/proc/{pid}/cmdline")).map_or(true, |line| line.is_empty());
        // The mount alone names the lab, so its process is this test's to stop.
        if name.contains("mount") {
            lab::signal(pid, Signal::KILL);
        }
        if !eventually(Duration::from_secs(20), gone) {
            wrong.push(format!("{name}: process {pid} runs on"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
