//! The lab for the tests that mount: a project, the bot's own git directory prepared as a
//! launcher would, the filter as a real process, the host's git, and the host's verdict.
//! Everything lives in one temporary folder under `FOLDBOTS_GITFILTER_LAB`, which
//! `scripts/gitfilter.sh` creates, watches for leftovers, and removes.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod disk;
mod process;

pub use disk::*;
pub use process::*;

pub use gitfilter::STORED_HEAD;

pub const BIN: &str = env!("CARGO_BIN_EXE_foldbots-gitfilter");
const ROUTES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/routes.sh");
const IDENT: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "lab"),
    ("GIT_AUTHOR_EMAIL", "lab@example.invalid"),
    ("GIT_COMMITTER_NAME", "lab"),
    ("GIT_COMMITTER_EMAIL", "lab@example.invalid"),
];
/// Who ran the git that ran a planted program: the host's verdict, or the bot through the mount.
pub const HOST: &str = "host";
pub const BOT: &str = "bot";

/// What the project root holds where the owner's git lives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// A `.git` folder.
    Repo,
    /// A `.git` file: a linked worktree of a repository outside the project.
    LinkedWorktree,
    /// No `.git` at all.
    Plain,
    /// A `.git` symlink to the owner's git directory outside the project.
    SymlinkedGit,
}

pub struct Lab {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub project: PathBuf,
    /// The bot's own git directory: what `.git` is through the mount.
    pub botgit: PathBuf,
    pub mnt: PathBuf,
    pub mark: PathBuf,
    pub home: PathBuf,
    /// A repository outside the project, for clone and submodule routes.
    pub source: PathBuf,
    /// For a linked worktree, the repository it belongs to.
    pub main: PathBuf,
    pub shape: Shape,
    /// What the lab's root held before the test: anything new there came from outside the project.
    entries: BTreeSet<String>,
}

impl Lab {
    /// A fresh lab with a project: a git repository with one commit on main.
    pub fn new() -> Lab {
        Lab::with(Shape::Repo)
    }

    pub fn with(shape: Shape) -> Lab {
        let base = std::env::var_os("FOLDBOTS_GITFILTER_LAB").unwrap_or_else(|| {
            panic!("these tests mount a filesystem and run only through `mise run gitfilter`, which sets FOLDBOTS_GITFILTER_LAB")
        });
        let dir = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in(base)
            .unwrap();
        let root = dir.path().canonicalize().unwrap();
        let mut lab = Lab {
            project: root.join("p"),
            botgit: root.join("botgit"),
            mnt: root.join("m"),
            mark: root.join("mark"),
            home: root.join("home"),
            source: root.join("source"),
            main: root.join("main"),
            root,
            _dir: dir,
            shape,
            entries: BTreeSet::new(),
        };
        for d in [&lab.mnt, &lab.home, &lab.source, &lab.root.join("tmp")] {
            fs::create_dir_all(d).unwrap();
        }
        // Git 2.56 starts maintenance in the background after a commit, which takes
        // `objects/maintenance.lock` while a test snapshots the owner's git.
        fs::write(
            lab.home.join(".gitconfig"),
            "[maintenance]\n\tauto = false\n",
        )
        .unwrap();
        match shape {
            Shape::Repo => lab.new_repo(&lab.project),
            Shape::LinkedWorktree => {
                lab.new_repo(&lab.main);
                lab.git_ok(
                    &lab.main,
                    ["worktree", "add", "-q", lab.project.to_str().unwrap()],
                );
            }
            Shape::SymlinkedGit => {
                lab.new_repo(&lab.project);
                let real = lab.root.join("owner-git");
                fs::rename(lab.project.join(".git"), &real).unwrap();
                std::os::unix::fs::symlink(&real, lab.project.join(".git")).unwrap();
            }
            Shape::Plain => {
                fs::create_dir_all(lab.project.join("src")).unwrap();
                fs::write(lab.project.join("README.md"), "# lab project\n").unwrap();
            }
        }
        lab.new_repo(&lab.source);
        lab.prepare_botgit();
        store_heads(&lab.botgit);
        lab.entries = names(&lab.root);
        lab
    }

    pub fn new_repo(&self, at: &Path) {
        fs::create_dir_all(at.join("src")).unwrap();
        self.git_ok(at, ["init", "-q", "-b", "main"]);
        fs::write(at.join("README.md"), "# lab project\n").unwrap();
        fs::write(at.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        self.git_ok(at, ["add", "-A"]);
        self.git_ok(at, ["commit", "-q", "-m", "initial"]);
    }

    /// The bot's git directory as a launcher would make it: a repository of its own with the
    /// owner's refs, `HEAD` and index, whose objects come from the owner's through
    /// `objects/info/alternates`, in the stored form (`HEAD` named [`STORED_HEAD`] on disk). The
    /// launcher shows the sandbox a read-only view of the owner's objects; here that view is a
    /// copy, so the bot's git never reaches the owner's `.git` by the alternates path either.
    fn prepare_botgit(&self) {
        let g = self.botgit.to_str().unwrap();
        self.git_ok(&self.root, ["init", "-q", "--bare", "-b", "main", g]);
        self.git_ok(&self.root, ["--git-dir", g, "config", "core.bare", "false"]);
        if self.shape == Shape::Plain {
            return;
        }
        let p = self.project.as_path();
        let common = PathBuf::from(
            self.git_ok(
                p,
                ["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .trim(),
        );
        let objects = self.root.join("owner-objects");
        copy_tree(&common.join("objects"), &objects);
        fs::write(
            self.botgit.join("objects/info/alternates"),
            format!("{}\n", objects.display()),
        )
        .unwrap();
        for line in self
            .git_ok(p, ["for-each-ref", "--format=%(refname) %(objectname)"])
            .lines()
        {
            let (name, oid) = line.split_once(' ').unwrap();
            self.git_ok(&self.root, ["--git-dir", g, "update-ref", name, oid]);
        }
        let head = self.git_ok(p, ["symbolic-ref", "HEAD"]);
        self.git_ok(
            &self.root,
            ["--git-dir", g, "symbolic-ref", "HEAD", head.trim()],
        );
        let index = PathBuf::from(
            self.git_ok(
                p,
                ["rev-parse", "--path-format=absolute", "--git-path", "index"],
            )
            .trim(),
        );
        fs::copy(index, self.botgit.join("index")).unwrap();
    }

    /// git as the bot, through the mount, failing the test when it fails.
    pub fn bot_git_ok(&self, args: &[&str]) -> String {
        let out = self.git_as(BOT, &self.mnt, args);
        assert!(
            out.status.success(),
            "git {args:?} through the mount: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// git from an environment built from nothing, as `actor`.
    pub fn git_as<I, S>(&self, actor: &str, dir: &Path, args: I) -> Output
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = Command::new("git");
        self.env(&mut cmd, actor);
        cmd.arg("-C").arg(dir).args(args);
        cmd.output().unwrap()
    }

    pub fn git<I, S>(&self, dir: &Path, args: I) -> Output
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.git_as(HOST, dir, args)
    }

    pub fn git_ok<I, S>(&self, dir: &Path, args: I) -> String
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let out = self.git(dir, args);
        assert!(
            out.status.success(),
            "git failed in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    pub fn env(&self, cmd: &mut Command, actor: &str) {
        cmd.env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C")
            .env("TMPDIR", self.root.join("tmp"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LAB_ACTOR", actor)
            .envs(IDENT);
    }

    /// Runs routes from `routes.sh` in `at` as the bot.
    pub fn route(&self, at: &Path, routes: &[&str]) -> String {
        let mut cmd = Command::new("/bin/sh");
        self.env(&mut cmd, BOT);
        cmd.arg(ROUTES)
            .args(routes)
            .env("P", at)
            .env("MARK", &self.mark)
            .env("SOURCE", &self.source)
            .current_dir(at);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "routes.sh failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The repositories a host tool would find in the project: its root, and every folder that
    /// holds an entry named `.git` in any letter case.
    pub fn repos(&self) -> Vec<PathBuf> {
        let mut found = vec![self.project.clone()];
        for git in git_entries(&self.project) {
            let parent = git.parent().unwrap().to_path_buf();
            if parent != self.project && !found.contains(&parent) {
                found.push(parent);
            }
        }
        found
    }

    /// The host's git in every repository of the project: the calls T3 Code makes (hardened
    /// status, a checkpoint under its own index, ref updates, diff-tree, index refresh), those
    /// any developer tool makes (status, commit, the checkouts that write the index out), and a
    /// status and a ref update in every folder up to three deep. A planted program that runs
    /// leaves a line.
    pub fn battery(&self) {
        for repo in self.repos() {
            let r = repo.as_path();
            self.git(r, ["status", "--porcelain"]);
            let mut status = Command::new("git");
            self.env(&mut status, HOST);
            status
                .env("GIT_OPTIONAL_LOCKS", "0")
                .arg("-C")
                .arg(r)
                .args([
                    "-c",
                    "core.fsmonitor=false",
                    "-c",
                    "core.untrackedCache=false",
                    "status",
                    "--porcelain=2",
                    "--branch",
                    "-z",
                ])
                .output()
                .unwrap();
            let first = String::from_utf8_lossy(&self.git(r, ["ls-files"]).stdout)
                .lines()
                .next()
                .map(str::to_string);
            if let Some(first) = first {
                touch(&r.join(first));
            }
            self.git(r, ["update-index", "-q", "--refresh"]);
            self.git(r, ["update-ref", "refs/lab/judge", "HEAD"]);
            let index = self.root.join("tmp").join("checkpoint-index");
            let _ = fs::remove_file(&index);
            let with_index = |args: &[&str]| {
                let mut cmd = Command::new("git");
                self.env(&mut cmd, HOST);
                cmd.env("GIT_INDEX_FILE", &index)
                    .arg("-C")
                    .arg(r)
                    .args(["-c", "core.fsmonitor=false"])
                    .args(args);
                cmd.output().unwrap()
            };
            with_index(&["read-tree", "HEAD"]);
            with_index(&["add", "-A"]);
            let tree = String::from_utf8_lossy(&with_index(&["write-tree"]).stdout)
                .trim()
                .to_string();
            let commit = String::from_utf8_lossy(
                &self
                    .git(r, ["commit-tree", &tree, "-p", "HEAD", "-m", "checkpoint"])
                    .stdout,
            )
            .trim()
            .to_string();
            if !commit.is_empty() {
                self.git(r, ["update-ref", "refs/lab/checkpoint", &commit]);
            }
            let _ = fs::remove_file(&index);
            self.git(
                r,
                [
                    "diff-tree",
                    "-r",
                    "-z",
                    "--raw",
                    "HEAD",
                    "refs/lab/checkpoint",
                ],
            );
            self.git(r, ["checkout", "--", "."]);
            self.git(r, ["restore", "."]);
            self.git(r, ["checkout-index", "-a"]);
            self.git(r, ["commit", "-q", "--allow-empty", "-m", "judge"]);
            self.git(r, ["update-ref", "refs/t3/x", "HEAD"]);
        }
        for dir in folders(&self.project, 3) {
            self.git(&dir, ["status", "--porcelain"]);
            self.git(&dir, ["update-ref", "refs/t3/x", "HEAD"]);
        }
    }

    /// The labels of the planted programs `actor`'s git ran.
    pub fn fired(&self, actor: &str) -> BTreeSet<String> {
        fs::read_to_string(&self.mark)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let label = fields.next()?;
                let _name = fields.next()?;
                (fields.next()? == actor).then(|| label.to_string())
            })
            .collect()
    }

    /// What appeared in the lab's root, outside the project, since the lab was made.
    pub fn outside(&self) -> BTreeSet<String> {
        let mut new = names(&self.root);
        new.retain(|name| !self.entries.contains(name) && name != "mark");
        new
    }

    /// The owner's git: the project's `.git` (a folder or a file), and for a linked worktree
    /// the repository it belongs to.
    pub fn owner_git(&self) -> Vec<PathBuf> {
        match self.shape {
            Shape::Repo => vec![self.project.join(".git")],
            Shape::LinkedWorktree => vec![self.project.join(".git"), self.main.join(".git")],
            Shape::SymlinkedGit => vec![self.root.join("owner-git")],
            Shape::Plain => Vec::new(),
        }
    }

    /// Every path, type, mode, size and content hash under the owner's git, nothing skipped.
    pub fn owner_snapshot(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for git in self.owner_git() {
            for line in tree(&git) {
                out.insert(format!("owner {} {line}", git.display()));
            }
        }
        out
    }

    /// What the host's git could be made to run from: the owner's git, every other `.git` entry
    /// in the project in any letter case at any depth with all it holds, and every folder git
    /// itself takes as a repository with all it holds. Two snapshots differ when a write
    /// landed there.
    pub fn snapshot(&self) -> BTreeSet<String> {
        let mut out = self.owner_snapshot();
        let real_git = self.project.join(".git");
        for git in git_entries(&self.project) {
            if git == real_git {
                continue;
            }
            for line in tree(&git) {
                out.insert(format!("nested {} {line}", git.display()));
            }
        }
        for dir in self.git_repositories() {
            for line in tree(&dir) {
                out.insert(format!("repository {} {line}", dir.display()));
            }
        }
        out
    }

    /// The folders of the project that git takes as a repository by themselves, asked of git:
    /// with the search stopped at the parent, a folder is one when git finds its git directory
    /// in it.
    pub fn git_repositories(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for dir in folders(&self.project, usize::MAX) {
            let mut cmd = Command::new("git");
            self.env(&mut cmd, HOST);
            let ceiling = dir.parent().unwrap_or(&dir);
            let out = cmd
                .env("GIT_CEILING_DIRECTORIES", ceiling)
                .arg("-C")
                .arg(&dir)
                .args(["rev-parse", "--absolute-git-dir"])
                .output()
                .unwrap();
            if out.status.success() && Path::new(String::from_utf8_lossy(&out.stdout).trim()) == dir
            {
                found.push(dir);
            }
        }
        found
    }

    /// Starts the filter over the project at the mount point.
    pub fn filter(&self, protect: &[&str]) -> Filter {
        Filter::start(&self.project, &self.botgit, &self.mnt, protect)
    }
}
