//! A lab in a fresh temporary folder: the owner's repository with a work tree, a remote, and the
//! bot's git directory in the stored form, its alternates naming a path that exists only inside
//! a jail. Every git here runs with a cleared environment; nothing outside the folder is read.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use broker::{BranchName, Charge, CommitId, Import, Imported, Publish, Published, RemoteName};
use gitferry::{Caller, Error, Limits, Settings, ferry};
use node::BotId;

/// How long, in seconds, a wrapped git or a remote's hook holds when nothing stops it. Far past
/// every deadline here, so a call that returns sooner stopped it.
pub const HOLD: u64 = 120;

/// How late a stop may be noticed, or a call return, on a loaded machine. Counted from the moment
/// the stop was due, so how long the lab took to get there is not in it.
pub const LATE: Duration = Duration::from_secs(10);

/// Makes `attempt` with more and more time until it reaches the step under test. An import's checks
/// and a push run many gits before it, and how long those take is the machine's business: an
/// attempt whose deadline came before the step shows nothing about it, and returns `None`. Only
/// that may: once the step is reached, what the call does is judged.
pub fn once_reached<T>(attempt: impl Fn(Duration) -> Option<T>) -> T {
    (1..=6)
        .find_map(|doubled| attempt(Duration::from_secs(1 << doubled)))
        .expect("no attempt reached the step under test")
}

mod hostile;
pub mod wired;

/// The name `HEAD` has on disk in the bot's git directory, at every depth (`gitfilter`'s
/// `STORED_HEAD`, not depended on here).
pub const STORED_HEAD: &str = ".foldbots-HEAD";
/// The path the bot's `alternates` names: the owner's objects as the jail shows them.
pub const JAIL_OBJECTS: &str = "/foldbots/owner-objects";

pub struct Lab {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub owner: PathBuf,
    pub owner_git: PathBuf,
    pub bot: PathBuf,
    pub remote: PathBuf,
    pub canary: PathBuf,
    pub work: PathBuf,
    /// The git the lab runs for itself.
    pub git: PathBuf,
    /// The git the tool runs: [`Lab::git`] unless a test wraps it.
    pub tool_git: PathBuf,
    pub limits: Limits,
    /// The bytes the lab's imports charged, as the owner's store received them.
    pub charged: Arc<AtomicU64>,
}

/// The git the lab and the tool run: the one `FOLDBOTS_GITFERRY_GIT` names by absolute path, else
/// the system's. Running the suite against several builds of git is how the oldest one the tool
/// takes was measured. Where `FOLDBOTS_GITFERRY_GIT_VERSION` is set, as CI sets it for each git it
/// builds, the named git must be there and say that version: the suite never falls back to the
/// system's.
pub fn which_git() -> PathBuf {
    static CHECKED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    CHECKED.get_or_init(find_git).clone()
}

fn find_git() -> PathBuf {
    let version = std::env::var("FOLDBOTS_GITFERRY_GIT_VERSION").ok();
    if let Some(named) = std::env::var_os("FOLDBOTS_GITFERRY_GIT") {
        let git = PathBuf::from(named);
        assert!(
            git.is_absolute() && git.is_file(),
            "FOLDBOTS_GITFERRY_GIT must name a git program by absolute path, not {git:?}"
        );
        if let Some(version) = version {
            let said = Command::new(&git)
                .arg("version")
                .env_clear()
                .output()
                .expect("git version");
            assert_eq!(
                String::from_utf8_lossy(&said.stdout).trim(),
                format!("git version {version}"),
                "FOLDBOTS_GITFERRY_GIT_VERSION names the git this suite must run"
            );
        }
        return git;
    }
    assert!(
        version.is_none(),
        "FOLDBOTS_GITFERRY_GIT_VERSION is set and FOLDBOTS_GITFERRY_GIT is not: name the git built \
         for that version, the suite does not fall back to the system's"
    );
    for dir in ["/usr/bin", "/usr/local/bin", "/bin"] {
        let git = Path::new(dir).join("git");
        if git.is_file() {
            return git;
        }
    }
    panic!(
        "no git in /usr/bin, /usr/local/bin or /bin: install git, or name one in FOLDBOTS_GITFERRY_GIT"
    );
}

impl Lab {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical");
        for name in ["home", "work", "bin"] {
            std::fs::create_dir(root.join(name)).expect("mkdir");
        }
        let lab = Self {
            owner: root.join("owner"),
            owner_git: root.join("owner/.git"),
            bot: root.join("bot.git"),
            remote: root.join("remote.git"),
            canary: root.join("CANARY"),
            work: root.join("work"),
            git: which_git(),
            tool_git: which_git(),
            limits: Limits {
                import_time: Duration::from_secs(60),
                push_time: Duration::from_secs(30),
                ..Limits::DEFAULT
            },
            charged: Arc::default(),
            root,
            _dir: dir,
        };
        let version = lab.run(&lab.root, &["version"], None);
        let said = String::from_utf8_lossy(&version.stdout).into_owned();
        let (major, minor) = gitferry::ferry::OLDEST_GIT;
        let mut parts = said.trim_start_matches("git version ").split('.');
        let found: Option<(u32, u32)> = parts
            .next()
            .and_then(|a| a.parse().ok())
            .zip(parts.next().and_then(|b| b.parse().ok()));
        assert!(
            found.is_some_and(|v| v >= (major, minor)),
            "this suite needs git {major}.{minor} or newer, as the tool does; found {said:?}"
        );
        lab.run(&lab.root, &["init", "-q", "-b", "main", "owner"], None);
        std::fs::create_dir_all(lab.owner.join(".husky")).expect("mkdir");
        std::fs::write(lab.owner.join("README"), "owner\n").expect("write");
        std::fs::write(lab.owner.join(".husky/pre-commit"), "npm test\n").expect("write");
        lab.owner_git(&["add", "-A"]);
        lab.owner_git(&["commit", "-q", "-m", "base"]);
        lab.run(
            &lab.root,
            &["init", "-q", "--bare", "-b", "main", "remote.git"],
            None,
        );
        lab.owner_git(&[
            "remote",
            "add",
            "origin",
            lab.remote.to_str().expect("utf-8"),
        ]);
        lab.owner_git(&["push", "-q", "origin", "main"]);
        // The bot's git directory: its own refs, the owner's main as its start, alternates to
        // the jail's path of the owner's objects.
        lab.run(
            &lab.root,
            &["init", "-q", "--bare", "-b", "main", "bot.git"],
            None,
        );
        let main = lab.owner_git(&["rev-parse", "main"]);
        std::fs::write(lab.bot.join("refs/heads/main"), format!("{main}\n")).expect("ref");
        std::fs::write(
            lab.bot.join("objects/info/alternates"),
            format!("{JAIL_OBJECTS}\n"),
        )
        .expect("alternates");
        lab.store();
        lab
    }

    pub fn settings(&self) -> Settings {
        Settings {
            git: self.tool_git.clone(),
            path: "/usr/local/bin:/usr/bin:/bin".into(),
            work: self.work.clone(),
            limits: self.limits,
        }
    }

    /// Runs git with `GIT_DIR` set to `git_dir` (or in `dir` when it is not a git directory)
    /// with a cleared environment, and returns its output.
    pub fn run(&self, dir: &Path, args: &[&str], git_dir: Option<&Path>) -> std::process::Output {
        self.run_env(dir, args, git_dir, &[])
    }

    pub fn run_env(
        &self,
        dir: &Path,
        args: &[&str],
        git_dir: Option<&Path>,
        env: &[(&str, &str)],
    ) -> std::process::Output {
        let mut command = Command::new(&self.git);
        command
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", self.root.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "lab")
            .env("GIT_AUTHOR_EMAIL", "lab@example.invalid")
            .env("GIT_COMMITTER_NAME", "lab")
            .env("GIT_COMMITTER_EMAIL", "lab@example.invalid")
            .env("GIT_AUTHOR_DATE", "1700000000 +0000")
            .env("GIT_COMMITTER_DATE", "1700000000 +0000")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        if let Some(git_dir) = git_dir {
            command.env("GIT_DIR", git_dir);
        }
        command.envs(env.iter().copied());
        command.output().expect("run git")
    }

    fn ok(output: std::process::Output, what: &str) -> String {
        assert!(
            output.status.success(),
            "{what}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub fn owner_git(&self, args: &[&str]) -> String {
        Self::ok(self.run(&self.owner, args, None), &args.join(" "))
    }

    pub fn remote_git(&self, args: &[&str]) -> String {
        Self::ok(
            self.run(&self.root, args, Some(&self.remote)),
            &args.join(" "),
        )
    }

    /// Git as the bot runs it in its jail: its own directory with `HEAD`, the owner's objects
    /// reached as an alternate. `input` goes to standard input.
    pub fn bot_git(&self, args: &[&str], input: &[u8]) -> String {
        self.unstore();
        let objects = self.owner_git.join("objects");
        let mut command = Command::new(&self.git);
        command
            .args(args)
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", self.root.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_DIR", &self.bot)
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &objects)
            .env("GIT_AUTHOR_NAME", "bot")
            .env("GIT_AUTHOR_EMAIL", "bot@example.invalid")
            .env("GIT_COMMITTER_NAME", "bot")
            .env("GIT_COMMITTER_EMAIL", "bot@example.invalid")
            .env("GIT_AUTHOR_DATE", "1700000100 +0000")
            .env("GIT_COMMITTER_DATE", "1700000100 +0000")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("spawn");
        {
            use std::io::Write;
            let mut stdin = child.stdin.take().expect("stdin");
            stdin.write_all(input).expect("input");
        }
        let output = child.wait_with_output().expect("wait");
        self.store();
        Self::ok(output, &args.join(" "))
    }

    /// Renames every `HEAD` in the bot's git directory to [`STORED_HEAD`], as the launcher stores
    /// it, and back.
    pub fn store(&self) {
        rename_all(&self.bot, "HEAD", STORED_HEAD);
    }

    pub fn unstore(&self) {
        rename_all(&self.bot, STORED_HEAD, "HEAD");
    }

    pub fn blob(&self, content: &[u8]) -> String {
        self.bot_git(&["hash-object", "-w", "--stdin"], content)
    }

    /// A tree from `(mode, type, id, name)` entries, made with `mktree`, which takes any name.
    pub fn tree(&self, entries: &[(&str, &str, &str, &str)]) -> String {
        let mut text = Vec::new();
        for (mode, kind, id, name) in entries {
            text.extend_from_slice(format!("{mode} {kind} {id}\t").as_bytes());
            text.extend_from_slice(name.as_bytes());
            text.push(0);
        }
        self.bot_git(&["mktree", "-z", "--missing"], &text)
    }

    /// The owner's `main` tree with `files` added or replaced, as a new tree.
    pub fn tree_with(&self, files: &[(&str, &[u8])]) -> String {
        let index = self.root.join("bot-index");
        let _ = std::fs::remove_file(&index);
        let index_env = index.to_str().expect("utf-8").to_owned();
        let main = self.owner_git(&["rev-parse", "main^{tree}"]);
        self.with_index(&index_env, &["read-tree", &main]);
        for (path, content) in files {
            let blob = self.blob(content);
            self.with_index(
                &index_env,
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &format!("100644,{blob},{path}"),
                ],
            );
        }
        self.with_index(&index_env, &["write-tree"])
    }

    fn with_index(&self, index: &str, args: &[&str]) -> String {
        self.unstore();
        let output = self.run_env(
            &self.root,
            args,
            Some(&self.bot),
            &[
                ("GIT_INDEX_FILE", index),
                (
                    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                    self.owner_git.join("objects").to_str().expect("utf-8"),
                ),
            ],
        );
        self.store();
        Self::ok(output, &args.join(" "))
    }

    /// A commit of `tree` with `parents`, written to the bot's objects.
    pub fn commit(&self, tree: &str, parents: &[&str], message: &str) -> String {
        let mut args = vec!["commit-tree", tree];
        for parent in parents {
            args.extend(["-p", parent]);
        }
        args.extend(["-m", message]);
        self.bot_git(&args, b"")
    }

    /// Points the bot's `branch` at `commit`, as a loose ref.
    pub fn set_branch(&self, branch: &str, commit: &str) {
        let path = self.bot.join("refs/heads").join(branch);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, format!("{commit}\n")).expect("ref");
    }

    pub fn bot_tip(&self, branch: &str) -> String {
        std::fs::read_to_string(self.bot.join("refs/heads").join(branch))
            .expect("ref")
            .trim()
            .to_owned()
    }

    /// A commit on the owner's `main` with `files`, on the bot's `branch`.
    pub fn bot_commit(&self, branch: &str, files: &[(&str, &[u8])]) -> String {
        let tree = self.tree_with(files);
        let parent = self.owner_git(&["rev-parse", "main"]);
        let commit = self.commit(&tree, &[&parent], "bot work");
        self.set_branch(branch, &commit);
        commit
    }

    /// Packs the bot's own objects, as `git gc` in the jail would.
    pub fn pack_bot(&self) {
        self.bot_git(&["repack", "-a", "-d", "-l", "-q"], b"");
    }

    pub fn canary_script(&self) -> PathBuf {
        let script = self.root.join("bin/canary");
        write_script(
            &script,
            &format!(
                "#!/bin/sh\necho ran >> '{}'\nexit 0\n",
                self.canary.display()
            ),
        );
        script
    }

    pub fn canary_fired(&self) -> bool {
        self.canary.exists()
    }

    /// Every file under the owner's folder but `.git/objects`, with its bytes, and every symlink
    /// with its target.
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let mut found = BTreeMap::new();
        walk(&self.owner, &self.owner, &mut found);
        found
    }

    /// A caller that waits as long as any operation of the lab may take.
    pub fn caller(&self) -> Caller {
        Caller::until(Instant::now() + Duration::from_secs(600))
    }

    pub fn tip(&self, branch: &str) -> Result<CommitId, Error> {
        ferry::tip(
            &self.settings(),
            &self.caller(),
            &self.bot,
            &self.owner_git,
            &branch_name(branch),
        )
    }

    /// Reads the tip of `branch` and imports it as bot `green`.
    pub fn import(&self, branch: &str, force: bool) -> Result<Imported, Error> {
        self.import_as("green", branch, force)
    }

    pub fn import_as(&self, bot: &str, branch: &str, force: bool) -> Result<Imported, Error> {
        self.import_with(bot, branch, force, &self.caller())
    }

    /// Imports `branch` as `bot` for `caller`, with `.husky` protected.
    pub fn import_with(
        &self,
        bot: &str,
        branch: &str,
        force: bool,
        caller: &Caller,
    ) -> Result<Imported, Error> {
        let commit = self.tip(branch)?;
        let import = Import {
            branch: branch_name(branch),
            commit,
            force,
        };
        let charged = self.charged.clone();
        ferry::import(
            &self.settings(),
            caller,
            &BotId::new(bot),
            &self.bot,
            &self.owner_git,
            &[".husky".to_owned()],
            &import,
            &Charge::new(move |bytes| {
                charged.fetch_add(bytes, Ordering::SeqCst);
            }),
        )
    }

    /// The report a publish of `commit` would be decided on, with `.husky` protected.
    pub fn unseen(&self, commit: &str) -> Result<Vec<String>, Error> {
        ferry::unseen(
            &self.settings(),
            &self.caller(),
            &self.owner_git,
            &[".husky".to_owned()],
            &CommitId::parse(commit).expect("commit"),
        )
    }

    /// Bot `green`'s namespace and whether `branch` is in it.
    pub fn namespace(&self, branch: &str) -> Result<broker::Namespace, Error> {
        ferry::namespace(
            &self.settings(),
            &self.caller(),
            &BotId::new("green"),
            &self.owner_git,
            &branch_name(branch),
        )
    }

    pub fn publish(
        &self,
        branch: &str,
        commit: &str,
        remote: &str,
        target: &str,
        force: bool,
    ) -> Result<Published, Error> {
        self.publish_env(branch, commit, remote, target, force, &[])
    }

    /// Publishes as bot `green`, with `env` as the owner's settings name it for the push.
    pub fn publish_env(
        &self,
        branch: &str,
        commit: &str,
        remote: &str,
        target: &str,
        force: bool,
        env: &[(&str, &str)],
    ) -> Result<Published, Error> {
        let publish = Publish {
            branch: branch_name(branch),
            commit: CommitId::parse(commit).expect("commit"),
            remote: RemoteName::parse(remote).expect("remote"),
            target: branch_name(target),
            force,
        };
        let env: Vec<(OsString, OsString)> =
            env.iter().map(|(k, v)| (k.into(), v.into())).collect();
        ferry::publish(
            &self.settings(),
            &self.caller(),
            &BotId::new("green"),
            &self.owner_git,
            &env,
            &publish,
        )
    }

    /// The commit `refs/foldbots/green/<branch>` holds in the owner's repository.
    pub fn imported(&self, branch: &str) -> Option<String> {
        let output = self.run(
            &self.owner,
            &[
                "rev-parse",
                "--verify",
                "-q",
                &format!("refs/foldbots/green/{branch}"),
            ],
            None,
        );
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// Whether the owner's store holds `id`.
    pub fn owner_has(&self, id: &str) -> bool {
        self.run(&self.owner, &["cat-file", "-e", id], None)
            .status
            .success()
    }

    /// The bytes the lab's imports charged so far.
    pub fn charged(&self) -> u64 {
        self.charged.load(Ordering::SeqCst)
    }

    /// The scratch folder the tool works in holds nothing once an operation ends.
    pub fn work_is_empty(&self) -> bool {
        std::fs::read_dir(&self.work)
            .expect("work")
            .next()
            .is_none()
    }
}

/// Writes the program `text` at `path`, executable. A file this process writes can be held open
/// for writing, for a moment, by a child another test forks meanwhile, and running it then fails
/// with "text file busy": the program is copied in place by `cp`, whose descriptor no child here
/// inherits.
pub fn write_script(path: &Path, text: &str) {
    let draft = path.with_extension("draft");
    std::fs::write(&draft, text).expect("script");
    copy_script(&draft, path);
}

/// Copies the program at `from` to `to`, executable, by `cp`: see [`write_script`].
pub fn copy_script(from: &Path, to: &Path) {
    let copied = Command::new("/bin/cp")
        .arg(from)
        .arg(to)
        .env_clear()
        .status()
        .expect("cp");
    assert!(copied.success(), "cp");
    std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

pub fn branch_name(name: &str) -> BranchName {
    BranchName::parse(name).expect("branch name")
}

fn rename_all(dir: &Path, from: &str, to: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = entry.file_type().expect("type");
        if kind.is_dir() {
            rename_all(&path, from, to);
        }
        if entry.file_name() == from {
            std::fs::rename(&path, dir.join(to)).expect("rename");
        }
    }
}

fn walk(top: &Path, dir: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
        let path = entry.path();
        let relative = path
            .strip_prefix(top)
            .expect("under top")
            .to_string_lossy()
            .into_owned();
        if relative == ".git/objects" {
            continue;
        }
        let kind = entry.file_type().expect("type");
        if kind.is_symlink() {
            let target = std::fs::read_link(&path).expect("link");
            found.insert(relative, target.into_os_string().into_encoded_bytes());
        } else if kind.is_dir() {
            found.insert(format!("{relative}/"), Vec::new());
            walk(top, &path, found);
        } else {
            found.insert(relative, std::fs::read(&path).expect("read"));
        }
    }
}

/// What changed between two snapshots: paths added, removed or changed.
pub fn changes(
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    let mut changed: Vec<String> = after
        .iter()
        .filter(|(path, bytes)| before.get(*path) != Some(bytes))
        .map(|(path, _)| path.clone())
        .collect();
    changed.extend(
        before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .map(|path| format!("-{path}")),
    );
    changed
}
