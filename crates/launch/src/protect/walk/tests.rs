#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::{End, Walked, walk};

struct Lab {
    _dir: tempfile::TempDir,
    root: PathBuf,
    outside: PathBuf,
}

/// A project with `a/b/f` and a folder outside it.
fn lab() -> Lab {
    let dir = tempfile::tempdir().expect("a folder");
    let base = dir.path().canonicalize().expect("canonical");
    let root = base.join("p");
    fs::create_dir_all(root.join("a/b")).expect("folders");
    fs::write(root.join("a/b/f"), "").expect("a file");
    let outside = base.join("elsewhere");
    fs::create_dir(&outside).expect("a folder");
    Lab {
        _dir: dir,
        root,
        outside,
    }
}

fn inside(path: &str) -> End {
    End::Inside(path.into())
}

fn links(walked: &Walked) -> Vec<&str> {
    walked
        .links
        .iter()
        .map(|l| l.to_str().expect("UTF-8"))
        .collect()
}

fn at(lab: &Lab, rel: &str) -> Walked {
    walk(&lab.root, &lab.root.join(rel))
}

#[test]
fn a_path_with_no_link_ends_where_it_is_written() {
    let lab = lab();
    let walked = at(&lab, "a/b/f");
    assert_eq!(links(&walked), Vec::<&str>::new());
    assert_eq!(walked.end, inside("a/b/f"));
    assert_eq!(at(&lab, "a/./b").end, inside("a/b"));
    assert_eq!(at(&lab, ".").end, End::Root);
    assert_eq!(at(&lab, "a/..").end, End::Root);
    assert_eq!(
        at(&lab, ".git/hooks").end,
        End::Outside,
        "the bot's git is not the filter's"
    );
}

#[test]
fn a_path_that_does_not_exist_ends_at_its_first_missing_part() {
    let lab = lab();
    assert_eq!(at(&lab, "a/new/x").end, inside("a/new"));
    assert_eq!(at(&lab, "new").end, inside("new"));
    assert_eq!(
        at(&lab, "new/../a/b/f").end,
        inside("new"),
        "a missing folder the bot could make a link stops the walk"
    );
}

#[test]
fn every_link_met_is_named_and_followed_part_by_part() {
    let lab = lab();
    symlink("a/b", lab.root.join("l")).expect("a link");
    symlink("l", lab.root.join("l2")).expect("a link");
    let walked = at(&lab, "l2/f");
    assert_eq!(links(&walked), ["l2", "l"]);
    assert_eq!(walked.end, inside("a/b/f"));
    let walked = at(&lab, "l/../f");
    assert_eq!(links(&walked), ["l"]);
    assert_eq!(
        walked.end,
        inside("a/f"),
        "`..` after a link leaves the link's target, not the link"
    );
    symlink(lab.root.join("a"), lab.root.join("abs")).expect("an absolute link");
    let walked = at(&lab, "abs/b");
    assert_eq!(links(&walked), ["abs"]);
    assert_eq!(walked.end, inside("a/b"));
}

#[test]
fn a_chain_that_leaves_the_project_ends_outside_and_names_its_links_inside() {
    let lab = lab();
    symlink(&lab.outside, lab.root.join("out")).expect("a link");
    symlink("out", lab.root.join("via")).expect("a link");
    let walked = at(&lab, "via/hook");
    assert_eq!(links(&walked), ["via", "out"]);
    assert_eq!(walked.end, End::Outside);
    symlink(lab.root.join("a"), lab.outside.join("back")).expect("a link outside");
    let walked = walk(&lab.root, &lab.outside.join("back/b"));
    assert_eq!(
        links(&walked),
        Vec::<&str>::new(),
        "a link outside is not the bot's"
    );
    assert_eq!(walked.end, inside("a/b"));
}

#[test]
fn the_project_named_through_a_link_is_the_project() {
    let lab = lab();
    let alias = lab.outside.join("alias");
    symlink(&lab.root, &alias).expect("a link to the project");
    let walked = walk(&lab.root, &alias.join("a/b/f"));
    assert_eq!(links(&walked), Vec::<&str>::new());
    assert_eq!(walked.end, inside("a/b/f"));
}

#[test]
fn a_loop_of_links_ends_outside_with_its_links_named() {
    let lab = lab();
    symlink("y", lab.root.join("x")).expect("a link");
    symlink("x", lab.root.join("y")).expect("a link");
    let walked = at(&lab, "x/f");
    assert_eq!(walked.end, End::Outside);
    assert_eq!(links(&walked)[..2], ["x", "y"]);
    let _ = Path::new("");
}
