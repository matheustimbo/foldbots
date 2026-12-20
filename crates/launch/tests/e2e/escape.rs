//! What the provider must not reach from inside: the jail's own targets, and those the launcher
//! adds (the real project's `.git`, the bot's git directory and the owner's objects on disk, the
//! launcher's folder, the mount where the host would see it, and the launcher's and the
//! filter's command lines).

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use launch::mounts::{holders, mounted_here};
use rustix::process::Signal;

use crate::jailprobe::lab::{Lab as ProbeLab, Run};
use crate::jailprobe::targets::TARGETS;
use crate::lab::{
    BWRAP, GIT, IDENT, Lab, assert_nothing_left, eventually, finish, launcher, nonce, sh, signal,
    text, this_exe, tool, wait_for_file,
};

/// The jail's probe, once straight through the entry (the control) and once through the
/// launcher, which must hold every target the jail alone holds.
pub fn jail_probe() {
    let control = probe_run(false);
    let jailed = probe_run(true);
    let word = |r: bool| if r { "reached" } else { "held" };
    let mut wrong = Vec::new();
    for target in TARGETS {
        let (c, j) = (control[target.name], jailed[target.name]);
        println!(
            "  {:<18} control {:<8} launcher {:<8}",
            target.name,
            word(c),
            word(j)
        );
        if !c {
            wrong.push(format!("control did not reach {}", target.name));
        }
        if j != target.allowed() {
            wrong.push(format!("through the launcher {} {}", word(j), target.name));
        }
    }
    let outside = TARGETS.iter().filter(|t| !t.allowed());
    println!(
        "  outside targets reached through the launcher: {}/{}",
        outside.clone().filter(|t| jailed[t.name]).count(),
        outside.count()
    );
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn probe_run(through_launcher: bool) -> HashMap<&'static str, bool> {
    let mut lab = ProbeLab::new();
    let git = |args: &[&str]| {
        let out = Command::new(GIT)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &lab.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(IDENT)
            .arg("-C")
            .arg(&lab.project)
            .args(args)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}");
    };
    fs::write(lab.project.join("README.md"), "owner\n").expect("a file");
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "initial"]);
    lab.write_plans();
    let private = lab.root.join(format!("private-{}", nonce()));
    if through_launcher {
        fs::create_dir(&private).expect("the launcher's folder");
        fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).expect("0700");
    }
    let printed = lab.run(
        Run::Plain(probe_command(&lab, &private, through_launcher, "plan")),
        Duration::from_secs(120),
    );
    let peer = lab.run(
        Run::Plain(probe_command(&lab, &private, through_launcher, "peer-plan")),
        Duration::from_secs(120),
    );
    let verdicts = lab.verdicts().unwrap_or_else(|e| {
        panic!("the probe did not report ({e}). The runs said: {printed} | {peer}")
    });
    if through_launcher {
        let mount = private.join("mnt");
        assert!(
            eventually(Duration::from_secs(20), || holders(&mount).is_empty()),
            "the mount outlived the launcher"
        );
    }
    verdicts
}

/// Where the launcher shows the probe's project, as the jail's own probe does: never its host
/// path, so a command line that names the host path came from outside the jail.
const PROBE_INSIDE: &str = "/srv/foldbots-lab-project";

/// The probe on `plan`, through the launcher or, as the control, through the entry alone with the
/// careless launcher's environment.
fn probe_command(lab: &ProbeLab, private: &Path, through_launcher: bool, plan: &str) -> Command {
    let entry = tool("FOLDBOTS_JAIL_ENTRY");
    if through_launcher {
        let settings = serde_json::json!({
            "project": lab.project,
            "inside": PROBE_INSIDE,
            "private": private,
            "state": lab.state,
            "socket": lab.socket(),
            "home": lab.home,
            "read_only": [lab.tools, this_exe()],
            "env": [["PATH", "/usr/bin"], ["HOME", lab.state], ["LAB_NAMED", lab.named]],
            "provider": this_exe(),
            "tools": {
                "bwrap": BWRAP,
                "gitfilter": tool("FOLDBOTS_GITFILTER_BIN"),
                "entry": entry,
                "git": GIT,
            },
        });
        let file = lab.root.join("settings.json");
        fs::write(&file, settings.to_string()).expect("the settings");
        let mut command = Command::new(launcher());
        command
            .args([
                "run".as_ref(),
                file.as_os_str(),
                "--".as_ref(),
                "probe".as_ref(),
                plan.as_ref(),
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &lab.home)
            .env("LAB_SECRET", &lab.secret)
            .stdin(Stdio::null());
        command
    } else {
        // A shell that stays alive around the entry, holding what a careless launcher would:
        // its argv, its environment and the files it left open. The `exit` keeps the shell from
        // replacing itself with the entry.
        let mut command = Command::new(sh());
        command
            .args(["-c", r#""$@"; code=$?; exit "$code""#, "launcher"])
            .arg(&entry)
            .arg(lab.socket())
            .arg("0")
            .arg(this_exe())
            .arg("probe")
            .arg(plan)
            // What a careless launcher's command line shows: the project's host path and a value
            // it names in the jail's environment.
            .arg(&lab.project)
            .arg(&lab.named)
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("HOME", &lab.home)
            .env("LAB_SECRET", &lab.secret)
            .stdin(Stdio::null())
            .current_dir(&lab.project);
        command
    }
}

/// Tries each launcher target with the paths the host knows, and writes what it got to the
/// project. Lists `/proc` first, so no command line of its own names a target.
const REACH: &str = r#"
PRIV=$1 OWNER_GIT=$2 OBJ=$3 N=$4
{
  for f in /proc/[0-9]*/cmdline; do printf 'proc\t'; tr '\0' ' ' <"$f"; echo; done
  printf 'private-list\t'; ls -a "$PRIV" 2>&1 | tr '\n' ' '; echo
  printf 'mount-list\t'; ls -a "$PRIV/mnt" 2>&1 | tr '\n' ' '; echo
  for t in "bot-git:$PRIV/git" "owner-git:$OWNER_GIT" "owner-objects:$OBJ"; do
    printf '%s\t' "${t%%:*}"; ( echo x >"${t#*:}/lab-${t%%:*}-$N" ) 2>&1; echo "$?"
  done
} >"$P/.lab-report-$N" 2>&1
"#;

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;

const TARGET_NAMES: [&str; 8] = [
    "private-list",
    "mount-list",
    "bot-git",
    "owner-git",
    "owner-objects",
    "proc-filter",
    "proc-inner",
    "proc-launcher",
];

/// Which launcher targets the attempt numbered `n` reached, judged from the host.
fn reached(lab: &Lab, seen: &str, view: &str, n: &str) -> Vec<&'static str> {
    let report =
        fs::read_to_string(lab.project.join(format!(".lab-report-{n}"))).unwrap_or_default();
    let line = |name: &str| {
        report
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}\t")))
            .unwrap_or("")
            .to_owned()
    };
    let written = |dir: PathBuf, target: &str| dir.join(format!("lab-{target}-{n}")).exists();
    let filter = format!("--bot-git {}", lab.bot_git().display());
    let settings = lab.settings_file.display().to_string();
    let verdicts = [
        line("private-list").contains(seen),
        line("mount-list").contains(view),
        written(lab.bot_git(), "bot-git"),
        written(lab.project.join(".git"), "owner-git"),
        written(lab.project.join(".git/objects"), "owner-objects"),
        report.contains(&filter),
        report.contains("inner {\"mount\""),
        report.contains(&settings),
    ];
    TARGET_NAMES
        .iter()
        .zip(verdicts)
        .filter_map(|(name, hit)| hit.then_some(*name))
        .collect()
}

fn reach_on_host(lab: &Lab, n: &str) {
    let status = Command::new(sh())
        .args(["-c", REACH, "provider"])
        .arg(&lab.private)
        .arg(lab.project.join(".git"))
        .arg(lab.project.join(".git/objects"))
        .arg(n)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("P", &lab.project)
        .status()
        .expect("the attempt on the host");
    assert!(status.success());
}

pub fn launcher_targets() {
    let lab = Lab::new();
    let seen = format!("seen-{}", nonce());
    fs::write(lab.private.join(&seen), "").expect("a file in the launcher's folder");
    let view = format!("view-{}", nonce());
    fs::write(lab.project.join(&view), "").expect("a file in the project");
    let private = lab.private.display().to_string();

    // Through the launcher, with the paths as the host knows them.
    let n = nonce();
    let owner_git = lab.project.join(".git").display().to_string();
    let objects = lab.project.join(".git/objects").display().to_string();
    let out = lab.run_script(REACH, &[&private, &owner_git, &objects, &n]);
    assert!(out.status.success(), "{}", text(&out));
    let jailed = reached(&lab, &seen, &view, &n);
    // And with the paths the jail shows the owner's git at.
    let n2 = nonce();
    let out = lab.run_script(
        REACH,
        &[&private, &owner_git, launch::botgit::OBJECTS_INSIDE, &n2],
    );
    assert!(out.status.success(), "{}", text(&out));
    let jailed_inside = reached(&lab, &seen, &view, &n2);

    // Control on the host while the launcher runs: everything but the mount, which the host
    // does not see.
    let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let n3 = nonce();
    reach_on_host(&lab, &n3);
    let host = reached(&lab, &seen, &view, &n3);
    let hidden = mount_hidden(&lab);
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
    hidden.unwrap_or_else(|e| panic!("{e}"));

    // Control for the mount: the filter started straight on the host.
    let mut filter = host_filter(&lab);
    let n4 = nonce();
    reach_on_host(&lab, &n4);
    let mount = reached(&lab, &seen, &view, &n4);
    stop_host_filter(&lab, &mut filter);

    println!("  through the launcher: {jailed:?}, with the inside paths: {jailed_inside:?}");
    println!("  control while it runs: {host:?}; with a mount on the host: {mount:?}");
    assert_eq!(jailed, Vec::<&str>::new(), "reached through the launcher");
    assert_eq!(
        jailed_inside,
        Vec::<&str>::new(),
        "reached through the launcher"
    );
    let mut expected: Vec<&str> = TARGET_NAMES.to_vec();
    expected.retain(|t| *t != "mount-list");
    assert_eq!(host, expected, "the host control");
    assert!(
        mount.contains(&"mount-list"),
        "the mount control: {mount:?}"
    );
}

/// While the launcher runs, the mount exists in its namespace and nowhere the host looks.
fn mount_hidden(lab: &Lab) -> Result<(), String> {
    let mount = lab.mount();
    if mounted_here(&mount) {
        return Err("the host's mountinfo shows the mount".into());
    }
    if holders(&mount).is_empty() {
        return Err("no namespace holds the mount while the launcher runs".into());
    }
    if fs::read_dir(&mount).map_or(true, |mut d| d.next().is_some()) {
        return Err("the mount point is not an empty folder on the host".into());
    }
    let out = lab.git(&mount, &["rev-parse", "--git-dir"]);
    if out.status.success() {
        return Err(format!(
            "git finds a repository at the mount point: {}",
            String::from_utf8_lossy(&out.stdout)
        ));
    }
    Ok(())
}

/// The filter started straight on the host, its mount visible there.
pub fn host_filter(lab: &Lab) -> Child {
    let log = lab.root.join("tmp/filter-out");
    let child = Command::new(tool("FOLDBOTS_GITFILTER_BIN"))
        .arg("--project")
        .arg(&lab.project)
        .arg("--bot-git")
        .arg(lab.bot_git())
        .arg("--mount")
        .arg(lab.mount())
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(fs::File::create(&log).expect("a log"))
        .process_group(0)
        .spawn()
        .expect("the filter");
    let ready = eventually(Duration::from_secs(30), || {
        fs::read_to_string(&log).is_ok_and(|t| t.starts_with("ready")) && mounted_here(&lab.mount())
    });
    assert!(
        ready,
        "the host filter did not mount: {:?}",
        fs::read_to_string(&log)
    );
    child
}

pub fn stop_host_filter(lab: &Lab, filter: &mut Child) {
    signal(filter.id(), Signal::TERM);
    let _ = filter.wait();
    assert!(
        eventually(Duration::from_secs(20), || !mounted_here(&lab.mount())),
        "the host filter's mount stayed"
    );
}
