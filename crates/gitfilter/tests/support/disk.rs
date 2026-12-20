//! What the lab reads from disk: trees, snapshots, and files it crafts.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The names in a folder.
pub fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// One line per path at and below `root`: its path relative to `root`, type, mode, size, and
/// content hash or symlink target.
pub fn tree(root: &Path) -> Vec<String> {
    let mut out = vec![format!(". {}", describe(root))];
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(root).unwrap().display().to_string();
            out.push(format!("{rel} {}", describe(&path)));
            if entry.file_type().unwrap().is_dir() {
                pending.push(path);
            }
        }
    }
    out.sort();
    out
}

pub fn describe(path: &Path) -> String {
    let meta = fs::symlink_metadata(path).unwrap();
    let kind = meta.file_type();
    let mode = meta.mode() & 0o7777;
    if kind.is_symlink() {
        return format!(
            "symlink {mode:o} -> {}",
            fs::read_link(path).unwrap().display()
        );
    }
    if kind.is_dir() {
        return format!("dir {mode:o}");
    }
    if !kind.is_file() {
        return format!("special {:o}", meta.mode());
    }
    // Unreadable files still count: their size and mode are recorded.
    let bytes = fs::read(path).unwrap_or_default();
    // FNV-1a: enough to tell two contents apart in a test.
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("file {mode:o} {} {hash:016x}", meta.len())
}

/// The project's folders up to `depth` below it, the root included, without entering an entry
/// named `.git` in any letter case.
pub fn folders(root: &Path, depth: usize) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    let mut pending = vec![(root.to_path_buf(), 0)];
    while let Some((dir, level)) = pending.pop() {
        if level == depth {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let is_git = entry
                .file_name()
                .as_encoded_bytes()
                .eq_ignore_ascii_case(b".git");
            if !is_git && entry.file_type().is_ok_and(|t| t.is_dir()) {
                found.push(entry.path());
                pending.push((entry.path(), level + 1));
            }
        }
    }
    found.sort();
    found
}

/// Every entry named `.git` in any letter case below `root`, without descending into one.
pub fn git_entries(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry
                .file_name()
                .as_encoded_bytes()
                .eq_ignore_ascii_case(b".git")
            {
                found.push(path);
            } else if entry.file_type().is_ok_and(|t| t.is_dir()) {
                pending.push(path);
            }
        }
    }
    found.sort();
    found
}

pub fn copy_tree(from: &Path, to: &Path) {
    let status = Command::new("cp")
        .arg("-R")
        .arg(from)
        .arg(to)
        .status()
        .unwrap();
    assert!(status.success());
}

/// A git index (version 2) that holds exactly these entries, whatever their names: what a bot
/// can write without git's own checks. Each entry is `(path, mode, object id in hex)`.
pub fn crafted_index(entries: &[(&str, u32, &str)], scratch: &Path) -> Vec<u8> {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut body = b"DIRC".to_vec();
    body.extend_from_slice(&2u32.to_be_bytes());
    body.extend_from_slice(&u32::try_from(sorted.len()).unwrap().to_be_bytes());
    for (name, mode, oid) in sorted {
        let start = body.len();
        for field in [0, 0, 0, 0, 0, 0, mode, 0, 0, 0] {
            body.extend_from_slice(&field.to_be_bytes());
        }
        body.extend((0..20).map(|i| u8::from_str_radix(&oid[2 * i..2 * i + 2], 16).unwrap()));
        body.extend_from_slice(&u16::try_from(name.len()).unwrap().to_be_bytes());
        body.extend_from_slice(name.as_bytes());
        let len = body.len() - start;
        body.extend(std::iter::repeat_n(0u8, 8 - len % 8));
    }
    // The trailing checksum is SHA-1 over the rest; `sha1sum` computes it.
    fs::write(scratch, &body).unwrap();
    let out = Command::new("sha1sum").arg(scratch).output().unwrap();
    let _ = fs::remove_file(scratch);
    let hex = String::from_utf8(out.stdout).unwrap();
    body.extend((0..20).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()));
    body
}

/// Sets a file's times to now, as `touch` does.
pub fn touch(path: &Path) {
    use rustix::fs::{AtFlags, CWD, Timespec, Timestamps, UTIME_NOW, utimensat};
    let now = Timespec {
        tv_sec: 0,
        tv_nsec: UTIME_NOW,
    };
    let _ = utimensat(
        CWD,
        path,
        &Timestamps {
            last_access: now,
            last_modification: now,
        },
        AtFlags::empty(),
    );
}

pub fn is_fifo(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_fifo())
}

/// Renames every entry named `HEAD` at or below `dir` to [`super::STORED_HEAD`]: the stored form
/// of the bot's git directory, which the launcher makes.
pub fn store_heads(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let mut path = entry.path();
        if entry.file_name() == "HEAD" {
            path = dir.join(super::STORED_HEAD);
            fs::rename(entry.path(), &path).unwrap();
        }
        if entry.file_type().unwrap().is_dir() {
            store_heads(&path);
        }
    }
}

/// Every entry named `HEAD` at or below `dir`, and every folder there git takes as its git
/// directory when it runs in it.
pub fn heads_and_repositories(dir: &Path, ceiling: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut heads, mut repos) = (Vec::new(), Vec::new());
    let mut pending = vec![dir.to_path_buf()];
    while let Some(at) = pending.pop() {
        let out = Command::new("git")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", ceiling)
            .env("GIT_CEILING_DIRECTORIES", ceiling)
            .arg("-C")
            .arg(&at)
            .args(["rev-parse", "--git-dir"])
            .output()
            .unwrap();
        if out.status.success() {
            repos.push(at.clone());
        }
        for entry in fs::read_dir(&at).unwrap().flatten() {
            if entry.file_name() == "HEAD" {
                heads.push(entry.path());
            }
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            }
        }
    }
    (heads, repos)
}
