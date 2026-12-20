//! The filter's lifetime: it stops, and the host can confirm its unmount, whether the provider
//! exits or is killed, the launcher is stopped or killed, or a second launcher starts.

use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use launch::mounts::holders;
use rustix::process::Signal;

use crate::escape::{host_filter, stop_host_filter};
use crate::lab::{
    Lab, assert_nothing_left, eventually, finish, kill_group, nonce, processes_naming, sh, signal,
    text, wait_for_file,
};

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;

pub fn provider_exits() {
    let lab = Lab::new();
    let out = lab.run_script("exit 7", &[]);
    assert_eq!(out.status.code(), Some(7), "{}", text(&out));
    assert_nothing_left(&lab);
}

/// The provider is killed from the host; the launcher ends and stops the filter.
pub fn provider_killed() {
    let lab = Lab::new();
    let mark = format!("provider-{}", nonce());
    let mut child = lab
        .launch(&["-c", WAIT, &mark])
        .spawn()
        .expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let shell = format!("{} -c ", sh().display());
    let provider: Vec<u32> = processes_naming(&mark)
        .into_iter()
        .filter(|(_, cmdline)| cmdline.starts_with(&shell))
        .map(|(pid, _)| pid)
        .collect();
    assert_eq!(provider.len(), 1, "the provider's process: {provider:?}");
    signal(provider[0], Signal::KILL);
    let out = finish(child, Duration::from_secs(60));
    println!("  launcher: {}", out.status);
    assert!(!out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
}

/// SIGTERM and SIGINT to the launcher alone stop the provider and the filter, and the launcher
/// reports the signal.
pub fn launcher_terminated() {
    for (sig, code) in [(Signal::TERM, 143), (Signal::INT, 130), (Signal::HUP, 129)] {
        let lab = Lab::new();
        let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
        wait_for_file(&lab.project.join(".lab-up"), &mut child);
        signal(child.id(), sig);
        let out = finish(child, Duration::from_secs(60));
        assert_eq!(out.status.code(), Some(code), "{sig:?}: {}", text(&out));
        assert_nothing_left(&lab);
    }
}

/// SIGKILL to the launcher alone: the kernel ends the namespace, and the next start finds
/// nothing in its way.
pub fn launcher_killed() {
    let lab = Lab::new();
    let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    assert!(!holders(&lab.mount()).is_empty(), "the mount while it runs");
    signal(child.id(), Signal::KILL);
    let _ = child.wait();
    assert_nothing_left(&lab);
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "the next start: {}", text(&out));
    assert_nothing_left(&lab);
}

/// A second launcher for the same bot refuses to start and leaves the first alone.
pub fn second_start() {
    let lab = Lab::new();
    let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let second = lab.run_script("touch \"$P/.lab-second\"", &[]);
    assert_eq!(second.status.code(), Some(125), "{}", text(&second));
    assert!(
        String::from_utf8_lossy(&second.stderr).contains("another launcher runs this bot"),
        "{}",
        text(&second)
    );
    assert!(!lab.project.join(".lab-second").exists());
    assert!(
        child.try_wait().expect("wait").is_none(),
        "the first one ended"
    );
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
}

/// A mount left at the mount point, on the host or in another namespace, stops the launcher
/// before it starts anything. Once it is gone, the launcher starts.
pub fn leftover_mount() {
    let lab = Lab::new();
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "{}", text(&out));

    let mut filter = host_filter(&lab);
    let refused = lab.run_script("touch \"$P/.lab-ran\"", &[]);
    stop_host_filter(&lab, &mut filter);
    assert_eq!(refused.status.code(), Some(125), "{}", text(&refused));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("still mounted"));

    let ready = lab.root.join("tmp/holder-ready");
    let mut holder = Command::new("/usr/bin/unshare")
        .args(["--user", "--map-root-user", "--mount", "/bin/sh", "-c"])
        .arg("mount -t tmpfs lab \"$1\" && touch \"$2\" && exec sleep 600")
        .arg("holder")
        .arg(lab.mount())
        .arg(&ready)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("a namespace that holds a mount");
    assert!(
        eventually(Duration::from_secs(20), || ready.exists()),
        "the holder did not mount"
    );
    let refused_ns = lab.run_script("touch \"$P/.lab-ran\"", &[]);
    kill_group(holder.id());
    let _ = holder.wait();
    assert_eq!(refused_ns.status.code(), Some(125), "{}", text(&refused_ns));
    let said = String::from_utf8_lossy(&refused_ns.stderr).into_owned();
    assert!(
        said.contains("still mounted") && said.contains(&holder.id().to_string()),
        "{said}"
    );
    assert!(!lab.project.join(".lab-ran").exists());

    let out = lab.run_script("touch \"$P/.lab-ran\"", &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(lab.project.join(".lab-ran").exists());
    assert_nothing_left(&lab);
}
