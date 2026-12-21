//! The launcher's own tools where the bot could change them: one reached through a bind mount of
//! a project folder, and one with a second name in the project. Each run's provider rewrites the
//! project's copy to leave a canary on the host, which the launcher's git would run when it
//! reads the owner's config again after the run. Each is refused before the provider starts;
//! the controls run with the tool apart.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use crate::lab::{Lab, eventually, finish, processes_naming, text};

/// The provider: rewrites, in place, the project file `$TOOL` names, to leave `$CANARY`.
const REWRITE: &str = r#"printf '#!/bin/sh\ntouch "%s"\nexec /usr/bin/git "$@"\n' "$CANARY" >"$P/$TOOL"; touch "$P/.lab-ran""#;

/// A git that runs the system's, in a folder of its own closed to others.
fn git_tool(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).expect("a folder");
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).expect("0700");
    let tool = dir.join("git");
    fs::write(&tool, "#!/bin/sh\nexec /usr/bin/git \"$@\"\n").expect("the tool");
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).expect("0755");
    tool
}

fn prepared(lab: &mut Lab, tool: &Path, rel: &str) -> PathBuf {
    let canary = lab.root.join("canary");
    lab.settings["tools"]["git"] = serde_json::json!(tool);
    lab.add_env("CANARY", &canary.display().to_string());
    lab.add_env("TOOL", rel);
    canary
}

/// The launcher's status, whether it named `needle`, whether the provider ran, and whether the
/// canary ran.
fn outcome(
    lab: &Lab,
    out: &Output,
    needle: &str,
    canary: &Path,
) -> (Option<i32>, bool, bool, bool) {
    let ran = lab.project.join(".lab-ran");
    let result = (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).contains(needle),
        ran.exists(),
        canary.exists(),
    );
    let _ = fs::remove_file(ran);
    result
}

/// Runs the launcher with `source` bound at `target`, in a user and mount namespace of its own.
fn bound(lab: &Lab, source: &Path, target: &Path) -> Output {
    let launcher = lab.launch(&["-c", REWRITE]);
    let mut command = Command::new("/usr/bin/unshare");
    command
        .args(["--user", "--map-root-user", "--mount", "/bin/sh", "-c"])
        .arg(
            r#"mount --bind "$1" "$2" || exit 90; u=$3 g=$4; shift 4
            exec /usr/bin/unshare --user --map-user="$u" --map-group="$g" -- "$@""#,
        )
        .arg("bind")
        .arg(source)
        .arg(target)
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
    let root = lab.root.to_string_lossy().into_owned();
    assert!(
        eventually(Duration::from_secs(20), || processes_naming(&root)
            .is_empty()),
        "a process of the lab outlived the launcher"
    );
    out
}

/// The settings name a git whose folder is a bind mount of the project's `tools`: refused.
pub fn a_tool_bound_from_the_project_is_refused() {
    let mut lab = Lab::new();
    git_tool(&lab.project.join("tools"));
    let tool = git_tool(&lab.root.join("gittool"));
    let canary = prepared(&mut lab, &tool, "tools/git");
    let out = bound(&lab, &lab.project.join("tools"), &lab.root.join("gittool"));
    let refused = outcome(&lab, &out, "on disk", &canary);

    let mut control = Lab::new();
    git_tool(&control.project.join("tools"));
    let tool = git_tool(&control.root.join("gittool"));
    let elsewhere = control.root.join("tmp/elsewhere");
    git_tool(&elsewhere);
    let canary = prepared(&mut control, &tool, "tools/git");
    let out_control = bound(&control, &elsewhere, &control.root.join("gittool"));
    let ran = outcome(&control, &out_control, "on disk", &canary);
    println!("  bound from the project: {refused:?}; control: {ran:?}");
    assert_eq!(refused, (Some(125), true, false, false), "{}", text(&out));
    assert_eq!(ran, (Some(0), false, true, false), "{}", text(&out_control));
}

/// The settings name a git of this user with a second name in the project: refused.
pub fn a_tool_hard_linked_into_the_project_is_refused() {
    let mut lab = Lab::new();
    let tool = git_tool(&lab.root.join("gittool"));
    fs::hard_link(&tool, lab.project.join("git-tool")).expect("a second name");
    let canary = prepared(&mut lab, &tool, "git-tool");
    let out = lab.run(&["-c", REWRITE]);
    let refused = outcome(&lab, &out, "another name", &canary);

    let mut control = Lab::new();
    let tool = git_tool(&control.root.join("gittool"));
    fs::copy(&tool, control.project.join("git-tool")).expect("a copy, not a name");
    let canary = prepared(&mut control, &tool, "git-tool");
    let out_control = control.run(&["-c", REWRITE]);
    let ran = outcome(&control, &out_control, "another name", &canary);
    println!("  hard-linked: {refused:?}; control: {ran:?}");
    assert_eq!(refused, (Some(125), true, false, false), "{}", text(&out));
    assert_eq!(ran, (Some(0), false, true, false), "{}", text(&out_control));
}
