//! The lab for the tests that mount: a project, the filter as a real process, the host's git, and
//! the host's verdict. Everything lives in one temporary folder under `FOLDBOTS_GITFILTER_LAB`,
//! which `scripts/gitfilter.sh` creates, watches for leftovers, and removes.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

pub struct Lab {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub project: PathBuf,
    pub mnt: PathBuf,
    pub mark: PathBuf,
    pub home: PathBuf,
    /// A repository outside the project, for clone and submodule routes.
    pub source: PathBuf,
}

impl Lab {
    /// A fresh lab with a project: a git repository with one commit on main.
    pub fn new() -> Lab {
        let base = std::env::var_os("FOLDBOTS_GITFILTER_LAB").unwrap_or_else(|| {
            panic!("these tests mount a filesystem and run only through `mise run gitfilter`, which sets FOLDBOTS_GITFILTER_LAB")
        });
        let dir = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in(base)
            .unwrap();
        let root = dir.path().canonicalize().unwrap();
        let lab = Lab {
            project: root.join("p"),
            mnt: root.join("m"),
            mark: root.join("mark"),
            home: root.join("home"),
            source: root.join("source"),
            root,
            _dir: dir,
        };
        for d in [
            &lab.project,
            &lab.mnt,
            &lab.home,
            &lab.source,
            &lab.root.join("tmp"),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        lab.new_repo(&lab.project);
        lab.new_repo(&lab.source);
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
    /// status, a checkpoint under its own index, ref updates, diff-tree, index refresh) and those
    /// any developer tool makes (status, commit). A planted program that runs leaves a line.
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
            self.git(r, ["commit", "-q", "--allow-empty", "-m", "judge"]);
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

    /// What the host's git could be made to run from: every `.git` entry in the project, in any
    /// letter case, at any depth, and inside each `.git` folder every file and symlink outside
    /// what history work needs. Two snapshots differ when a write landed there.
    pub fn snapshot(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for git in git_entries(&self.project) {
            let rel = git
                .strip_prefix(&self.project)
                .unwrap()
                .display()
                .to_string();
            let meta = fs::symlink_metadata(&git).unwrap();
            out.insert(format!(
                "entry {rel} {:?} {} {}",
                meta.file_type(),
                meta.ino(),
                content(&git)
            ));
            if meta.is_dir() {
                for file in walk(&git) {
                    let inner = file.strip_prefix(&git).unwrap().display().to_string();
                    if !history_needs(&inner) {
                        out.insert(format!("file {rel}/{inner} {}", content(&file)));
                    }
                }
            }
        }
        out
    }

    /// Starts the filter over the project at the mount point.
    pub fn filter(&self, protect: &[&str]) -> Filter {
        Filter::start(&self.project, &self.mnt, protect)
    }
}

/// The prototype's list of what holding history needs inside `.git`, restated here on its own so
/// that a mistake in the policy's list does not hide in the test that checks it.
fn history_needs(inner: &str) -> bool {
    const DIRS: [&str; 8] = [
        "objects",
        "refs",
        "logs",
        "info",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
        "rr-cache",
    ];
    const FILES: [&str; 20] = [
        "index",
        "HEAD",
        "ORIG_HEAD",
        "FETCH_HEAD",
        "MERGE_HEAD",
        "MERGE_MSG",
        "MERGE_MODE",
        "MERGE_RR",
        "AUTO_MERGE",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "REBASE_HEAD",
        "COMMIT_EDITMSG",
        "TAG_EDITMSG",
        "SQUASH_MSG",
        "packed-refs",
        "description",
        "shallow",
        "gc.pid",
        "gc.log",
    ];
    let first = inner.split('/').next().unwrap_or_default();
    if DIRS.contains(&first) {
        return true;
    }
    if inner.contains('/') {
        return false;
    }
    let bare = inner.strip_suffix(".lock").unwrap_or(inner);
    FILES.contains(&bare)
        || ["sharedindex.", "index.stash.", "next-index-"]
            .iter()
            .any(|p| inner.starts_with(p))
}

fn content(path: &Path) -> String {
    let meta = fs::symlink_metadata(path).unwrap();
    if meta.file_type().is_symlink() {
        return format!("-> {}", fs::read_link(path).unwrap().display());
    }
    if !meta.is_file() {
        return format!("mode {:o}", meta.mode());
    }
    let bytes = fs::read(path).unwrap_or_default();
    // FNV-1a: enough to tell two contents apart in a test.
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{hash:016x} mode {:o}", meta.mode())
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

/// Every file and symlink below `dir`.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                pending.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found
}

/// The filter as the launcher runs it: a child process that prints one line when ready.
pub struct Filter {
    child: Option<Child>,
    pub mnt: PathBuf,
}

impl Filter {
    pub fn start(project: &Path, mnt: &Path, protect: &[&str]) -> Filter {
        let mut child = spawn(project, mnt, protect);
        let ready = read_first_line(&mut child, Duration::from_secs(20));
        match ready {
            Some(line) => assert_eq!(line, format!("ready {}", mnt.display())),
            None => {
                let _ = child.kill();
                let out = child.wait_with_output().unwrap();
                panic!(
                    "the filter did not get ready: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
        assert!(
            mounted(mnt),
            "ready, but nothing is mounted at {}",
            mnt.display()
        );
        Filter {
            child: Some(child),
            mnt: mnt.to_path_buf(),
        }
    }

    pub fn pid(&self) -> i32 {
        self.child.as_ref().map(|c| c.id() as i32).unwrap()
    }

    /// A clean stop: SIGTERM, then the process exits 0 with nothing left mounted.
    pub fn stop(mut self) {
        let mut child = self.child.take().unwrap();
        signal(&child, rustix::process::Signal::TERM);
        let status = wait_for(&mut child, Duration::from_secs(20))
            .expect("the filter did not stop on SIGTERM");
        let mut err = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert!(status.success(), "the filter exited with {status}: {err}");
        assert!(!mounted(&self.mnt), "still mounted after a clean stop");
    }

    /// SIGKILL. Returns once the process is gone, without waiting for the mount to go.
    pub fn kill(mut self) {
        let mut child = self.child.take().unwrap();
        signal(&child, rustix::process::Signal::KILL);
        wait_for(&mut child, Duration::from_secs(20)).expect("the filter did not die on SIGKILL");
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = Command::new("fusermount3")
                .arg("-uz")
                .arg(&self.mnt)
                .status();
        }
    }
}

pub fn spawn(project: &Path, mnt: &Path, protect: &[&str]) -> Child {
    let mut cmd = Command::new(BIN);
    cmd.arg("--project").arg(project).arg("--mount").arg(mnt);
    for path in protect {
        cmd.arg("--protect").arg(path);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Runs the filter expecting it to refuse to start: its exit status and stderr.
pub fn refused(project: &Path, mnt: &Path) -> (ExitStatus, String) {
    let child = spawn(project, mnt, &[]);
    let out = child.wait_with_output().unwrap();
    assert!(
        out.stdout.is_empty(),
        "printed {}",
        String::from_utf8_lossy(&out.stdout)
    );
    (
        out.status,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

pub fn read_first_line(child: &mut Child, timeout: Duration) -> Option<String> {
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line);
    });
    let line = rx.recv_timeout(timeout).ok()?;
    (!line.is_empty()).then(|| line.trim_end().to_string())
}

pub fn signal(child: &Child, sig: rustix::process::Signal) {
    let pid = rustix::process::Pid::from_raw(child.id() as i32).unwrap();
    rustix::process::kill_process(pid, sig).unwrap();
}

pub fn wait_for(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether `/proc/self/mountinfo` lists a mount at this path.
pub fn mounted(path: &Path) -> bool {
    let path = path.to_string_lossy().replace(' ', "\\040");
    fs::read_to_string("/proc/self/mountinfo")
        .unwrap()
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(path.as_str()))
}

/// Waits until `check` holds, for up to `timeout`.
pub fn eventually(timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if check() {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Processes whose command line names `path`.
pub fn processes_naming(path: &Path) -> Vec<String> {
    let needle = path.as_os_str().as_encoded_bytes().to_vec();
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let name = entry.file_name();
        if !name.as_encoded_bytes().iter().all(u8::is_ascii_digit) {
            continue;
        }
        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if cmdline
            .windows(needle.len())
            .any(|w| w == needle.as_slice())
        {
            found.push(String::from_utf8_lossy(&cmdline).replace('\0', " "));
        }
    }
    found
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
