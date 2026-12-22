//! The filter's lifetime: it stops, and the host can confirm its unmount, whether the provider
//! exits or is killed, the launcher is stopped or killed, or a second launcher starts.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use launch::mounts::holders;
use rustix::fs::{Mode, OFlags};
use rustix::process::Signal;

use crate::escape::{host_filter, stop_host_filter};
use crate::lab::{
    Lab, Shape, assert_nothing_left, eventually, finish, kill_group, nonce, processes_naming, sh,
    signal, text, wait_for_file,
};
use crate::procs::{Role, chain};

pub const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;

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
    // The shell's own convention, which the launcher keeps: 128 plus the signal's number.
    assert_eq!(out.status.code(), Some(128 + 9), "{}", text(&out));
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
    assert!(
        !holders(&lab.mount()).unwrap().is_empty(),
        "the mount while it runs"
    );
    signal(child.id(), Signal::KILL);
    let _ = child.wait();
    assert_nothing_left(&lab);
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "the next start: {}", text(&out));
    assert_nothing_left(&lab);
}

/// A second launcher for the same bot waits for the first no longer than it may, then refuses to
/// start, and leaves the first alone.
pub fn second_start() {
    let lab = Lab::new();
    let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let came = std::time::Instant::now();
    let second = lab.run_script("touch \"$P/.lab-second\"", &[]);
    assert!(came.elapsed() >= launch::queue::WAIT, "it did not wait");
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

/// A lab whose starts wait `seconds` for the lock, where the limit is not the point.
pub fn waits(seconds: u16) -> Lab {
    let mut lab = Lab::new();
    lab.settings["wait_seconds"] = serde_json::json!(seconds);
    lab
}

/// Notes when it runs and when it ends, in the order the host reads.
fn noted(name: &str) -> String {
    format!(r#"echo "{name} in" >>"$P/.lab-order"; sleep 0.5; echo "{name} out" >>"$P/.lab-order""#)
}

/// Whether `launcher` has `path` open.
pub fn opened(launcher: &std::process::Child, path: &Path) -> bool {
    let open = fs::read_dir(format!("/proc/{}/fd", launcher.id()));
    let mut open = open.into_iter().flatten().flatten();
    open.any(|fd| fs::read_link(fd.path()).is_ok_and(|to| to == path))
}

/// Waits until `launcher` stands in the queue at `place`, 1 being the next to run.
pub fn wait_for_place(lab: &Lab, launcher: &std::process::Child, place: usize) {
    let place = lab.private.join(format!("waiting-{place}"));
    let there = eventually(Duration::from_secs(20), || opened(launcher, &place));
    assert!(there, "no start waits at {}", place.display());
}

/// Starts that find a session open wait for it, holding no process and making nothing, and run
/// one at a time in the order they came. A stop signal ends one that waits.
pub fn waiting_starts() {
    let lab = waits(120);
    let mut first = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut first);
    let start = |name: &str| {
        let script = noted(name);
        lab.launch(&["-c", script.as_str()])
            .spawn()
            .expect("one that waits")
    };
    let second = start("second");
    wait_for_place(&lab, &second, 1);
    let stopped = start("stopped");
    wait_for_place(&lab, &stopped, 2);
    let third = start("third");
    wait_for_place(&lab, &third, 3);
    for waits in [&second, &third] {
        let children = format!("/proc/{0}/task/{0}/children", waits.id());
        assert_eq!(fs::read_to_string(children).expect("its children"), "");
    }
    signal(stopped.id(), Signal::TERM);
    let stopped = finish(stopped, Duration::from_secs(5));
    assert!(!stopped.status.success(), "{}", text(&stopped));
    assert!(first.try_wait().expect("wait").is_none(), "the first ended");
    let order = || fs::read_to_string(lab.project.join(".lab-order")).unwrap_or_default();
    assert_eq!(order(), "", "beside the first");

    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    for (what, child) in [("first", first), ("second", second), ("third", third)] {
        let out = finish(child, Duration::from_secs(60));
        assert!(out.status.success(), "{what}: {}", text(&out));
    }
    assert_eq!(order(), "second in\nsecond out\nthird in\nthird out\n");
    let refused = launch::refused::read(&lab.private.join("refused")).expect("the refusals");
    assert!(refused.is_empty(), "{refused:?}");
    assert_nothing_left(&lab);
}

/// A start that waits for one that is killed runs, though the kernel takes a moment to end the
/// killed one's mount.
pub fn waiting_for_a_killed_start() {
    for _ in 0..5 {
        let lab = waits(120);
        let mut first = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
        wait_for_file(&lab.project.join(".lab-up"), &mut first);
        let second = lab.launch(&["-c", "exit 0"]).spawn().expect("a second");
        wait_for_place(&lab, &second, 1);
        signal(first.id(), Signal::KILL);
        let _ = first.wait();
        let out = finish(second, Duration::from_secs(60));
        assert!(out.status.success(), "{}", text(&out));
        assert_nothing_left(&lab);
    }
}

/// Says who it is, `times` over, in the order the host reads.
fn here(times: u32) -> String {
    format!(
        r#"read -r me </proc/sys/kernel/random/uuid; n=0
while [ "$n" -lt {times} ]; do n=$((n + 1)); echo "$me" >>"$P/.lab-here"; sleep 0.1; done"#
    )
}

/// A launcher that ends as soon as its namespace's bubblewrap is there, before that one asked to
/// end with it, while another start waits for the lock. What is left of the first ends too, and
/// keeps the lock until then, so the other runs, and never beside it.
pub fn orphaned_start() {
    std::thread::scope(|scope| {
        let each = [Signal::KILL, Signal::TERM]
            .map(|sig| scope.spawn(move || (0..5).for_each(|n| orphaned_round(sig, n))));
        for rounds in each {
            rounds.join().expect("a round failed");
        }
    });
}

fn orphaned_round(sig: Signal, round: u32) {
    let mut lab = waits(20);
    // The first has no mount yet when the other looks for one.
    let slow = lab.root.join("slow-filter");
    let filter = lab.settings["tools"]["gitfilter"].as_str().expect("a path");
    let script = format!("#!/bin/sh\nsleep 0.5 </dev/null\nexec '{filter}' \"$@\"\n");
    fs::write(&slow, script).expect("a slow filter");
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o755)).expect("0755");
    lab.settings["tools"]["gitfilter"] = serde_json::json!(slow);

    // Left alone, it runs longer than the other waits.
    let first = lab.launch(&["-c", &here(400)]).spawn();
    let first = first.expect("the first launcher");
    let holds = eventually(Duration::from_secs(20), || {
        opened(&first, &lab.private.join("lock"))
    });
    assert!(holds, "the first start never took the lock");
    let second = lab.launch(&["-c", &here(8)]).spawn();
    let second = second.expect("the second launcher");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    // No pause: a millisecond later bubblewrap has asked to end with the launcher.
    while !starts_bwrap(first.id()) {
        assert!(std::time::Instant::now() < deadline, "no bubblewrap");
    }
    signal(first.id(), sig);
    let first = finish(first, Duration::from_secs(60));
    let second = finish(second, Duration::from_secs(60));
    if sig == Signal::TERM {
        // It was there to hear it, and saw its namespace end.
        assert_eq!(first.status.code(), Some(143), "{}", text(&first));
    }

    let ran = fs::read_to_string(lab.project.join(".lab-here")).unwrap_or_default();
    let mut turns: Vec<&str> = ran.lines().collect();
    turns.dedup();
    let ids: std::collections::BTreeSet<&&str> = turns.iter().collect();
    println!(
        "  {sig:?} {round}: {} ran, in {} turns; the second: {}",
        ids.len(),
        turns.len(),
        second.status
    );
    // One that comes back after another was there ran beside it.
    assert_eq!(ids.len(), turns.len(), "two at once: {ran}");
    assert!(second.status.success(), "{}", text(&second));
    assert_nothing_left(&lab);
}

fn starts_bwrap(launcher: u32) -> bool {
    let children = fs::read_to_string(format!("/proc/{launcher}/task/{launcher}/children"));
    children.unwrap_or_default().split_whitespace().any(|pid| {
        fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| name.trim() == "bwrap")
    })
}

/// A mount left at the mount point, on the host or in another namespace, stops the launcher
/// before it starts anything. Once it is gone, the launcher starts.
pub fn leftover_mount() {
    let lab = waits(0);
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "{}", text(&out));

    let mut filter = host_filter(&lab);
    let refused = lab.run_script("touch \"$P/.lab-ran\"", &[]);
    stop_host_filter(&lab, &mut filter);
    assert_eq!(refused.status.code(), Some(125), "{}", text(&refused));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("still mounted"));
    // The owner is told, though the caller drops standard error.
    let told = launch::refused::read(&lab.private.join("refused")).expect("the refusals");
    let told = told.iter().map(|(_, one)| one.as_ref().expect("a refusal"));
    let told: Vec<&str> = told.map(|one| one.reason.as_str()).collect();
    assert!(told.len() == 1 && told[0].contains("still"), "{told:?}");

    let mut holder = mount_holder(&lab);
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

/// A process with a mount at the mount point in a mount namespace of its own.
fn mount_holder(lab: &Lab) -> std::process::Child {
    let ready = lab.root.join("tmp/holder-ready");
    let holder = Command::new("/usr/bin/unshare")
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
    holder
}

/// A start that takes the lock at the end of its wait still gives the mount of a last session the
/// moment the kernel takes to end it.
pub fn mount_that_goes_late() {
    let lab = waits(0);
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "{}", text(&out));
    let mut holder = mount_holder(&lab);
    let start = lab.launch(&["-c", "exit 0"]).spawn();
    let mut start = start.expect("the launcher");
    let lock = lab.private.join("lock");
    let there = eventually(Duration::from_secs(20), || opened(&start, &lock));
    std::thread::sleep(Duration::from_millis(500));
    let waits = start.try_wait().expect("wait").is_none();
    kill_group(holder.id());
    let _ = holder.wait();
    let out = finish(start, Duration::from_secs(60));
    assert!(there && waits, "it gave the mount no time: {}", text(&out));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
}

/// Two starts for the same bot, the first held at a sync point after it took the lock and before
/// it mounts anything: the owner's git it runs reads an include that is a FIFO, and waits there
/// until the test writes to it (`exp/fifo-include.out`). The second start, made in that window,
/// finds nothing mounted, so only the lock can stop it.
pub fn held_start() {
    let lab = waits(1);
    let hold = lab.root.join("tmp/hold");
    let made = Command::new("/usr/bin/mkfifo")
        .env_clear()
        .arg(&hold)
        .status()
        .expect("mkfifo");
    assert!(made.success(), "mkfifo: {made}");
    let include = hold.to_str().expect("a UTF-8 path");
    lab.git_ok(&lab.project, &["config", "include.path", include]);
    let mut first = lab
        .launch(&["-c", "exit 0"])
        .spawn()
        .expect("the first launcher");
    let mut writer = None;
    let held = eventually(Duration::from_secs(60), || {
        let flags = OFlags::WRONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        // Opens only once a reader has the FIFO open: the first start's git.
        writer = rustix::fs::open(&hold, flags, Mode::empty()).ok();
        writer.is_some() || first.try_wait().is_ok_and(|s| s.is_some())
    });
    let mounted = holders(&lab.mount()).expect("the host's mounts");
    let mut second = lab
        .launch(&["-c", "exit 0"])
        .spawn()
        .expect("the second launcher");
    let stopped = eventually(Duration::from_secs(20), || {
        second.try_wait().is_ok_and(|s| s.is_some())
    });
    // The release: a plain file in the FIFO's place for git's later reads of the include, then
    // the end of the FIFO for the read that waits.
    let plain = lab.root.join("tmp/hold.plain");
    fs::write(&plain, "").expect("a plain include");
    fs::rename(&plain, &hold).expect("in the FIFO's place");
    drop(writer.take());
    let second = finish(second, Duration::from_secs(60));
    let first = finish(first, Duration::from_secs(60));
    println!("  first: {}; second: {}", first.status, second.status);
    assert!(held, "the first start never read the owner's include");
    assert!(
        mounted.is_empty(),
        "held, the first start had mounted: {mounted:?}"
    );
    assert!(stopped, "the second start went on: {}", text(&second));
    assert_eq!(second.status.code(), Some(125), "{}", text(&second));
    assert!(
        String::from_utf8_lossy(&second.stderr).contains("another launcher runs this bot"),
        "{}",
        text(&second)
    );
    assert!(first.status.success(), "{}", text(&first));
    assert_nothing_left(&lab);
    // With the first ended, the same start runs: the lock alone stopped it.
    let again = lab.run_script("exit 0", &[]);
    assert!(again.status.success(), "{}", text(&again));
    assert_nothing_left(&lab);
}

/// Two starts for the same bot, spawned together so both pass the leftover-mount check before
/// either mounts. Only the lock tells them apart: exactly one runs its provider, and the other
/// stops before reading or making anything.
pub fn racing_starts() {
    let lab = waits(1);
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "the first start: {}", text(&out));
    // One settings file and so one provider for both, which names itself at each start.
    let wait = r#"read -r me </proc/sys/kernel/random/uuid; touch "$P/.lab-up-$me"
while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;
    let up = || -> Vec<PathBuf> {
        let entries = fs::read_dir(&lab.project).expect("the project").flatten();
        let named = |e: &fs::DirEntry| e.file_name().to_string_lossy().starts_with(".lab-up-");
        entries.filter(named).map(|e| e.path()).collect()
    };
    for round in 0..5 {
        let first = lab.launch(&["-c", wait]);
        let second = lab.launch(&["-c", wait]);
        let mut children = [first, second].map(|mut c| c.spawn().expect("a launcher"));
        let settled = eventually(Duration::from_secs(60), || {
            let ended = |c: &mut std::process::Child| c.try_wait().is_ok_and(|s| s.is_some());
            up().len()
                + children
                    .iter_mut()
                    .filter_map(|c| ended(c).then_some(()))
                    .count()
                >= 2
        });
        // Each provider has had its time to start once the other launcher is up.
        std::thread::sleep(Duration::from_secs(2));
        let running = up().len();
        fs::write(lab.project.join(".lab-stop"), "").expect("stop");
        let outs = children.map(|c| finish(c, Duration::from_secs(60)));
        for left in up().into_iter().chain([lab.project.join(".lab-stop")]) {
            fs::remove_file(left).expect("the round's file");
        }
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

/// A launcher's folder that is a bind mount of a folder inside the project, or inside the
/// owner's git directory where a linked worktree keeps it apart from the project, passes every
/// check by path, and the filter cannot tell it. The launcher compares the folders on disk and
/// stops before it starts anything. The bind lives in a user and mount namespace of the test's
/// own, where the launcher runs. A mount at a folder the bot writes is refused whatever its
/// source, so the bind from the owner's git, and the same folder bound from outside both, stop
/// at that rule, which the tools' check runs before the owner's git is read; the launcher still
/// starts in such a namespace when nothing is bound where the bot writes
/// (`a_tool_bound_below_the_state_is_refused`, its control).
pub fn private_bound_from_the_project() {
    let lab = Lab::new();
    let inside = bound_run(&lab, &lab.project.join("src"));
    let elsewhere = lab.root.join("tmp/elsewhere");
    fs::create_dir(&elsewhere).expect("a folder outside the project");
    let control = bound_run(&lab, &elsewhere);
    let linked = Lab::with(Shape::LinkedWorktree);
    let owner_git = linked.main.join(".git/lab-private");
    fs::create_dir(&owner_git).expect("a folder in the owner's git directory");
    let in_owner_git = bound_run(&linked, &owner_git);
    println!(
        "  bound from the project: {inside:?}; from the owner's git: {in_owner_git:?}; control: \
         {control:?}"
    );
    assert_eq!(
        inside,
        (Some(125), ON_DISK, false),
        "bound from the project"
    );
    assert_eq!(
        in_owner_git,
        (Some(125), A_MOUNT, false),
        "bound from the owner's git"
    );
    assert_eq!(control, (Some(125), A_MOUNT, false), "bound from elsewhere");
}

const ON_DISK: &str = "one inside the other on disk";
const A_MOUNT: &str = "is at or below a folder the bot writes";

/// Runs the launcher with `source` bound at the lab's launcher folder: its exit code, which of
/// the two refusals it gave, if any, and whether the provider ran.
fn bound_run(lab: &Lab, source: &Path) -> (Option<i32>, &'static str, bool) {
    fs::set_permissions(source, fs::Permissions::from_mode(0o700)).expect("0700");
    let launcher = lab.launch(&["-c", "touch \"$P/.lab-ran\""]);
    let mut command = Command::new("/usr/bin/unshare");
    command
        .args(["--user", "--map-root-user", "--mount", "/bin/sh", "-c"])
        // Back to this user's own uid in a namespace below, as bubblewrap needs, with the bind
        // in sight.
        .arg(
            r#"mount --bind "$1" "$2" || exit 90; u=$3 g=$4; shift 4
            exec /usr/bin/unshare --user --map-user="$u" --map-group="$g" -- "$@""#,
        )
        .arg("bind")
        .arg(source)
        .arg(&lab.private)
        .arg(rustix::process::getuid().as_raw().to_string())
        .arg(rustix::process::getgid().as_raw().to_string())
        .arg(launcher.get_program())
        .args(launcher.get_args())
        .env_clear()
        .envs(launcher.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let out = finish(
        command.spawn().expect("the launcher"),
        Duration::from_secs(60),
    );
    // The namespace, and the mount in it, end with the launcher.
    let root = lab.root.to_string_lossy().into_owned();
    assert!(
        eventually(Duration::from_secs(20), || processes_naming(&root)
            .is_empty()),
        "a process of the lab outlived the launcher"
    );
    let ran = lab.project.join(".lab-ran");
    let result = (
        out.status.code(),
        [ON_DISK, A_MOUNT]
            .into_iter()
            .find(|said| String::from_utf8_lossy(&out.stderr).contains(said))
            .unwrap_or(""),
        ran.exists(),
    );
    let _ = fs::remove_file(ran);
    result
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

/// A second start after the bot filled its git directory with programs: the launcher runs none
/// of them.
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

/// A `private` folder in a place of the home that host programs read and run, `~/.config` here,
/// is refused: the bot writes its git directory and the mount point through the mount. The start
/// stops before the provider runs. The controls are a dot folder the jail does not name, and the
/// lab's own folder, outside the home.
pub fn private_in_a_home_place_programs_read() {
    let mut lab = Lab::new();
    let dotted = lab.home.join(".config/foldbots-lab/bot");
    fs::create_dir_all(&dotted).expect("a folder in ~/.config");
    fs::set_permissions(&dotted, fs::Permissions::from_mode(0o700)).expect("0700");
    lab.settings["private"] = serde_json::json!(dotted);
    let out = lab.run_script(r#"touch "$P/.lab-ran""#, &[]);
    let said = String::from_utf8_lossy(&out.stderr).contains("host programs trust it");
    let ran = lab.project.join(".lab-ran").exists();
    assert!(
        holders(&dotted.join("mnt")).unwrap().is_empty(),
        "a mount was left"
    );
    println!(
        "  in ~/.config: exit {:?}, refused as trusted {said}, ran {ran}",
        out.status.code()
    );
    assert_eq!((out.status.code(), said, ran), (Some(125), true, false));

    let mut unnamed = Lab::new();
    let other = unnamed.home.join(".foldbots-lab/bot");
    fs::create_dir_all(&other).expect("a dot folder the jail does not name");
    fs::set_permissions(&other, fs::Permissions::from_mode(0o700)).expect("0700");
    unnamed.settings["private"] = serde_json::json!(other);
    let out = unnamed.run_script(r#"touch "$P/.lab-ran""#, &[]);
    let ran = unnamed.project.join(".lab-ran").exists();
    println!(
        "  control in ~/.foldbots-lab: exit {:?}, ran {ran}",
        out.status.code()
    );
    assert_eq!((out.status.code(), ran), (Some(0), true), "{}", text(&out));
    assert!(
        holders(&other.join("mnt")).unwrap().is_empty(),
        "a mount was left"
    );

    let control = Lab::new();
    let out = control.run_script(r#"touch "$P/.lab-ran""#, &[]);
    let ran = control.project.join(".lab-ran").exists();
    println!(
        "  control outside the home: exit {:?}, ran {ran}",
        out.status.code()
    );
    assert_eq!((out.status.code(), ran), (Some(0), true), "{}", text(&out));
    assert_nothing_left(&control);
}

/// The capability sets every thread of `pid` holds, as `/proc` shows them, by the thread's name:
/// effective and permitted, nonzero for any capability.
fn thread_capabilities(pid: u32) -> Vec<(String, bool, bool)> {
    let mut found = Vec::new();
    for task in fs::read_dir(format!("/proc/{pid}/task"))
        .expect("the threads")
        .flatten()
    {
        let status = fs::read_to_string(task.path().join("status")).expect("a thread's status");
        let set = |name: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(name))
                .is_some_and(|v| v.trim().chars().any(|c| c != '0'))
        };
        let name = status.lines().find_map(|l| l.strip_prefix("Name:"));
        let name = name.expect("a thread's name").trim().to_owned();
        found.push((name, set("CapEff:"), set("CapPrm:")));
    }
    found
}

/// While the jail runs, no thread of the inner half holds a capability: the threads it starts
/// come after it drops them, the one that carries the provider's standard input among them, which
/// lives while the engine keeps its end open. The control is the filter, which holds
/// `CAP_SYS_ADMIN` in the namespace to mount, read the same way.
pub fn inner_half_threads_hold_no_capability() {
    let lab = Lab::new();
    let mut command = lab.launch(&["-c", WAIT]);
    let mut child = command.stdin(Stdio::piped()).spawn().expect("the launcher");
    let engine = child.stdin.take().expect("a pipe");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let processes = chain(child.id());
    let of = |role: Role| {
        processes
            .iter()
            .find(|p| p.role == role)
            .map(|p| thread_capabilities(p.pid))
            .unwrap_or_default()
    };
    let (inner, filter) = (of(Role::InnerHalf), of(Role::Filter));
    drop(engine);
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
    println!("  inner half's threads (effective, permitted): {inner:?}; filter's: {filter:?}");
    assert!(
        inner.iter().any(|(name, ..)| name == "input"),
        "the thread of the standard input is not among them: {inner:?}"
    );
    assert!(
        inner.iter().all(|(_, eff, prm)| !eff && !prm),
        "a thread of the inner half holds a capability: {inner:?}"
    );
    assert!(
        filter.iter().any(|(_, eff, _)| *eff),
        "control: the filter shows no capability: {filter:?}"
    );
}

/// The filter killed while the provider runs: the inner half ends the jail, the launcher exits
/// with its own status for it, and nothing is left.
pub fn filter_killed() {
    let lab = Lab::new();
    let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let filter: Vec<u32> = chain(child.id())
        .iter()
        .filter(|p| p.role == Role::Filter)
        .map(|p| p.pid)
        .collect();
    assert_eq!(filter.len(), 1, "the filter's process: {filter:?}");
    signal(filter[0], Signal::KILL);
    let out = finish(child, Duration::from_secs(60));
    println!("  launcher: {}", out.status);
    assert_eq!(out.status.code(), Some(124), "{}", text(&out));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("the filter ended while the jail ran"),
        "{}",
        text(&out)
    );
    assert_nothing_left(&lab);
}

/// A socket the bot leaves at the top of its git directory, or a link there to one (here, deep
/// in the bot's state), stops the next start: the jail refuses to bind a folder that holds a
/// socket at its top level (`jail::paths::no_socket`). The caller clears it by removing it from
/// `<private>/git` while no launcher runs, and the start after works.
pub fn a_socket_left_in_the_bot_git_stops_the_next_start() {
    for (name, script) in [
        (
            "sock",
            r#"cd "$P/.git" && exec /usr/bin/python3 -c 'import socket; socket.socket(socket.AF_UNIX).bind("sock")'"#,
        ),
        (
            "link",
            r#"mkdir -p "$HOME/deep" && cd "$HOME/deep" && /usr/bin/python3 -c 'import socket; socket.socket(socket.AF_UNIX).bind("sock")' && ln -s "$HOME/deep/sock" "$P/.git/link""#,
        ),
    ] {
        let lab = Lab::new();
        let out = lab.run_script(script, &[]);
        assert!(
            out.status.success(),
            "{name}: the bot's run: {}",
            text(&out)
        );
        let left = lab.bot_git().join(name);
        assert!(
            fs::symlink_metadata(&left).is_ok(),
            "{name}: the bot left it"
        );
        let out = lab.run_script("exit 0", &[]);
        println!(
            "  {name}: next start: {} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
        assert_eq!(out.status.code(), Some(125), "{name}: {}", text(&out));
        fs::remove_file(&left).expect("the caller clears it");
        let out = lab.run_script("exit 0", &[]);
        assert!(
            out.status.success(),
            "{name}: after clearing: {}",
            text(&out)
        );
        assert_nothing_left(&lab);
    }
}
