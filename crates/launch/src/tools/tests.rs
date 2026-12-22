#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::lab::{MOUNT_HELPER, program, tools};
use super::{
    Tools, Writes, check_path, check_path_in, default_path, host_root, joined, root_shown_by,
    trusted, trusted_by,
};

fn mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn the_search_path_holds_system_folders_only() {
    check_path(&default_path()).expect("the default");
    assert_eq!(joined(&default_path()), "/usr/local/bin:/usr/bin:/bin");
    for bad in [
        &["bin"][..],
        &["/usr/bin", "."],
        &["/home/u/bin"],
        &["/usr/../home/u"],
        &["/usr/bin:/home/u"],
        &["/tmp/lab/bin"],
        &[],
    ] {
        let path: Vec<PathBuf> = bad.iter().map(PathBuf::from).collect();
        assert!(check_path(&path).is_err(), "{bad:?}");
    }
}

/// The lab's tools with `fusermount` as the mount helper.
fn helper(root: &Path, fusermount: Option<&Path>) -> Tools {
    Tools {
        fusermount: fusermount.map(Path::to_path_buf),
        ..tools(root)
    }
}

/// `fusermount3` comes from the settings or the search path, and only from below the system's
/// folders: one in a folder the caller's `PATH` or the project could name never runs. The one
/// found is handed on as it resolves. The host's own `fusermount3` is found by `mise run launch`.
#[test]
fn the_mount_helper_is_found_below_the_system_folders_only() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let system = Path::new(MOUNT_HELPER).canonicalize().unwrap();
    let leads = root.join("leads");
    std::fs::create_dir(&leads).unwrap();
    std::os::unix::fs::symlink(&system, leads.join("fusermount3")).unwrap();
    let empty = root.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let searched = helper(&root, None);
    let found = searched.fusermount(&[empty.clone(), leads]).unwrap();
    assert_eq!(
        found, system,
        "the first in the search path, as it resolves"
    );
    let named = helper(&root, Some(&system)).fusermount(&[]).unwrap();
    assert_eq!(named, system);
    let error = searched
        .fusermount(std::slice::from_ref(&empty))
        .unwrap_err();
    assert!(error.0.contains("no fusermount3"), "{error}");
    let planted = program(&root.join("bin"), "fusermount3");
    let error = helper(&root, Some(&planted)).fusermount(&[]).unwrap_err();
    assert!(error.0.contains("not below"), "{error}");
    let error = searched.fusermount(&[root.join("bin")]).unwrap_err();
    assert!(error.0.contains("not below"), "{error}");
}

/// The rules on where a tool lives, each with a control that passes: a folder of root's with the
/// sticky bit, such as the temporary folder this lab lives in, is no objection.
#[test]
fn a_tool_lives_apart_from_the_bot_and_out_of_other_users_reach() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    mode(&root, 0o700);
    let tool = program(&root.join("tools"), "filter");
    let project = root.join("project");
    std::fs::create_dir(&project).unwrap();
    trusted("filter", &tool, std::slice::from_ref(&project)).expect("the control");

    let link = root.join("tools/link");
    std::os::unix::fs::symlink(&tool, &link).unwrap();
    let error = trusted("filter", &link, &[]).unwrap_err();
    assert!(error.0.contains("named as it resolves"), "{error}");

    let inside = program(&project.join("bin"), "filter");
    let error = trusted("filter", &inside, std::slice::from_ref(&project)).unwrap_err();
    assert!(error.0.contains("in, below or above"), "{error}");

    mode(&tool, 0o775);
    let error = trusted("filter", &tool, &[]).unwrap_err();
    assert!(error.0.contains("others can write"), "{error}");
    mode(&tool, 0o755);
    mode(&root.join("tools"), 0o777);
    let error = trusted("filter", &tool, &[]).unwrap_err();
    assert!(error.0.contains("others can write"), "{error}");
    mode(&root.join("tools"), 0o700);

    let temporary = std::env::temp_dir().canonicalize().unwrap();
    assert!(
        root.starts_with(&temporary),
        "the lab lives in the temporary folder"
    );
    trusted("filter", &tool, &[]).expect("a sticky folder of root's above it");
}

#[test]
fn every_tool_is_checked_with_the_mount_helper() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let project = [root.join("project")];
    tools(&root)
        .check(&default_path(), &project, &writes(&root))
        .expect("the lab's tools");
    let mut planted = tools(&root);
    planted.git = program(&project[0], "git");
    let error = planted
        .check(&default_path(), &project, &writes(&root))
        .unwrap_err();
    assert!(error.0.contains("which the bot writes"), "{error}");
    let outside = program(&root.join("bin"), "fusermount3");
    let error = helper(&root, Some(&outside))
        .check(&default_path(), &project, &writes(&root))
        .unwrap_err();
    assert!(error.0.contains("not below"), "{error}");
}

/// A tool named by a folder is refused by name, before any other rule: a folder runs nothing,
/// and the one-name rule, which is for files, would let it through.
#[test]
fn a_tool_that_is_a_folder_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let project = [root.join("project")];
    let mut folder = tools(&root);
    folder.git = root.join("bin");
    std::fs::create_dir_all(&folder.git).unwrap();
    let error = folder
        .check(&default_path(), &project, &writes(&root))
        .unwrap_err();
    assert!(error.0.contains("is a folder, not a program"), "{error}");
}

/// A tool the launcher's user owns with a second name elsewhere can be changed through that
/// name, which may sit where the bot writes: refused. A tool of root's is not held to it.
#[test]
fn a_tool_of_this_user_with_another_name_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    mode(&root, 0o700);
    let tool = program(&root.join("tools"), "filter");
    trusted("filter", &tool, &[]).expect("the control, one name");
    std::fs::create_dir(root.join("project")).unwrap();
    std::fs::hard_link(&tool, root.join("project/filter")).unwrap();
    let error = trusted("filter", &tool, std::slice::from_ref(&root.join("project"))).unwrap_err();
    assert!(error.0.contains("another name"), "{error}");
    let shared = std::fs::read_dir("/usr/bin")
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            use std::os::unix::fs::MetadataExt;
            std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.uid() == 0 && m.nlink() > 1)
        })
        .expect("a file of root's with two names in /usr/bin, as the control");
    let shared = shared.canonicalize().unwrap();
    trusted("tool", &shared, &[]).expect("root's tool with two names");
}

/// A tool whose folder is, on disk, a folder of the project shown elsewhere by a bind mount is
/// refused, though its path is apart: the folders are compared from `mountinfo`.
#[test]
fn a_tool_bound_from_a_folder_the_bot_writes_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    mode(&root, 0o700);
    let tool = program(&root.join("tools"), "git");
    let project = root.join("project");
    std::fs::create_dir_all(project.join("sub")).unwrap();
    let info = |source: &Path| {
        format!(
            "1 0 0:99 / / rw - lab lab rw\n2 1 0:99 {} {} rw - lab lab rw\n",
            source.display(),
            root.join("tools").display()
        )
    };
    let places = std::slice::from_ref(&project);
    trusted_by(
        info(&root.join("elsewhere")).as_bytes(),
        0,
        "git",
        &tool,
        places,
    )
    .expect("the control, bound from elsewhere");
    let error = trusted_by(
        info(&project.join("sub")).as_bytes(),
        0,
        "git",
        &tool,
        places,
    )
    .unwrap_err();
    assert!(error.0.contains("on disk"), "{error}");
    let error = trusted_by(b"", 0, "git", &tool, places).unwrap_err();
    assert!(error.0.contains("no mount"), "{error}");
}

/// A folder of the search path that is, on disk, a folder of the project shown by a bind mount
/// is refused, though its path is a system folder.
#[test]
fn a_search_path_folder_bound_from_the_project_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let project = root.join("project");
    std::fs::create_dir_all(project.join("bin")).unwrap();
    let path = default_path();
    let folder = path[0].canonicalize().unwrap();
    let info = |source: &Path| {
        format!(
            "1 0 0:99 / / rw - lab lab rw\n2 1 0:99 {} {} rw - lab lab rw\n",
            source.display(),
            folder.display()
        )
    };
    let places = std::slice::from_ref(&project);
    let error = tools(&root)
        .check_by(
            info(&project.join("bin")).as_bytes(),
            &path,
            places,
            &writes(&project),
        )
        .unwrap_err();
    assert!(
        error.0.contains("the search path's folder") && error.0.contains("on disk"),
        "{error}"
    );
    tools(&root)
        .check_by(
            info(Path::new("/elsewhere")).as_bytes(),
            &path,
            places,
            &writes(&project),
        )
        .expect("the control, bound from elsewhere");
}

/// The mount helper named by the settings must be absolute: a relative one would resolve from
/// wherever the launcher was started.
#[test]
fn a_relative_mount_helper_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let error = helper(lab.path(), Some(Path::new("fusermount3")))
        .fusermount(&[])
        .unwrap_err();
    assert!(error.0.contains("absolute"), "{error}");
}

/// A search path's folder is tested as it resolves: a link below the system's folders that leads
/// out of them is refused, and so is one that leads, on disk, into a folder the bot writes.
#[test]
fn the_search_path_is_tested_as_it_resolves() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let system = root.join("sys");
    std::fs::create_dir_all(system.join("bin")).unwrap();
    std::fs::create_dir_all(root.join("home/bin")).unwrap();
    std::os::unix::fs::symlink(root.join("home/bin"), system.join("out")).unwrap();
    let systems = [system.as_path()];
    check_path_in(&[system.join("bin")], &systems).expect("the control");
    check_path_in(&[system.join("missing/bin")], &systems).expect("a folder not made yet");
    let error = check_path_in(&[system.join("out")], &systems).unwrap_err();
    assert!(error.0.contains("resolves to"), "{error}");
    let error = check_path_in(&[system.join("out/sub")], &systems).unwrap_err();
    assert!(error.0.contains("resolves to"), "{error}");
}

fn writes(root: &Path) -> Writes {
    Writes {
        places: vec![root.join("state"), root.join("private")],
        project: root.join("project"),
        own: root.join("private/mnt"),
    }
}

/// A mount at or below a place the bot writes, or below the project, is refused, but the
/// launcher's own mount point; so is a place or a tool's folder on an overlay or FUSE.
#[test]
fn a_mount_where_the_bot_writes_or_a_layered_folder_is_refused() {
    let root = Path::new("/lab");
    let bot = writes(root);
    let line = |point: &str, kind: &str| format!("9 1 0:9 / {point} rw - {kind} x rw\n");
    let base = line("/", "btrfs");
    let alone = |extra: &str, folders: &[&str]| {
        let info = format!("{base}{extra}");
        let folders: Vec<&Path> = folders.iter().map(Path::new).collect();
        bot.alone(info.as_bytes(), &folders)
    };
    alone("", &["/usr/bin"]).expect("nothing mounted there");
    alone(&line("/lab/private/mnt", "fuse.foldbots-gitfilter"), &[]).expect("the launcher's own");
    alone(&line("/lab/project", "btrfs"), &[]).expect("the project itself a mount");
    for (point, kind) in [
        ("/lab/state/sub", "btrfs"),
        ("/lab/state", "tmpfs"),
        ("/lab/private/git", "btrfs"),
        ("/lab/project/sub", "btrfs"),
    ] {
        let error = alone(&line(point, kind), &[]).unwrap_err();
        assert!(error.0.contains("at or below"), "{point}: {error}");
    }
    let error = alone(&line("/lab", "overlay"), &[]).unwrap_err();
    assert!(error.0.contains("overlay"), "{error}");
    let error = alone(&line("/opt/tools", "fuse.sshfs"), &["/opt/tools"]).unwrap_err();
    assert!(error.0.contains("fuse.sshfs"), "{error}");
}

/// A tool bound alone, one file from an overlay, sits on an overlay while its folder does not;
/// a project on an overlay is refused here, not by the filter later.
#[test]
fn a_layered_tool_file_or_project_is_refused() {
    let bot = writes(Path::new("/lab"));
    let line = |point: &str, kind: &str| format!("9 1 0:9 / {point} rw - {kind} x rw\n");
    let info = format!(
        "{}{}",
        line("/", "btrfs"),
        line("/opt/tools/git", "overlay")
    );
    let error = bot
        .alone(info.as_bytes(), &[Path::new("/opt/tools/git")])
        .unwrap_err();
    assert!(error.0.contains("/opt/tools/git"), "{error}");
    bot.alone(info.as_bytes(), &[Path::new("/opt/tools/other")])
        .expect("another tool there is not layered");
    let info = format!("{}{}", line("/", "btrfs"), line("/lab/project", "overlay"));
    let error = bot.alone(info.as_bytes(), &[]).unwrap_err();
    assert!(error.0.contains("/lab/project"), "{error}");
}

/// Root is the id a file of the host's root shows as here, never uid 0 by itself: where the
/// host's root shows as the overflow user, as under `unshare -r` (`round7/exp/sysctl-owner.out`),
/// a file of uid 0 here belongs to whoever namespace 0 maps to, another user.
#[test]
fn root_is_the_id_the_host_root_shows_as_never_0_by_itself() {
    let tool = Path::new("/usr/bin/git");
    trusted_by(b"", 0, "git", tool, &[]).expect("the control: root's tool where root shows as 0");
    let error = trusted_by(b"", 65534, "git", tool, &[]).unwrap_err();
    assert!(error.0.contains("belongs to another user"), "{error}");
}

/// On the host these tests run on, root is mapped and shows as 0.
#[test]
fn on_the_host_root_shows_as_0() {
    assert_eq!(host_root().unwrap(), 0);
}

/// The file that names root is read only from procfs: a file elsewhere, owned by this user, is
/// refused, whatever it holds.
#[test]
fn the_root_file_is_trusted_only_on_procfs() {
    let lab = tempfile::tempdir().unwrap();
    let fake = lab.path().join("overflowuid");
    std::fs::write(&fake, "65534\n").unwrap();
    let error = root_shown_by(&fake).unwrap_err();
    assert!(error.0.contains("not on procfs"), "{error}");
    assert_eq!(
        root_shown_by(Path::new("/proc/sys/kernel/overflowuid")).unwrap(),
        0,
        "the control"
    );
}
