//! A process of a bot that crashes leaves its environment nowhere on the host. A crash handler that
//! is a program gets a crashed process whatever its core limit but 1, so every process the
//! launcher starts has that limit and none in the jail can change it. Where that is not enough, a
//! bot on the owner's login does not start.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use launch::refused::What;

use crate::input::{all_left, run};
use crate::lab::{
    ENGINE, Lab, assert_nothing_left, finish, marked_path, nonce, this_exe, wait_for_file,
};
use crate::login::Login;
use crate::procs::{ROLES, chain};

/// Whether the host's journal holds a crash of a program named `name`, which only this test ran.
/// `None` when this machine keeps none that can be asked. Nothing of a record is read but whether
/// it is there.
fn in_the_journal(name: &str) -> Option<bool> {
    let out = Command::new("/usr/bin/journalctl")
        .args(["-q", "--no-pager", "-o", "cat", "-n", "1"])
        .args(["--output-fields=COREDUMP_COMM"])
        .arg(format!("COREDUMP_COMM={name}"))
        .output()
        .ok()?;
    out.status.success().then_some(!out.stdout.is_empty())
}

/// The provider's own crash, that of a program it starts, and that of one that first sets its
/// limit to 0 on purpose, each a program whose name no other has and that holds the login's token.
/// The kernel says of each whether it handed it to the crash handler.
pub fn a_crash_leaves_the_token_nowhere() {
    let mut lab = Lab::new();
    let login = Login::in_lab(&mut lab);
    let name = format!("fbx{}", &nonce()[..12]);
    lab.add_env("CRASH", &format!("/tmp/{name}"));
    let script = r#"
cp /bin/sh "$CRASH"
{
  "$CRASH" -c 'test -n "$CLAUDE_CODE_OAUTH_TOKEN" && kill -SEGV $$'
  echo "child $?"
  "$CRASH" -c 'ulimit -c 0; kill -SEGV $$'
  echo "lowered $?"
} >"$P/.lab-report" 2>&1
exec "$CRASH" -c 'kill -SEGV $$'
"#;
    let out = run(lab.launch_script(script, &ENGINE), Vec::new());
    assert_eq!(out.status.code(), Some(139), "the provider crashed");
    let said = lab.read_report();
    assert!(!login.quoted_in(said.as_bytes()));
    for crashed in ["child 139", "lowered 139"] {
        assert!(said.lines().any(|line| line == crashed), "{said}");
    }
    assert!(!said.contains("core dumped"), "{said}");
    // The handler writes its record after the crashed process is gone.
    for _ in 0..15 {
        match in_the_journal(&name) {
            Some(false) => thread::sleep(Duration::from_millis(200)),
            Some(true) => panic!("the journal has the crash of {name}"),
            None => break,
        }
    }
    assert_nothing_left(&lab);
}

/// Without a login too: what else a bot's processes hold is as little the journal's business.
pub fn no_process_of_the_chain_can_leave_a_core() {
    let lab = Lab::new();
    fs::write(lab.project.join(".lab-hold"), "").expect("hold");
    let script = r#": >"$P/.lab-up"; while [ -e "$P/.lab-hold" ]; do sleep 0.1; done"#;
    let mut child = lab.launch_script(script, &ENGINE).spawn().expect("start");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let limits: Vec<_> = chain(child.id())
        .iter()
        .filter_map(|process| {
            let limits = fs::read_to_string(format!("/proc/{}/limits", process.pid)).ok()?;
            let core = limits
                .lines()
                .find(|l| l.starts_with("Max core file size"))?;
            let core: Vec<&str> = core.split_whitespace().skip(4).collect();
            Some((process.role, core.join(" ")))
        })
        .collect();
    fs::remove_file(lab.project.join(".lab-hold")).expect("go on");
    assert!(finish(child, Duration::from_secs(60)).status.success());
    for role in ROLES {
        assert!(limits.iter().any(|(of, _)| *of == role), "no {role:?}");
    }
    for (role, core) in limits {
        assert_eq!(core, "1 1 bytes", "{role:?}");
    }
    assert_nothing_left(&lab);
}

/// `command`, started by `wrapper`, which becomes it.
fn under(lab: &Lab, wrapper: &[&str], command: &Command) -> Command {
    let mut wrapped = Command::new(wrapper[0]);
    lab.host_env(&mut wrapped, &marked_path(&lab.root));
    wrapped
        .args(&wrapper[1..])
        .arg(command.get_program())
        .args(command.get_args())
        .current_dir(&lab.project)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    wrapped
}

const PATTERN: &str = "/proc/sys/kernel/core_pattern";
const HARD_0: [&str; 2] = ["/usr/bin/prlimit", "--core=0:0"];
const LIMIT: &str = r#"grep '^Max core' /proc/self/limits | tr -s ' ' >"$P/.lab-report""#;

/// The one session refused, by its reason, with no token of `login` in it.
fn refused(lab: &Lab, login: &Login, command: Command) -> String {
    let out = run(command, Vec::new());
    assert_eq!(out.status.code(), Some(125));
    assert!(!login.quoted_in(&out.stderr));
    assert!(!lab.project.join(".lab-report").exists(), "it started");
    let left = all_left(lab);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].0 == What::Session, "{left:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains(&left[0].1));
    left[0].1.clone()
}

/// A process whose hard limit is 0 cannot have a limit of 1 byte, the one a crash handler that is
/// a program heeds. A bot without the login runs as it did before there was one.
pub fn a_hard_core_limit_of_0_stops_only_the_login() {
    let lab = Lab::new();
    let out = run(
        under(&lab, &HARD_0, &lab.launch_script(LIMIT, &ENGINE)),
        Vec::new(),
    );
    assert!(out.status.success(), "{}", crate::lab::text(&out));
    assert_eq!(lab.read_report().trim(), "Max core file size 0 0 bytes");
    assert!(all_left(&lab).is_empty());

    let mut lab = Lab::new();
    let login = Login::in_lab(&mut lab);
    let command = under(&lab, &HARD_0, &lab.launch_script(LIMIT, &ENGINE));
    let words: &[&str] = match fs::read(PATTERN).expect("the pattern").first() {
        Some(b'|') => &["LimitCORE=", "/etc/security/limits.conf", "user@.service"],
        Some(b'@') => &["systemd-coredumpd.service"],
        _ => {
            assert!(run(command, Vec::new()).status.success(), "a plain file");
            return;
        }
    };
    let why = refused(&lab, &login, command);
    for word in words {
        assert!(why.contains(word), "{why}");
    }
}

/// What starts a program where `file` is the host's pattern.
fn over(file: &Path) -> Vec<&str> {
    let file = file.to_str().expect("UTF-8");
    vec![
        "/usr/bin/bwrap",
        "--dev-bind",
        "/",
        "/",
        "--ro-bind",
        file,
        PATTERN,
    ]
}

/// The host's pattern as the launcher reads it is another here, by a file bound over it.
pub fn a_crash_handler_no_limit_stops_keeps_the_login_out() {
    for (pattern, said) in [
        (
            "@@/run/systemd/coredumpd/kernel",
            "systemd-coredumpd.service",
        ),
        ("@/run/crashes", "systemd-coredumpd.service"),
        ("!a-form-of-a-later-kernel", "!a-form-of-a-later-kernel"),
    ] {
        let mut lab = Lab::new();
        let login = Login::in_lab(&mut lab);
        let file = lab.root.join("pattern");
        fs::write(&file, format!("{pattern}\n")).expect("a pattern");
        let command = under(&lab, &over(&file), &lab.launch_script(LIMIT, &ENGINE));
        let why = refused(&lab, &login, command);
        for word in [pattern, said, PATTERN] {
            assert!(why.contains(word), "{why}");
        }
    }
}

/// `check SETTINGS`: the launcher's checks, and nothing else of it.
pub fn check(settings: &Path) {
    let settings = launch::settings::Settings::load(settings).expect("the settings");
    let waiting = launch::owner::Waiting::default();
    if let Err(why) = launch::run::check(&settings, waiting.caller()) {
        print!("{why}");
    }
}

/// Each kind of pattern, with a hard limit that can be lowered to 1 byte and with one of 0, for a
/// bot on the login and for one that is not.
pub fn the_checks_refuse_only_the_login_where_a_crash_is_kept() {
    const LIMIT: &str = "LimitCORE=";
    const SOCKET: &str = "systemd-coredumpd.service";
    let plain = Lab::new();
    let mut lab = Lab::new();
    let login = Login::in_lab(&mut lab);
    let file = lab.root.join("pattern");
    for (pattern, lowered, stuck_at_0) in [
        ("|/usr/lib/systemd/systemd-coredump %P", "", LIMIT),
        ("@@/run/systemd/coredumpd/kernel", SOCKET, SOCKET),
        ("@/run/crashes", SOCKET, SOCKET),
        ("/var/crash/core.%e.%p", "", ""),
        ("core", "", ""),
        ("", "", ""),
    ] {
        fs::write(&file, format!("{pattern}\n")).expect("a pattern");
        // `0:` is a soft limit of 0 alone, the default of several distributions: the launcher can
        // still set 1.
        for (limit, expected) in [
            ("--core=1:1", lowered),
            ("--core=0:", lowered),
            ("--core=0:0", stuck_at_0),
        ] {
            for (lab, expected) in [(&lab, expected), (&plain, "")] {
                lab.write_settings();
                let mut command = Command::new(this_exe());
                command.arg("check").arg(&lab.settings_file);
                let mut wrapper = over(&file);
                wrapper.extend(["/usr/bin/prlimit", limit]);
                let out = run(under(lab, &wrapper, &command), Vec::new());
                let said = crate::lab::text(&out);
                assert!(out.status.success(), "{pattern:?} {limit}: {said}");
                assert!(!login.quoted_in(&out.stdout));
                assert_eq!(out.stdout.is_empty(), expected.is_empty(), "{said}");
                assert!(said.contains(expected), "{pattern:?} {limit}: {said}");
            }
        }
    }
}
