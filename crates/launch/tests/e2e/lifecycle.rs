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

/// Two starts for the same bot, spawned together so both pass the leftover-mount check before
/// either mounts. Only the lock tells them apart: exactly one runs its provider, and the other
/// stops before reading or making anything.
pub fn racing_starts() {
    let lab = Lab::new();
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "the first start: {}", text(&out));
    let up = |n: usize| lab.project.join(format!(".lab-up-{n}"));
    let wait = r#"touch "$P/.lab-up-$1"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;
    for round in 0..5 {
        let (a, b) = (2 * round, 2 * round + 1);
        let first = lab.launch(&["-c", wait, "provider", &a.to_string()]);
        let second = lab.launch(&["-c", wait, "provider", &b.to_string()]);
        let mut children = [first, second].map(|mut c| c.spawn().expect("a launcher"));
        let settled = eventually(Duration::from_secs(60), || {
            children
                .iter_mut()
                .zip([a, b])
                .all(|(c, n)| up(n).exists() || c.try_wait().is_ok_and(|s| s.is_some()))
        });
        // Each provider has had its time to start once the other launcher is up.
        std::thread::sleep(Duration::from_secs(2));
        let running = [a, b].into_iter().filter(|n| up(*n).exists()).count();
        fs::write(lab.project.join(".lab-stop"), "").expect("stop");
        let outs = children.map(|c| finish(c, Duration::from_secs(60)));
        let _ = fs::remove_file(lab.project.join(".lab-stop"));
        let refused = outs
            .iter()
            .filter(|o| {
                o.status.code() == Some(125)
                    && String::from_utf8_lossy(&o.stderr).contains("another launcher runs this bot")
            })
            .count();
        println!("  round {round}: providers up {running}, refused by the lock {refused}");
        assert!(settled, "round {round}: neither launcher settled");
        assert_eq!(
            (running, refused),
            (1, 1),
            "round {round}: one provider runs and the lock stops the other"
        );
        assert_nothing_left(&lab);
    }
}

/// Programs the bot names in its own git directory: in its config, as hooks, and through a
/// hooks path. The control is what the launcher must never do: run the host's git with that
/// directory as `GIT_DIR`.
const PLANT: &str = r#"
cd "$P" || exit 90
printf '#!/bin/sh\nprintf "restart\\t%%s\\t%%s\\n" "${0##*/}" "${LAB_ACTOR:-host}" >>"%s"\n' "$MARK" >.lab-prog.sh
chmod 755 .lab-prog.sh
mkdir -p .lab-hooks .git/hooks
for h in pre-commit post-checkout post-index-change reference-transaction; do
  cp .lab-prog.sh ".git/hooks/$h"; cp .lab-prog.sh ".lab-hooks/$h"
done
for kv in "core.fsmonitor=$P/.lab-prog.sh" "core.pager=$P/.lab-prog.sh" \
  "core.editor=$P/.lab-prog.sh" "core.sshCommand=$P/.lab-prog.sh" \
  "alias.lab=!$P/.lab-prog.sh" "core.hooksPath=$P/.lab-hooks"; do
  git config "${kv%%=*}" "${kv#*=}"
done
git config --list >"$P/.lab-report" 2>&1
"#;

/// A second start, and the launcher's plan, after the bot filled its git directory with
/// programs: the launcher runs none of them.
pub fn restart_runs_nothing_of_the_bot() {
    let lab = Lab::new();
    let out = lab.run_script(PLANT, &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        lab.read_report().contains("alias.lab="),
        "{}",
        lab.read_report()
    );
    let mark = || fs::read_to_string(&lab.mark).unwrap_or_default();
    let before = mark();

    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "{}", text(&out));
    let plan = Command::new(crate::lab::launcher())
        .arg("plan")
        .arg(&lab.settings_file)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &lab.home)
        .output()
        .expect("plan");
    assert!(plan.status.success(), "{}", text(&plan));
    assert_eq!(before, mark(), "the launcher ran a program of the bot's");
    assert_nothing_left(&lab);

    let mut control = Command::new(crate::lab::GIT);
    lab.host_env(&mut control, "/usr/bin:/bin");
    let ran = control
        .env("GIT_DIR", lab.bot_git())
        .env("LAB_ACTOR", "host")
        .arg("lab")
        .output()
        .expect("the control");
    assert_ne!(
        before,
        mark(),
        "control: git with the bot's GIT_DIR ran nothing: {ran:?}"
    );
}
