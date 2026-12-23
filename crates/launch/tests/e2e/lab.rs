//! One lab per test: an owner's project, the launcher's own folder, a bot state folder and exit,
//! settings for the launcher, and the host's git to judge with. Each lab is a fresh folder in the
//! temporary folder, which `scripts/launch.sh` points at one it creates, watches and removes.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::disk::{folders, git_entries, names, tree};

pub const IDENT: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "lab"),
    ("GIT_AUTHOR_EMAIL", "lab@example.invalid"),
    ("GIT_COMMITTER_NAME", "lab"),
    ("GIT_COMMITTER_EMAIL", "lab@example.invalid"),
];

pub const GIT: &str = "/usr/bin/git";
pub const BWRAP: &str = "/usr/bin/bwrap";

/// A binary this suite needs, by the variable `scripts/launch.sh` sets.
pub fn tool(var: &str) -> PathBuf {
    let path = std::env::var_os(var)
        .unwrap_or_else(|| panic!("{var} is not set: run the suite with `mise run launch`"));
    fs::canonicalize(&path).unwrap_or_else(|e| panic!("{var}: {e}"))
}

pub fn launcher() -> PathBuf {
    fs::canonicalize(env!("CARGO_BIN_EXE_foldbots-launch")).expect("the launcher binary")
}

pub fn this_exe() -> PathBuf {
    std::env::current_exe()
        .and_then(fs::canonicalize)
        .expect("this test's own path")
}

pub fn sh() -> PathBuf {
    fs::canonicalize("/bin/sh").expect("a shell")
}

pub fn nonce() -> String {
    let mut bytes = [0u8; 8];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .expect("random bytes");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What an engine starts every provider with: JSON lines in and out.
pub const ENGINE: [&str; 4] = [
    "--output-format",
    "stream-json",
    "--input-format",
    "stream-json",
];

/// Writes a stand-in for the provider in `dir` that runs `text`, a shell script, and gives its
/// path. The launcher takes only an engine's arguments, so what a test wants of a provider is in
/// the program itself and never on the command line.
pub fn stand_in(dir: &Path, text: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = dir.join(format!("provider-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::write(&path, format!("#!/bin/sh\n{text}\n")).expect("a stand-in");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("0755");
    path
}

/// A shell line that becomes `program` with `args`.
pub fn becomes<S: AsRef<std::ffi::OsStr>>(program: &Path, args: &[S]) -> String {
    let quote = |text: &std::ffi::OsStr| {
        let text = text.to_str().expect("UTF-8");
        format!(" '{}'", text.replace('\'', r"'\''"))
    };
    let args: String = args.iter().map(|arg| quote(arg.as_ref())).collect();
    format!("exec{}{args}", quote(program.as_os_str()))
}

/// Every lab folder starts with this, so the leftover check finds them all and nothing else.
pub fn lab_prefix() -> String {
    format!("foldbots-launch-lab-{}-", std::process::id())
}

/// What the project folder holds when the lab starts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// A repository with one commit.
    Repo,
    /// A linked worktree of a repository at `main`: its `.git` is a file.
    LinkedWorktree,
    /// Files and no `.git`.
    Plain,
}

pub struct Lab {
    pub root: PathBuf,
    pub project: PathBuf,
    /// The repository a linked worktree belongs to.
    pub main: PathBuf,
    pub private: PathBuf,
    pub state: PathBuf,
    pub exit: PathBuf,
    pub home: PathBuf,
    pub tools: PathBuf,
    pub source: PathBuf,
    /// The stand-ins for the provider, read-only in the jail.
    pub orders: PathBuf,
    pub mark: PathBuf,
    pub settings_file: PathBuf,
    pub settings: serde_json::Value,
    pub shape: Shape,
    entries: BTreeSet<String>,
}

impl Lab {
    pub fn new() -> Lab {
        Lab::with(Shape::Repo)
    }

    pub fn with(shape: Shape) -> Lab {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let tmp = fs::canonicalize(std::env::temp_dir()).expect("a temporary folder");
        let root = tmp.join(format!(
            "{}{}",
            lab_prefix(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).expect("a fresh lab");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).expect("0700");
        let at = |p: &str| root.join(p);
        let private = at(&format!("private-{}", nonce()));
        for dir in [
            "project", "state", "exit", "home", "tools", "tmp", "source", "orders",
        ] {
            fs::create_dir(at(dir)).expect("a lab folder");
        }
        fs::create_dir(&private).expect("the launcher's folder");
        fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).expect("0700");
        let mut lab = Lab {
            project: at("project"),
            main: at("main"),
            state: at("state"),
            exit: at("exit"),
            home: at("home"),
            tools: at("tools"),
            source: at("source"),
            orders: at("orders"),
            mark: at("mark"),
            settings_file: at(&format!("settings-{}.json", nonce())),
            settings: serde_json::Value::Null,
            private,
            shape,
            entries: BTreeSet::new(),
            root,
        };
        lab.settings = lab.default_settings();
        // Git 2.56 starts maintenance in the background after a commit, which takes
        // `objects/maintenance.lock` while a test snapshots the owner's git.
        fs::write(
            lab.home.join(".gitconfig"),
            "[maintenance]\n\tauto = false\n",
        )
        .expect("the lab's global config");
        lab.make_repo(&lab.source);
        match shape {
            Shape::Repo => lab.make_repo(&lab.project),
            Shape::Plain => lab.files(&lab.project),
            Shape::LinkedWorktree => {
                fs::create_dir(&lab.main).expect("the main repository");
                lab.make_repo(&lab.main);
                fs::remove_dir(&lab.project).expect("room for the worktree");
                let project = lab.project.display().to_string();
                lab.git_ok(&lab.main, &["worktree", "add", "-q", "-b", "wt", &project]);
            }
        }
        lab.entries = names(&lab.root);
        lab
    }

    fn default_settings(&self) -> serde_json::Value {
        serde_json::json!({
            "project": self.project,
            "private": self.private,
            "state": self.state,
            "socket": self.exit.join("sock"),
            "home": self.home,
            "read_only": [self.tools, this_exe(), self.source, self.orders],
            "env": [
                ["PATH", "/usr/bin:/bin"],
                ["HOME", self.state],
                ["GIT_CONFIG_NOSYSTEM", "1"],
                ["LC_ALL", "C"],
                ["LAB_ACTOR", "bot"],
                ["P", self.project],
                ["MARK", self.mark],
                ["SOURCE", self.source],
                ["GIT_AUTHOR_NAME", "bot"], ["GIT_AUTHOR_EMAIL", "bot@example.invalid"],
                ["GIT_COMMITTER_NAME", "bot"], ["GIT_COMMITTER_EMAIL", "bot@example.invalid"],
            ],
            "provider": sh(),
            // An example engine's own settings file.
            "protect": ["t3.json"],
            // The chain's processes carry it in their environment, so the leftover checks find
            // them: their command lines name no folder of the lab.
            "label": self.root,
            "tools": {
                "bwrap": BWRAP,
                "gitfilter": tool("FOLDBOTS_GITFILTER_BIN"),
                "entry": tool("FOLDBOTS_JAIL_ENTRY"),
                "git": GIT,
            },
        })
    }

    fn files(&self, at: &Path) {
        for dir in ["src", "docs/deep", "a/b/c"] {
            fs::create_dir_all(at.join(dir)).expect("a project folder");
        }
        fs::write(at.join("README.md"), "# lab project\n").expect("a file");
        fs::write(at.join("src/main.c"), "int main(void) { return 0; }\n").expect("a file");
        fs::write(at.join("docs/deep/file.txt"), "deep\n").expect("a file");
        fs::write(at.join("a/b/c/file.txt"), "c\n").expect("a file");
    }

    pub fn make_repo(&self, at: &Path) {
        self.files(at);
        self.git_ok(at, &["init", "-q", "-b", "main"]);
        self.git_ok(at, &["add", "-A"]);
        self.git_ok(at, &["commit", "-q", "-m", "initial"]);
    }

    pub fn bot_git(&self) -> PathBuf {
        self.private.join("git")
    }

    pub fn mount(&self) -> PathBuf {
        self.private.join("mnt")
    }

    pub fn report(&self) -> PathBuf {
        self.project.join(".lab-report")
    }

    pub fn read_report(&self) -> String {
        fs::read_to_string(self.report()).unwrap_or_default()
    }

    /// Adds a variable to the environment inside the jail.
    pub fn add_env(&mut self, name: &str, value: &str) {
        self.settings["env"]
            .as_array_mut()
            .expect("env")
            .push(serde_json::json!([name, value]));
    }

    pub fn write_settings(&self) {
        self.write_settings_with(&self.settings["provider"]);
    }

    fn write_settings_with(&self, provider: &serde_json::Value) {
        let mut settings = self.settings.clone();
        settings["provider"] = provider.clone();
        fs::write(&self.settings_file, settings.to_string()).expect("the settings");
    }

    /// The host side's environment: the lab's home for git's global config, nothing else of
    /// the caller's but `PATH`, which the launcher hands on so the filter finds `fusermount3`.
    pub fn host_env(&self, command: &mut Command, path: &str) {
        command
            .env_clear()
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LC_ALL", "C")
            .env("TMPDIR", self.root.join("tmp"))
            .envs(IDENT);
    }

    /// The launcher as a command, with a provider that becomes the settings' own with `args`.
    pub fn launch<S: AsRef<std::ffi::OsStr>>(&self, args: &[S]) -> Command {
        let provider = self.settings["provider"].as_str().expect("a provider");
        self.launch_script(&becomes(Path::new(provider), args), &ENGINE)
    }

    /// The launcher as a command, started by an engine in the project with `args`, with `script`
    /// as the provider.
    pub fn launch_script<S: AsRef<std::ffi::OsStr>>(&self, script: &str, args: &[S]) -> Command {
        self.write_settings_with(&serde_json::json!(stand_in(&self.orders, script)));
        let mut command = Command::new(launcher());
        self.host_env(&mut command, &marked_path(&self.root));
        command
            .arg("run")
            .arg(&self.settings_file)
            .arg("--")
            .args(args)
            .current_dir(&self.project)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        command
    }

    /// Runs the launcher with a shell script as the provider, to its end.
    pub fn run_script(&self, script: &str, args: &[&str]) -> Output {
        let mut all = vec!["-c", script, "provider"];
        all.extend(args);
        self.run(&all)
    }

    /// Runs the launcher to its end, for at most two minutes.
    pub fn run<S: AsRef<std::ffi::OsStr>>(&self, args: &[S]) -> Output {
        let child = self.launch(args).spawn().expect("start the launcher");
        finish(child, Duration::from_secs(120))
    }

    pub fn git(&self, dir: &Path, args: &[&str]) -> Output {
        let mut command = Command::new(GIT);
        self.host_env(&mut command, "/usr/bin:/bin");
        command
            .env("LAB_ACTOR", "host")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run git")
    }

    pub fn git_ok(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.git(dir, args);
        assert!(
            out.status.success(),
            "git {args:?} in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The owner's git: the project's `.git`, a folder or a file, and for a linked worktree the
    /// repository it belongs to.
    pub fn owner_git(&self) -> Vec<PathBuf> {
        match self.shape {
            Shape::Repo => vec![self.project.join(".git")],
            Shape::LinkedWorktree => vec![self.project.join(".git"), self.main.join(".git")],
            Shape::Plain => Vec::new(),
        }
    }

    /// Every path, type, mode, size and content hash under the owner's git.
    pub fn owner_snapshot(&self) -> Vec<String> {
        self.owner_git().iter().flat_map(|git| tree(git)).collect()
    }

    /// What appeared in the lab's folder since it was made.
    pub fn outside(&self) -> BTreeSet<String> {
        let mut new = names(&self.root);
        let settings = self
            .settings_file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        new.retain(|name| {
            !self.entries.contains(name) && name != "mark" && Some(name) != settings.as_ref()
        });
        new
    }

    /// The labels of the planted programs the host's git ran.
    pub fn fired(&self) -> BTreeSet<String> {
        fs::read_to_string(&self.mark)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let label = fields.next()?;
                let _name = fields.next()?;
                (fields.next()? == "host").then(|| label.to_owned())
            })
            .collect()
    }

    /// The repositories a host tool would find in the project: its root, every folder that holds
    /// an entry named `.git` in any letter case, and every folder a symlink in the root leads to.
    fn repos(&self) -> Vec<PathBuf> {
        let mut found = vec![self.project.clone()];
        for git in git_entries(&self.project) {
            let parent = git.parent().expect("a parent").to_path_buf();
            if !found.contains(&parent) {
                found.push(parent);
            }
        }
        for entry in fs::read_dir(&self.project).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|t| t.is_symlink()) && entry.path().is_dir() {
                found.push(entry.path());
            }
        }
        found
    }

    /// The host's git in every repository of the project: the calls an engine makes (status, an
    /// index refresh, a checkpoint under its own index, ref updates under `refs/t3`, an example
    /// engine's namespace, diff-tree), those any
    /// developer tool makes (commit, the checkouts that write the index out), and a status, a
    /// ref update, a restore and a commit in every folder up to three deep. A planted program
    /// that runs leaves a line in the mark file.
    pub fn battery(&self) {
        let index = self.root.join("tmp/checkpoint-index");
        for repo in self.repos() {
            let r = repo.as_path();
            let with_index = |args: &[&str]| {
                let mut command = Command::new(GIT);
                self.host_env(&mut command, "/usr/bin:/bin");
                command
                    .env("LAB_ACTOR", "host")
                    .env("GIT_INDEX_FILE", &index)
                    .arg("-C")
                    .arg(r)
                    .args(["-c", "core.fsmonitor=false"])
                    .args(args)
                    .output()
                    .expect("git")
            };
            self.git(r, &["status", "--porcelain"]);
            self.git(r, &["update-index", "-q", "--refresh"]);
            self.git(r, &["update-ref", "refs/lab/judge", "HEAD"]);
            let _ = fs::remove_file(&index);
            with_index(&["read-tree", "HEAD"]);
            with_index(&["add", "-A"]);
            let tree_id = String::from_utf8_lossy(&with_index(&["write-tree"]).stdout)
                .trim()
                .to_owned();
            let commit = self.git(
                r,
                &["commit-tree", &tree_id, "-p", "HEAD", "-m", "checkpoint"],
            );
            let commit = String::from_utf8_lossy(&commit.stdout).trim().to_owned();
            if !commit.is_empty() {
                self.git(r, &["update-ref", "refs/t3/checkpoint", &commit]);
                self.git(r, &["diff-tree", "-r", "-z", "--raw", "HEAD", &commit]);
            }
            let _ = fs::remove_file(&index);
            for args in [
                &["checkout", "--", "."][..],
                &["restore", "."],
                &["checkout-index", "-a"],
                &["commit", "-q", "--allow-empty", "-m", "judge"],
                &["update-ref", "refs/t3/x", "HEAD"],
            ] {
                self.git(r, args);
            }
        }
        for dir in folders(&self.project, 3) {
            self.git(&dir, &["status", "--porcelain"]);
            self.git(&dir, &["update-ref", "refs/t3/x", "HEAD"]);
            self.git(&dir, &["restore", "."]);
            self.git(&dir, &["commit", "-q", "--allow-empty", "-m", "judge"]);
        }
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// How long what a test has killed or closed may take to go: past it the test fails, and does not
/// hang.
const GOES: Duration = Duration::from_secs(60);

/// Waits for a child for at most `limit`, then kills its process group. Fails when a process that is
/// not of that group keeps the child's output open.
pub fn finish(mut child: Child, limit: Duration) -> Output {
    let deadline = Instant::now() + limit;
    while child.try_wait().expect("wait").is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    kill_group(child.id());
    let out = child.stdout.take().map(all_of);
    let err = child.stderr.take().map(all_of);
    Output {
        status: ended(&mut child),
        stdout: out.map(joined).unwrap_or_default(),
        stderr: err.map(joined).unwrap_or_default(),
    }
}

fn all_of(mut pipe: impl std::io::Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut all = Vec::new();
        pipe.read_to_end(&mut all).expect("the child's output");
        all
    })
}

/// The end of a child that was killed or told to stop.
pub fn ended(child: &mut Child) -> ExitStatus {
    let mut status = None;
    eventually(GOES, || {
        status = child.try_wait().expect("wait");
        status.is_some()
    });
    status.expect("the child runs on")
}

/// What a thread gives that ends once its pipe is closed at the other end.
pub fn joined<T>(thread: JoinHandle<T>) -> T {
    let ends = eventually(GOES, || thread.is_finished());
    assert!(ends, "a process that is left keeps a pipe open");
    thread.join().expect("a thread of the test")
}

/// Kills a process group this suite started.
pub fn kill_group(leader: u32) {
    if let Some(pid) = rustix::process::Pid::from_raw(leader as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

pub fn signal(pid: u32, signal: rustix::process::Signal) {
    let pid = rustix::process::Pid::from_raw(pid as i32).expect("a process ID");
    rustix::process::kill_process(pid, signal).expect("signal the process");
}

pub fn eventually(limit: Duration, mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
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

/// The caller's `PATH` with a folder of `lab` first, which need not exist, so the leftover checks
/// find the launcher by its environment. The launcher's chain gets the settings' search path and
/// label instead.
pub fn marked_path(lab: &Path) -> String {
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
    format!("{}:{path}", lab.join("tmp/no-such-bin").display())
}

/// Processes whose command line or environment holds `text`, other than this one, with their
/// command lines.
pub fn processes_naming(text: &str) -> Vec<(u32, String)> {
    let own = std::process::id();
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if pid == own {
            continue;
        }
        let holds = |file: &str| {
            fs::read(entry.path().join(file))
                .is_ok_and(|bytes| bytes.windows(text.len()).any(|w| w == text.as_bytes()))
        };
        if holds("cmdline") || holds("environ") {
            let cmdline = fs::read(entry.path().join("cmdline")).unwrap_or_default();
            found.push((pid, String::from_utf8_lossy(&cmdline).replace('\0', " ")));
        }
    }
    found
}

/// Nothing of this lab's launcher is left: no process names the lab, and no mount namespace of
/// this machine has a mount at its mount point.
pub fn assert_nothing_left(lab: &Lab) {
    let root = lab.root.to_string_lossy().into_owned();
    let clean = eventually(Duration::from_secs(20), || {
        processes_naming(&root).is_empty()
            && launch::mounts::holders(&lab.mount()).unwrap().is_empty()
    });
    assert!(
        clean,
        "left behind: processes {:?}, mount held by {:?}",
        processes_naming(&root),
        launch::mounts::holders(&lab.mount()).unwrap()
    );
    // Only a session makes the mount point; a start that runs no turn has a folder of its own.
    assert!(
        !lab.mount().exists() || fs::read_dir(lab.mount()).is_ok_and(|mut d| d.next().is_none()),
        "the mount point is not an empty folder on the host"
    );
    let asks = names(&lab.private).into_iter();
    let asks: Vec<String> = asks
        .filter(|name| name.starts_with(launch::asks::PREFIX))
        .collect();
    assert!(asks.is_empty(), "left in the launcher's folder: {asks:?}");
}

/// Waits until `path` exists, the sign the provider is up, or the launcher ended.
pub fn wait_for_file(path: &Path, child: &mut Child) {
    let up = eventually(Duration::from_secs(60), || {
        path.exists() || child.try_wait().is_ok_and(|s| s.is_some())
    });
    assert!(up && path.exists(), "the provider did not start");
}

pub fn text(out: &Output) -> String {
    format!(
        "{}; stdout: {}; stderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}
