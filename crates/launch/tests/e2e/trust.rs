//! The launcher's own tools where the bot could change them: one reached through a bind mount of
//! a project folder, one with a second name in the project, one whose folder is bound below the
//! bot's state, and one whose folder is the upper layer of an overlay over the state. Each run's
//! provider rewrites the bot's copy to leave a canary on the host, which the launcher would run
//! outside the jail as its git when it reads the owner's repository at the next start. Each is
//! refused before the provider starts; the controls run with the tool apart.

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
    in_namespace(lab, REWRITE, r#"mount --bind "$1" "$2""#, &[source, target])
}

/// Runs the launcher with `provider` after `setup` (`$1`, `$2`, `$3`: `paths`) as root of a user
/// and mount namespace of its own, then as this user again in a namespace inside it.
fn in_namespace(lab: &Lab, provider: &str, setup: &str, paths: &[&Path]) -> Output {
    let launcher = lab.launch(&["-c", provider]);
    let mut command = Command::new("/usr/bin/unshare");
    let three: Vec<&Path> = paths
        .iter()
        .copied()
        .chain(std::iter::repeat(Path::new("/nonexistent")))
        .take(3)
        .collect();
    command
        .args(["--user", "--map-root-user", "--mount", "/bin/sh", "-c"])
        .arg(format!(
            r#"{{ {setup}; }} || exit 90; u=$4 g=$5; shift 5
            exec /usr/bin/unshare --user --map-user="$u" --map-group="$g" -- "$@""#
        ))
        .arg("setup")
        .args(three)
        .arg(rustix::process::getuid().as_raw().to_string())
        .arg(rustix::process::getgid().as_raw().to_string())
        .arg(launcher.get_program())
        .args(launcher.get_args())
        .env_clear()
        .envs(launcher.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .current_dir(&lab.project)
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

/// The provider: rewrites the file `$TOOL` names under the bot's home, its state, in place.
const REWRITE_STATE: &str = r#"printf '#!/bin/sh\ntouch "%s"\nexec /usr/bin/git "$@"\n' "$CANARY" >"$HOME/$TOOL"; touch "$P/.lab-ran""#;

/// The settings' git folder bound below the bot's state, which the jail binds with what is
/// below it: refused. The control binds the same folder where the bot does not write.
pub fn a_tool_bound_below_the_state_is_refused() {
    let mut lab = Lab::new();
    let tool = git_tool(&lab.root.join("gittool"));
    fs::create_dir_all(lab.state.join("sub")).expect("a folder");
    let canary = prepared(&mut lab, &tool, "sub/git");
    let out = in_namespace(
        &lab,
        REWRITE_STATE,
        r#"mount --bind "$1" "$2""#,
        &[&lab.root.join("gittool"), &lab.state.join("sub")],
    );
    let refused = outcome(&lab, &out, "at or below", &canary);

    let mut control = Lab::new();
    let tool = git_tool(&control.root.join("gittool"));
    fs::create_dir_all(control.state.join("sub")).expect("a folder");
    fs::create_dir_all(control.root.join("tmp/elsewhere")).expect("a folder");
    let canary = prepared(&mut control, &tool, "sub/git");
    let out_control = in_namespace(
        &control,
        REWRITE_STATE,
        r#"mount --bind "$1" "$2""#,
        &[
            &control.root.join("gittool"),
            &control.root.join("tmp/elsewhere"),
        ],
    );
    let ran = outcome(&control, &out_control, "at or below", &canary);
    println!("  bound below the state: {refused:?}; control: {ran:?}");
    assert_eq!(refused, (Some(125), true, false, false), "{}", text(&out));
    assert_eq!(ran, (Some(0), false, true, false), "{}", text(&out_control));
}

/// The bot's state is an overlay whose upper layer is the settings' git folder: refused, as a
/// mount at the state. Then the other way round, with no mount where the bot writes: the git
/// folder is an overlay whose upper layer is the state, so what the bot writes there shows in
/// the git folder; refused, as a tool's folder on an overlay. The control mounts the same
/// overlay where the bot does not write.
pub fn a_tool_under_an_overlay_of_the_state_is_refused() {
    let overlay = r#"mkdir -p "$3/lower" "$3/work" && mount -t overlay overlay -o "lowerdir=$3/lower,upperdir=$1,workdir=$3/work" "$2""#;
    let mut lab = Lab::new();
    let tool = git_tool(&lab.root.join("gittool"));
    let canary = prepared(&mut lab, &tool, "git");
    let scratch = lab.root.join("tmp/ovl");
    let out = in_namespace(
        &lab,
        REWRITE_STATE,
        overlay,
        &[&lab.root.join("gittool"), &lab.state, &scratch],
    );
    open_up(&scratch);
    let refused = outcome(&lab, &out, "at or below", &canary);

    let mut lab = Lab::new();
    let tool = git_tool(&lab.root.join("gittool"));
    let canary = prepared(&mut lab, &tool, "git");
    let scratch = lab.root.join("tmp/ovl");
    let state_on_top = r#"mkdir -p "$3/lower" "$3/work" && cp -a "$2/." "$3/lower/" && mount -t overlay overlay -o "lowerdir=$3/lower,upperdir=$1,workdir=$3/work" "$2""#;
    let out_layer = in_namespace(
        &lab,
        REWRITE_STATE,
        state_on_top,
        &[&lab.state, &lab.root.join("gittool"), &scratch],
    );
    open_up(&scratch);
    let layered = outcome(&lab, &out_layer, "overlay filesystem", &canary);

    let mut control = Lab::new();
    let tool = git_tool(&control.root.join("gittool"));
    let canary = prepared(&mut control, &tool, "git");
    let upper = control.root.join("tmp/upper");
    let merged = control.root.join("tmp/merged");
    fs::create_dir_all(&upper).expect("a folder");
    fs::create_dir_all(&merged).expect("a folder");
    let scratch = control.root.join("tmp/ovl");
    let out_control = in_namespace(
        &control,
        REWRITE_STATE,
        overlay,
        &[&upper, &merged, &scratch],
    );
    open_up(&scratch);
    let ran = outcome(&control, &out_control, "at or below", &canary);
    println!(
        "  overlay over the state: {refused:?}; git folder over the state: {layered:?}; \
         control: {ran:?}"
    );
    assert_eq!(refused, (Some(125), true, false, false), "{}", text(&out));
    assert_eq!(
        layered,
        (Some(125), true, false, false),
        "{}",
        text(&out_layer)
    );
    assert_eq!(ran, (Some(0), false, true, false), "{}", text(&out_control));
}

/// Overlayfs leaves its work folder's `work` with no permission: open every folder below `dir`
/// so the lab can be removed.
fn open_up(dir: &Path) {
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            open_up(&entry.path());
        }
    }
}
