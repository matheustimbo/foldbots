//! Where a path leads, found the way the kernel finds it: one part at a time from `/`, each
//! symlink read and followed where it is met, so `..` leaves the folder a link led to and never
//! the link's own folder. Nothing is collapsed by name first.
//!
//! Every link met inside the project is named: the bot could point it elsewhere. A part that
//! does not exist ends the walk there, and that part is the end: the bot could make it a link,
//! so it is protected before it exists. Paths stay bytes here: a name that is not UTF-8 is
//! still named, and the caller decides what to do with it.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// The most links one walk follows, as Linux's `MAXSYMLINKS`.
const MAX_LINKS: usize = 40;

/// Where a walk ends, relative to the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Inside the project, outside its `.git`: this path, relative to the root.
    Inside(PathBuf),
    /// The project root itself.
    Root,
    /// Outside the project, in its `.git`, or past too many links.
    Outside,
}

#[derive(Debug)]
pub struct Walked {
    /// The links met inside the project, relative to the root, in the order met.
    pub links: Vec<PathBuf>,
    pub end: End,
    /// Where the walk ended, absolute, every link followed.
    pub resolved: PathBuf,
    /// Every path the walk looked at, in order: each folder it passed, each link it read.
    pub visited: Vec<PathBuf>,
}

/// Walks `path`, absolute, against the project at `root`, which must be canonical.
pub fn walk(root: &Path, path: &Path) -> Walked {
    let mut pending: VecDeque<OsString> = parts(path).collect();
    let mut at = PathBuf::from("/");
    let mut links = Vec::new();
    let mut followed = 0;
    let mut visited = Vec::new();
    while let Some(part) = pending.pop_front() {
        if part == ".." {
            at.pop();
            continue;
        }
        let next = at.join(&part);
        visited.push(next.clone());
        let Ok(meta) = std::fs::symlink_metadata(&next) else {
            return Walked {
                links,
                end: end(root, &next),
                resolved: next,
                visited,
            };
        };
        if !meta.file_type().is_symlink() {
            at = next;
            continue;
        }
        if let End::Inside(rel) = end(root, &next)
            && !links.contains(&rel)
        {
            links.push(rel);
        }
        followed += 1;
        let target = match std::fs::read_link(&next) {
            Ok(target) if followed <= MAX_LINKS => target,
            _ => {
                return Walked {
                    links,
                    end: End::Outside,
                    resolved: next,
                    visited,
                };
            }
        };
        if target.is_absolute() {
            at = PathBuf::from("/");
        }
        for part in parts(&target).collect::<Vec<_>>().into_iter().rev() {
            pending.push_front(part);
        }
    }
    Walked {
        links,
        end: end(root, &at),
        resolved: at,
        visited,
    }
}

/// A path's parts, with `/` and `.` dropped and `..` kept.
fn parts(path: &Path) -> impl Iterator<Item = OsString> + '_ {
    path.components().filter_map(|c| match c {
        Component::Normal(name) => Some(name.to_owned()),
        Component::ParentDir => Some("..".into()),
        _ => None,
    })
}

fn end(root: &Path, path: &Path) -> End {
    let Ok(rel) = path.strip_prefix(root) else {
        return End::Outside;
    };
    let first = rel.components().next();
    if first.is_none() {
        return End::Root;
    }
    if first.is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
        return End::Outside;
    }
    End::Inside(rel.to_path_buf())
}

#[cfg(test)]
mod tests;
