//! The git the launcher runs on the host, before the bot starts: it reads the owner's repository
//! and runs none of the programs the owner's config names, and nothing of the launcher's caller
//! changes what it reads.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::time::Duration;

use crate::lab::{Lab, assert_nothing_left, finish, text};

/// A program that leaves a line in the lab's mark file each time it runs.
fn canary(lab: &Lab, name: &str) -> String {
    let path = lab.root.join(name);
    fs::write(
        &path,
        format!(
            "#!/bin/sh\nprintf '{name}\\t%s\\thost\\n' \"$0\" >>\"{}\"\n",
            lab.mark.display()
        ),
    )
    .expect("a canary");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("0755");
    path.display().to_string()
}

/// The owner's config names a file system monitor, a pager, an editor and a hooks folder. `run`
/// reads the owner's repository with git, and git reads the index there, which starts the
/// monitor: none of them runs. The control is the owner's own `git status`.
pub fn owner_programs_never_run() {
    let lab = Lab::new();
    let monitor = canary(&lab, "monitor");
    let pager = canary(&lab, "pager");
    let hooks = lab.root.join("owner-hooks");
    fs::create_dir(&hooks).expect("a hooks folder");
    for hook in [
        "post-index-change",
        "reference-transaction",
        "post-checkout",
    ] {
        fs::copy(&monitor, hooks.join(hook)).expect("a hook");
    }
    for (key, value) in [
        ("core.fsmonitor", monitor.as_str()),
        ("core.pager", pager.as_str()),
        ("core.editor", pager.as_str()),
        ("core.hooksPath", hooks.to_str().expect("UTF-8")),
    ] {
        lab.git_ok(&lab.project, &["config", key, value]);
    }
    let out = lab.run_script("exit 0", &[]);
    assert!(out.status.success(), "{}", text(&out));
    let fired = fs::read_to_string(&lab.mark).unwrap_or_default();
    println!("  fired by run: {}", fired.lines().count());
    assert!(
        fired.is_empty(),
        "the launcher ran the owner's programs: {fired}"
    );
    assert_nothing_left(&lab);

    lab.git(&lab.project, &["status", "--porcelain"]);
    assert!(
        fs::read_to_string(&lab.mark).is_ok_and(|m| m.contains("monitor")),
        "control: the owner's git status started no monitor"
    );
}

/// What the bot sees of the owner's repository: its branch and history.
const VIEW: &str = r#"
cd "$P" || exit 90
{ git branch --show-current; git log --format=%s; } >"$P/.lab-report" 2>&1
"#;

/// The launcher run to its end with the lab's environment and `extra` on top, and what the bot
/// saw of the owner's repository.
fn view(lab: &Lab, extra: &[(&str, &str)]) -> (Output, String) {
    let _ = fs::remove_file(lab.report());
    let child = lab
        .launch(&["-c", VIEW])
        .envs(extra.iter().copied())
        .spawn()
        .expect("start the launcher");
    let out = finish(child, Duration::from_secs(120));
    (out, lab.read_report())
}

/// Variables of the launcher's caller that would point git at other config, another repository
/// or more settings change nothing the launcher reads of the owner's repository: the bot sees
/// the same branch and history. The control is the same variables on the owner's own git, where
/// each one changes what it reads.
pub fn a_callers_git_variables_change_nothing() {
    let lab = Lab::new();
    fs::write(
        lab.home.join(".gitconfig"),
        "[maintenance]\n\tauto = false\n[alias]\n\tlint = !./scripts/lint.sh\n",
    )
    .expect("the owner's global config");
    let other = lab.root.join("tmp/other.git");
    lab.git_ok(
        &lab.root,
        &["init", "-q", "--bare", other.to_str().expect("UTF-8")],
    );
    let other = other.to_str().expect("UTF-8");
    let variables: &[&[(&str, &str)]] = &[
        &[("GIT_CONFIG_GLOBAL", "/dev/null")],
        &[
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "core.worktree"),
            ("GIT_CONFIG_VALUE_0", "/nonexistent"),
        ],
        &[("GIT_CONFIG_PARAMETERS", "'core.worktree'='/nonexistent'")],
        &[("GIT_DIR", other)],
        &[("HOME", "/nonexistent")],
    ];
    let (out, base) = view(&lab, &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(base, "main\ninitial\n", "the bot's view");
    for extra in variables {
        let (out, seen) = view(&lab, extra);
        assert!(out.status.success(), "{extra:?}: {}", text(&out));
        assert_eq!(seen, base, "{extra:?}");

        let mut control = Command::new(crate::lab::GIT);
        lab.host_env(&mut control, "/usr/bin:/bin");
        let listed = control
            .envs(extra.iter().copied())
            .arg("-C")
            .arg(&lab.project)
            .args(["config", "--list"])
            .output()
            .expect("the control");
        let owner = lab.git_ok(&lab.project, &["config", "--list"]);
        assert_ne!(
            String::from_utf8_lossy(&listed.stdout),
            owner,
            "control: {extra:?} changed nothing the owner's git reads"
        );
    }
    assert_nothing_left(&lab);
}

/// A `fusermount3` planted in the project, first in the launcher's caller's `PATH`, as a
/// reviewer did: the filter used to find it there and run it with `CAP_SYS_ADMIN` in the
/// launcher's namespace. The chain's search path is the settings', and the filter runs the one
/// the launcher named. The planted one calls the real one, so a start that ran it still mounts.
pub fn a_planted_mount_helper_never_runs() {
    let lab = Lab::new();
    let bin = lab.project.join("bin");
    fs::create_dir(&bin).expect("a folder in the project");
    let planted = bin.join("fusermount3");
    fs::write(
        &planted,
        format!(
            "#!/bin/sh\nprintf 'fusermount3\\t%s\\thost\\n' \"$*\" >>\"{}\"\nexec /usr/bin/fusermount3 \"$@\"\n",
            lab.mark.display()
        ),
    )
    .expect("a planted helper");
    fs::set_permissions(&planted, fs::Permissions::from_mode(0o755)).expect("0755");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    lab.write_settings();
    let mut command = lab.launch(&["-c", "exit 0"]);
    command.env("PATH", &path);
    let out = crate::lab::finish(
        command.spawn().expect("the launcher"),
        std::time::Duration::from_secs(120),
    );
    assert!(out.status.success(), "{}", text(&out));
    let fired = fs::read_to_string(&lab.mark).unwrap_or_default();
    assert!(fired.is_empty(), "the planted helper ran: {fired}");
    assert_nothing_left(&lab);

    let control = Command::new("/bin/sh")
        .args(["-c", "command -v fusermount3"])
        .env_clear()
        .env("PATH", &path)
        .output()
        .expect("the control");
    assert_eq!(
        String::from_utf8_lossy(&control.stdout).trim(),
        planted.display().to_string(),
        "control: that PATH finds the planted helper first"
    );
}
