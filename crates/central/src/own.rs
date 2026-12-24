//! The places of this service's own that no bot may have, as the node service is told them.
//!
//! **Where a path leads is not enough.** A bot can write in all of its folder. One whose folder holds a link
//! on the way to the store has it lead to a store it made, and the next start opens that one: who makes the
//! store chooses which devices are in. So the folder that holds each link is told too.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// The kernel's bound for one path.
const LINKS_MAX: usize = 40;

/// Where each of `named` leads, each folder that decides so, and `programs`, the folder of the program that
/// runs. `home` is the owner's, with no link in it.
///
/// Of the last two, one that is or holds the home is left out: no bot gets such a folder, and to forbid it
/// would forbid all of the home.
pub(crate) fn places(named: &[PathBuf], programs: &Path, home: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let mut around = vec![programs.to_owned()];
    for path in named {
        let (end, turns) = follow(path);
        all.push(end);
        around.extend(turns);
    }
    all.extend(around.into_iter().filter(|place| !home.starts_with(place)));
    all
}

/// Where `path` leads, and each folder on the way that the path leaves again, by a link in it or by a `..`
/// out of it. It is for a path that this service opened, so a name that cannot be read is no link.
fn follow(path: &Path) -> (PathBuf, Vec<PathBuf>) {
    let mut at = PathBuf::from("/");
    let mut turns = Vec::new();
    let mut links = 0;
    let mut ahead = names(path);
    while let Some(name) = ahead.pop() {
        if name == ".." {
            turns.push(at.clone());
            at.pop();
            continue;
        }
        let next = at.join(name);
        match std::fs::read_link(&next) {
            Ok(to) if links < LINKS_MAX => {
                links += 1;
                turns.push(at.clone());
                if to.is_absolute() {
                    at = PathBuf::from("/");
                }
                ahead.extend(names(&to));
            }
            _ => at = next,
        }
    }
    (at, turns)
}

/// The names in `path`, the last one first.
fn names(path: &Path) -> Vec<OsString> {
    let names = path.components().rev();
    let names = names.filter(|part| matches!(part, Component::Normal(_) | Component::ParentDir));
    names.map(|part| part.as_os_str().to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A home with some folders, and one beside it. Its path has no link in it.
    fn lab() -> (tempfile::TempDir, PathBuf) {
        let lab = tempfile::tempdir().expect("a folder");
        let root = lab.path().canonicalize().expect("a folder");
        for folder in ["home/one/in", "home/two", "home/three", "out/store"] {
            std::fs::create_dir_all(root.join(folder)).expect("a folder");
        }
        (lab, root)
    }

    fn told(root: &Path, named: &str, programs: &str) -> Vec<String> {
        let places = places(
            &[root.join(named)],
            &root.join(programs),
            &root.join("home"),
        );
        let short = |place: PathBuf| {
            let place = place.strip_prefix(root).expect("in the lab").to_str();
            place.expect("text").to_owned()
        };
        let mut told: Vec<_> = places.into_iter().map(short).collect();
        told.sort();
        told.dedup();
        told
    }

    #[test]
    fn a_path_with_no_link_is_told_alone_with_the_programs() {
        let (_lab, root) = lab();
        assert_eq!(
            told(&root, "out/store", "home/three"),
            ["home/three", "out/store"]
        );
    }

    #[test]
    fn the_folder_of_each_link_on_the_way_is_told_also_behind_another_link() {
        let (_lab, root) = lab();
        symlink("../../two/next", root.join("home/one/in/first")).expect("linked");
        symlink(root.join("out"), root.join("home/two/next")).expect("linked");
        assert_eq!(
            told(&root, "home/one/in/first/store", "out"),
            ["home/one", "home/one/in", "home/two", "out", "out/store"]
        );
    }

    /// The bot could put a link in the place of `in`.
    #[test]
    fn a_folder_that_the_path_goes_back_out_of_is_told() {
        let (_lab, root) = lab();
        assert_eq!(
            told(&root, "home/one/in/../../../out/store", "out"),
            ["home/one", "home/one/in", "out", "out/store"]
        );
    }

    /// Told, it would forbid every folder of the home.
    #[test]
    fn neither_the_home_nor_what_holds_it_is_told_for_a_link_or_a_program_in_it() {
        let (_lab, root) = lab();
        symlink(root.join("out"), root.join("home/fb")).expect("linked");
        assert_eq!(told(&root, "home/fb/store", "home"), ["out/store"]);
        assert_eq!(told(&root, "home/fb/store", ""), ["out/store"]);
    }
}
