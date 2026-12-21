#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Entry, Protected, Why, find, inside, parse, paths, targets};
use crate::owner::tests::lab_git;

fn entry(origin: &str, key: &str, value: &str) -> Entry {
    Entry {
        origin: origin.into(),
        key: key.into(),
        value: Some(value.into()),
    }
}

#[test]
fn the_z_output_is_read_with_origins_keys_and_values() {
    let out = b"file:.git/config\0core.hookspath\n.husky/_\0file:/h/.gitconfig\0x.flag\0command line:\0a.b\nv w\0";
    let entries = parse(out).unwrap();
    assert_eq!(
        entries,
        [
            entry("file:.git/config", "core.hookspath", ".husky/_"),
            Entry {
                origin: "file:/h/.gitconfig".into(),
                key: "x.flag".into(),
                value: None
            },
            entry("command line:", "a.b", "v w"),
        ]
    );
    assert!(parse(b"file:x\0").is_err(), "an origin without a key");
    assert!(parse(b"file:x\0k\n\xff\0").is_err(), "not UTF-8");
}

#[test]
fn paths_resolve_against_the_work_tree_and_includes_against_their_file() {
    let project = Path::new("/w/p");
    let home = Path::new("/h");
    let at = |e: &Entry| targets(e, project, Some(home));
    let hooks = entry("file:.git/config", "core.hookspath", ".husky/_");
    assert_eq!(at(&hooks), [PathBuf::from("/w/p/.husky/_")]);
    let include = entry("file:.git/config", "include.path", "../.gitconfig");
    assert_eq!(at(&include), [PathBuf::from("/w/p/.git/../.gitconfig")]);
    let nested = entry("file:/w/p/conf/a", "includeif.onbranch:x.path", "b");
    assert_eq!(at(&nested), [PathBuf::from("/w/p/conf/b")]);
    let tilde = entry("file:/h/.gitconfig", "core.excludesfile", "~/.ignore");
    assert_eq!(at(&tilde), [PathBuf::from("/h/.ignore")]);
}

#[test]
fn commands_count_by_their_words_and_booleans_by_nothing() {
    let project = Path::new("/w/p");
    let at = |e: &Entry| targets(e, project, None);
    let alias = entry(
        "f",
        "alias.lint",
        "!./scripts/lint.sh --fix --config=tools/c.json",
    );
    assert_eq!(
        at(&alias),
        [
            PathBuf::from("/w/p/./scripts/lint.sh"),
            PathBuf::from("/w/p/tools/c.json")
        ]
    );
    assert!(
        at(&entry("f", "alias.st", "status")).is_empty(),
        "not a shell alias"
    );
    assert!(at(&entry("f", "core.fsmonitor", "true")).is_empty());
    assert_eq!(
        at(&entry("f", "core.fsmonitor", ".git-fsmonitor.sh")),
        Vec::<PathBuf>::new(),
        "a bare word names a file only when the file exists"
    );
    assert_eq!(
        at(&entry("f", "filter.x.clean", "sh ./c.sh %f")),
        [PathBuf::from("/w/p/./c.sh")]
    );
    assert!(at(&entry("f", "user.name", "./x/y")).is_empty());
}

#[test]
fn only_paths_in_the_project_and_outside_its_git_count() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let project = root.join("p");
    std::fs::create_dir_all(project.join("real")).unwrap();
    std::os::unix::fs::symlink(project.join("real"), project.join("link")).unwrap();
    std::os::unix::fs::symlink(&root, project.join("out")).unwrap();
    assert_eq!(inside(&project, &project.join("a/../b")), ["b"]);
    assert_eq!(
        inside(&project, &project.join("link/h")),
        ["link/h", "real/h"]
    );
    assert_eq!(inside(&project, &project.join("out/x")), ["out/x"]);
    assert!(inside(&project, &root.join("x")).is_empty());
    assert!(inside(&project, &project.join(".git/hooks")).is_empty());
    assert!(inside(&project, &project.join(".GIT/x")).is_empty());
    assert_eq!(inside(&project, &project.join(".")), [""]);
}

/// A real repository whose config names work-tree files in every way the launcher reads.
#[test]
fn the_owner_config_names_what_is_protected() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let (project, home) = (root.join("p"), root.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(project.join("conf")).unwrap();
    let git = lab_git(&home);
    let run = |args: &[&str]| {
        let status = Command::new("/usr/bin/git")
            .env_clear()
            .env("HOME", &home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .arg("-C")
            .arg(&project)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    run(&["init", "-q", "-b", "main"]);
    run(&["config", "core.hooksPath", ".husky/_"]);
    run(&["config", "include.path", "../.gitconfig.local"]);
    run(&["config", "includeIf.onbranch:never.path", "../conf/extra"]);
    std::fs::write(
        project.join("conf/extra"),
        "[filter \"x\"]\n\tclean = ./tools/clean %f\n",
    )
    .unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        format!(
            "[alias]\n\tlint = !./scripts/lint.sh\n\tlg = log --graph\n[core]\n\tfsmonitor = true\n\texcludesFile = {}/.ignore\n",
            project.display()
        ),
    )
    .unwrap();
    // An example engine's own settings file.
    let found = find(&git, &project, &["t3.json".into()]).unwrap();
    assert_eq!(
        paths(&found),
        [
            ".gitconfig.local",
            ".husky/_",
            ".ignore",
            "conf/extra",
            "scripts/lint.sh",
            "t3.json",
            "tools/clean"
        ]
    );
    let hooks: Vec<&Protected> = found.iter().filter(|p| p.path == ".husky/_").collect();
    assert!(
        matches!(&hooks[0].why, Why::Config { key, origin, .. } if key == "core.hookspath" && origin == "file:.git/config"),
        "{hooks:?}"
    );
    let json = serde_json::to_string(&found[0]).unwrap();
    assert!(json.contains("\"reason\":\"config\""), "{json}");
}

#[test]
fn a_config_that_names_the_project_folder_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let project = lab.path().canonicalize().unwrap();
    let status = Command::new("/usr/bin/git")
        .env_clear()
        .env("HOME", &project)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(&project)
        .args(["init", "-q"])
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::write(project.join(".git/config"), "[core]\n\thooksPath = .\n").unwrap();
    let git = lab_git(&project);
    let error = find(&git, &project, &[]).unwrap_err();
    assert!(
        error.0.contains("names the project folder itself"),
        "{error}"
    );
}

#[test]
fn an_engine_path_that_is_not_plain_is_refused() {
    let lab = tempfile::tempdir().unwrap();
    let git = lab_git(lab.path());
    for bad in ["/abs", "../up", "a//b"] {
        assert!(find(&git, lab.path(), &[bad.into()]).is_err(), "{bad}");
    }
}

/// A config file git cannot read stops the start. A global config that is not valid config
/// makes git exit 128 before it prints anything, which is not "no config": the project's own
/// `core.hooksPath` would go unread.
#[test]
fn a_config_git_cannot_read_stops_the_start() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().canonicalize().unwrap();
    let (project, home) = (root.join("p"), root.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    let status = Command::new("/usr/bin/git")
        .env_clear()
        .env("HOME", &home)
        .args(["init", "-q"])
        .arg(&project)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::write(home.join(".gitconfig"), "[core\n").unwrap();
    std::fs::write(
        project.join(".git/config"),
        "[core]\n\thooksPath = .husky\n",
    )
    .unwrap();
    let error = find(&lab_git(&home), &project, &[]).unwrap_err();
    assert!(error.0.contains("bad config line"), "{error}");
}
