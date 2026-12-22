//! What passes along the launcher's chain of processes (the launcher, its namespace's
//! bubblewrap, its inner half, the filter, the jail's bubblewrap, the entry) and what must not:
//! the provider's standard input and output pass; descriptors, command lines and environments
//! of the chain do not reach the provider.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use command_fds::{CommandFdExt, FdMapping};

use crate::input::{initialize, request};
use crate::lab::{Lab, assert_nothing_left, finish, launcher, nonce, text, wait_for_file};
use crate::procs::{Role, chain, seen};

/// The provider reads the engine's lines, each written again, on a pipe of its own that ends when
/// the engine's does, and writes to the launcher's standard output and error, byte for byte. The
/// jail's filter goes to bubblewrap on a descriptor of its own.
pub fn stdio_passes_through() {
    let lab = Lab::new();
    let input = lab.root.join("tmp/input");
    let (opens, asks) = (initialize(), request(r#"{"subtype":"get_settings"}"#));
    fs::write(&input, format!("{opens}\n  {asks}\t\n")).expect("the input");
    let mut command = lab.launch(&["-c", r"cat; printf 'end\0\377\n'; echo to-stderr >&2"]);
    command.stdin(fs::File::open(&input).expect("the input"));
    let out = finish(
        command.spawn().expect("the launcher"),
        Duration::from_secs(60),
    );
    assert!(out.status.success(), "{}", text(&out));
    let mut expected = format!("{opens}\n{asks}\nend\0").into_bytes();
    expected.extend([0xff, b'\n']);
    assert!(
        out.stdout == expected,
        "the provider's output is its input and `end`: {}",
        text(&out)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("to-stderr"),
        "the provider's standard error reaches the launcher's"
    );
}

/// Looks for each needle of a file in the command line or the environment of every process it
/// may read, and writes only whether it found it, then lists each process by name and by what
/// it could read.
const SEEK: &str = r#"
NEEDLES=$2 OUT=$3
found=
seen=0
listing=
for d in /proc/[0-9]*; do
  cmd=$(tr '\0' '\n' 2>/dev/null <"$d/cmdline") || continue
  env=$(tr '\0' '\n' 2>/dev/null <"$d/environ") && readable=1 || readable=0
  seen=$((seen + 1))
  listing="$listing
proc	$(cat "$d/comm" 2>/dev/null)	cmdline	environ:$readable"
  while IFS='	' read -r kind name needle; do
    case "$kind" in cmdline) text=$cmd ;; *) text=$env ;; esac
    case "$text" in *"$needle"*) found="$found $kind:$name" ;; esac
  done <"$NEEDLES"
done
{
  while IFS='	' read -r kind name needle; do
    case " $found " in *" $kind:$name "*) echo "$kind:$name	1" ;; *) echo "$kind:$name	0" ;; esac
  done <"$NEEDLES"
  echo "seen	$seen"
  printf '%s\n' "$listing"
} >"$OUT"
"#;

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;

/// What the provider reads of the processes it sees: the entry and itself, no bubblewrap and no
/// launcher, and never the launcher's command line, the mount point on `fusermount3`'s, or the
/// launcher's environment, which the host finds there.
/// What the rest of the chain shows, from the host, is in `hostview`.
pub fn what_the_provider_reads_of_any_process() {
    let mut lab = Lab::new();
    let secret = nonce();
    let needles = [
        (
            "cmdline",
            "launcher",
            lab.settings_file.display().to_string(),
        ),
        ("cmdline", "mount-point", lab.mount().display().to_string()),
        ("environ", "launcher-env", secret.clone()),
    ];
    assert!(
        needles.iter().all(|(_, _, n)| !n.contains(['\n', '\t'])),
        "a needle is one line"
    );
    let file = lab.root.join("tmp/needles");
    let lines: String = needles
        .iter()
        .map(|(kind, name, needle)| format!("{kind}\t{name}\t{needle}\n"))
        .collect();
    fs::write(&file, lines).expect("the needles");
    lab.settings["read_only"]
        .as_array_mut()
        .expect("read_only")
        .push(serde_json::json!(lab.root.join("tmp")));

    let inside = lab.root.join("state/inside-report");
    let path = |p: &Path| p.to_str().expect("UTF-8").to_owned();
    let (needles_file, report) = (path(&file), path(&inside));
    let mut command = lab.launch(&["-c", SEEK, "provider", "all", &needles_file, &report, "-"]);
    command.env("LAB_LAUNCHER_SECRET", &secret);
    let out = finish(
        command.spawn().expect("the launcher"),
        Duration::from_secs(60),
    );
    assert!(out.status.success(), "{}", text(&out));
    let inside = fs::read_to_string(&inside).expect("the provider's report");

    let mut command = lab.launch(&["-c", WAIT]);
    command.env("LAB_LAUNCHER_SECRET", &secret);
    let mut child = command.spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let values: Vec<String> = needles.iter().map(|(_, _, n)| n.clone()).collect();
    let host = seen(&chain(child.id()), &values);
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);

    let verdict = |report: &str, name: &str| report.lines().any(|l| l == format!("{name}\t1"));
    println!("  what the provider sees:");
    for line in inside
        .lines()
        .filter(|l| l.starts_with("proc\t") || l.starts_with("seen\t"))
    {
        println!("    {line}");
    }
    let mut wrong = Vec::new();
    let shown: Vec<&str> = inside
        .lines()
        .filter_map(|l| l.strip_prefix("proc\t"))
        .filter_map(|l| l.split('\t').next())
        .collect();
    if !shown.contains(&"jail-entry")
        || shown
            .iter()
            .any(|n| *n == "bwrap" || *n == "foldbots-launch")
    {
        wrong.push(format!(
            "the provider sees {shown:?}, not the entry and itself alone"
        ));
    }
    for (at, (kind, name, _)) in needles.iter().enumerate() {
        let key = format!("{kind}:{name}");
        let c = host.iter().any(|s| match *kind {
            "cmdline" => s.cmdline[at],
            _ => s.environ.as_ref().is_some_and(|e| e[at]),
        });
        let j = verdict(&inside, &key);
        println!("  {key:<24} host {:<6} provider {}", word(c), word(j));
        if !c {
            wrong.push(format!("the host control did not find {key}"));
        }
        if j {
            wrong.push(format!("the provider found {key}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn word(found: bool) -> &'static str {
    if found { "found" } else { "not" }
}

/// What the provider holds open above 2, by kind. Inside it, paths show as the jail sees them.
const OWN_FDS: &str = r#"
PRIV=$1 CANARY=$2 OUT=$3
above=0 fuse=0 lock=0 private=0 canary=0
for f in /proc/self/fd/*; do
  n=${f##*/}
  [ "$n" -gt 2 ] || continue
  t=$(readlink "$f") || continue
  case "$t" in /proc/*) continue ;; esac
  above=$((above + 1))
  case "$t" in /dev/fuse) fuse=1 ;; esac
  case "$t" in "$PRIV/lock") lock=1 ;; esac
  case "$t" in "$PRIV"*) private=1 ;; esac
  case "$t" in *"$CANARY"*) canary=1 ;; esac
done
printf 'above\t%s\nfuse\t%s\nlock\t%s\nprivate\t%s\ncanary\t%s\n' "$above" "$fuse" "$lock" "$private" "$canary" >"$OUT"
# From here on this shell starts nothing, so whoever looks finds one process that stays.
: >"$P/.lab-up"; read -r _ || :
"#;

/// What a descriptor leads to, by kind. Memory files go by the name their maker gave them.
fn kind(lab: &Lab, canary: &Path, target: &Path) -> &'static str {
    let t = target.to_string_lossy();
    if target == canary {
        "canary"
    } else if target == Path::new("/dev/fuse") {
        "fuse"
    } else if target == lab.private.join("lock") {
        "lock"
    } else if target.starts_with(&lab.private) {
        "private"
    } else if target.starts_with(&lab.root) {
        "lab"
    } else if let Some(name) = t.strip_prefix("/memfd:") {
        match name.split(' ').next() {
            Some("foldbots-plan") => "plan",
            Some("foldbots-namespace-args") => "namespace-options",
            Some("foldbots-filter-args") => "filter-args",
            Some("jail-filter") => "jail-filter",
            Some("jail-args") => "jail-options",
            _ => "memfd",
        }
    } else if t.starts_with("pipe:") {
        "pipe"
    } else if t.starts_with("socket:") {
        "socket"
    } else if t.starts_with("anon_inode:") {
        "anon"
    } else if t == "/dev/null" {
        "null"
    } else {
        "other"
    }
}

/// Each process of the launcher's chain, from the host while the provider runs: its role, what
/// its standard input is, and the kinds of what it holds open above 2.
fn chain_fds(
    lab: &Lab,
    launcher: u32,
    canary: &Path,
) -> Vec<(Role, &'static str, Vec<&'static str>)> {
    let mut found = Vec::new();
    for process in chain(launcher) {
        let dir = PathBuf::from(format!("/proc/{}/fd", process.pid));
        let stdin = fs::read_link(dir.join("0")).map_or("unreadable", |t| kind(lab, canary, &t));
        let mut kinds = Vec::new();
        match fs::read_dir(&dir) {
            Err(_) => kinds.push("unreadable"),
            Ok(fds) => {
                for fd in fds.flatten() {
                    let n: u32 = fd
                        .file_name()
                        .to_str()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    if n <= 2 {
                        continue;
                    }
                    if let Ok(target) = fs::read_link(fd.path()) {
                        kinds.push(kind(lab, canary, &target));
                    }
                }
            }
        }
        kinds.sort_unstable();
        found.push((process.role, stdin, kinds));
    }
    found
}

/// Nothing the launcher holds or inherits reaches the provider, and bubblewrap gets nothing
/// above 2 but the jail's filter: a descriptor the launcher's own caller left open, the FUSE
/// device, the lock and the launcher's folder.
pub fn descriptors_stop_at_the_launcher() {
    let mut lab = Lab::new();
    let canary = lab.root.join("tmp/canary");
    fs::write(&canary, nonce()).expect("the canary");
    lab.settings["read_only"]
        .as_array_mut()
        .expect("read_only")
        .push(serde_json::json!(lab.root.join("tmp")));
    let report = lab.root.join("state/fds");
    let path = |p: &Path| p.to_str().expect("UTF-8").to_owned();
    let paths = [&lab.private, &canary, &report].map(|p| path(p));
    let mut command = lab.launch(&["-c", OWN_FDS, "provider", &paths[0], &paths[1], &paths[2]]);
    let open = fs::File::open(&canary).expect("the canary");
    rustix::io::fcntl_setfd(&open, rustix::io::FdFlags::empty()).expect("inheritable");
    let spawned = command.stdin(Stdio::piped()).spawn();
    drop(open);
    let mut child = spawned.expect("the launcher");
    let engine = child.stdin.take().expect("a pipe");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let chain = chain_fds(&lab, child.id(), &canary);
    drop(engine);
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
    let inside = fs::read_to_string(&report).expect("the provider's report");
    println!("  the chain, from the host (standard input, then what is open above 2):");
    for (role, stdin, kinds) in &chain {
        println!("    {:<14} {stdin:<10} {kinds:?}", format!("{role:?}"));
    }
    println!("  the provider: {}", inside.replace('\n', " "));
    let mut wrong = Vec::new();
    for line in inside.lines() {
        if !line.ends_with("\t0") {
            wrong.push(format!("the provider holds {line}"));
        }
    }
    assert_eq!(chain.first().map(|(r, _, _)| *r), Some(Role::Launcher));
    // The control: the launcher itself inherited the canary, so its absence below is the chain's
    // doing and not a canary that never got through.
    assert!(
        chain
            .first()
            .is_some_and(|(_, _, kinds)| kinds.contains(&"canary")),
        "control: the launcher does not hold the canary: {chain:?}"
    );
    let keeps =
        |(role, _, kinds): &&(Role, _, Vec<_>)| *role == Role::InnerHalf && kinds.contains(&"lock");
    let keepers = chain.iter().filter(keeps).count();
    assert_eq!(keepers, 1, "the inner half keeps it too");
    let providers = chain.iter().filter(|(role, ..)| *role == Role::Provider);
    assert_eq!(providers.count(), 1, "control: the provider was looked at");
    for (role, stdin, kinds) in &chain[1..] {
        let allowed: &[&str] = match role {
            Role::NamespaceBwrap => &["anon"],
            Role::JailBwrap => &["anon"],
            Role::InnerHalf => &["lock", "pipe", "socket", "plan"],
            Role::Filter => &["fuse", "lab", "private", "socket"],
            Role::FuseHelper => &["socket"],
            Role::Entry => &["unreadable"],
            Role::Provider => &[],
            Role::Launcher | Role::Unknown => {
                wrong.push(format!("a process of role {role:?} below the launcher"));
                &[]
            }
        };
        for kind in kinds {
            if !allowed.contains(kind) {
                wrong.push(format!("{role:?} holds {kind}"));
            }
        }
        if *role == Role::Filter && *stdin != "null" {
            wrong.push(format!(
                "the filter's standard input is {stdin}, not /dev/null"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The inner half started on the host, in the namespaces the plan names as the launcher's,
/// stops before it starts anything: `Plan::read` is all that stands between a plan on
/// descriptor 3 and the filter. The control names other namespaces, and the same inner half
/// starts the stand-in filter, which ends without a ready line. That one starts nothing either once
/// its launcher is gone and gives it no lock.
pub fn an_inner_half_in_the_launchers_namespaces_starts_nothing() {
    let lab = tempfile::tempdir().expect("a lab");
    let started = lab.path().join("started");
    let stand_in = lab.path().join("stand-in");
    fs::write(&stand_in, format!("#!/bin/sh\n: >>{}\n", started.display())).expect("the stand-in");
    fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).expect("its mode");
    let here = launch::inner::namespaces().expect("this process's namespaces");
    let run = |launcher_namespaces: Vec<String>, launcher_lives: bool| {
        let plan = launch::inner::Plan {
            mount: lab.path().join("mnt"),
            daemon: vec![stand_in.display().to_string()],
            path: "/usr/bin:/bin".into(),
            fusermount: "/usr/bin/fusermount3".into(),
            label: None,
            bwrap: stand_in.clone(),
            jail: Vec::new(),
            input: launch::inner::Input {
                args: vec!["--version".into()],
                own: launch::args::Own::default(),
                elsewhere: false,
                refused: lab.path().join("refused"),
            },
            launcher_namespaces,
        };
        let file = lab.path().join("plan");
        fs::write(&file, serde_json::to_vec(&plan).expect("JSON")).expect("the plan");
        // This test is its launcher.
        let (socket, inner) = std::os::unix::net::UnixStream::pair().expect("a socket");
        let mut command = Command::new(launcher());
        command
            .arg("inner")
            .env_clear()
            .current_dir(lab.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .fd_mappings(vec![
                FdMapping {
                    parent_fd: fs::File::open(&file).expect("the plan").into(),
                    child_fd: launch::handoff::PLAN_FD,
                },
                FdMapping {
                    parent_fd: inner.into(),
                    child_fd: launch::handoff::LAUNCHER_FD,
                },
            ])
            .expect("its descriptors");
        let lock = fs::File::create(lab.path().join("lock")).expect("a lock");
        // Open to the end, unless this launcher is gone.
        let socket = launcher_lives.then_some(socket);
        std::thread::scope(|scope| {
            let command = scope.spawn(move || {
                let child = command.spawn().expect("the inner half");
                // Its descriptors go with it, and so end when the inner half does.
                drop(command);
                finish(child, Duration::from_secs(60))
            });
            if let Some(socket) = &socket {
                launch::handoff::give_when_asked(socket, &lock).expect("the inner half's end");
            }
            command.join().expect("its thread")
        })
    };

    let elsewhere: Vec<String> = here.iter().map(|n| format!("{n}-elsewhere")).collect();
    let out = run(elsewhere.clone(), true);
    assert_eq!(out.status.code(), Some(125), "{}", text(&out));
    assert!(
        started.exists(),
        "control: the stand-in filter did not start"
    );
    fs::remove_file(&started).expect("reset");
    let out = run(elsewhere, false);
    assert_eq!(out.status.code(), Some(125), "{}", text(&out));
    assert!(!started.exists(), "it started the filter without the lock");

    for kind in 0..here.len() {
        let mut launcher: Vec<String> = here.iter().map(|n| format!("{n}-elsewhere")).collect();
        launcher[kind].clone_from(&here[kind]);
        let out = run(launcher, true);
        println!("  shared namespace {kind}: {}", out.status);
        assert_eq!(out.status.code(), Some(125), "{}", text(&out));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("bubblewrap did not make its own"),
            "{}",
            text(&out)
        );
        assert!(!started.exists(), "namespace {kind}: the filter started");
    }
}
