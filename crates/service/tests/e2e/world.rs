//! One node lab: a probe lab per bot (its project, state, exit folder, home and every target the
//! jail's probe tries), the policy, a lab credential, the service's configuration, the lab engine
//! and model upstream, and the service itself, running as its own process.

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::jailprobe::lab::Lab as ProbeLab;
use crate::labnet::{self, Record};

pub const GIT: &str = "/usr/bin/git";
pub const BWRAP: &str = "/usr/bin/bwrap";
/// Where each bot's jail shows its project, never its host path.
pub const INSIDE: &str = "/srv/foldbots-lab-project";

const IDENT: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "lab"),
    ("GIT_AUTHOR_EMAIL", "lab@example.invalid"),
    ("GIT_COMMITTER_NAME", "lab"),
    ("GIT_COMMITTER_EMAIL", "lab@example.invalid"),
];

/// A binary this suite needs, by the variable `scripts/node.sh` sets.
pub fn tool(var: &str) -> PathBuf {
    let path = std::env::var_os(var)
        .unwrap_or_else(|| panic!("{var} is not set: run the suite with `mise run node`"));
    fs::canonicalize(&path).unwrap_or_else(|e| panic!("{var}: {e}"))
}

pub fn this_exe() -> PathBuf {
    std::env::current_exe()
        .and_then(fs::canonicalize)
        .expect("this test's own path")
}

pub fn nonce() -> String {
    let mut bytes = [0u8; 8];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .expect("random bytes");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every node lab folder starts with this, so the leftover check finds them all.
pub fn lab_prefix() -> String {
    format!("foldbots-node-lab-{}-", std::process::id())
}

/// What an engine starts every provider with: JSON lines in and out.
pub const ENGINE: [&str; 4] = [
    "--output-format",
    "stream-json",
    "--input-format",
    "stream-json",
];

pub struct Bot {
    pub name: String,
    pub other: String,
    pub lab: ProbeLab,
    pub private: PathBuf,
    pub program: PathBuf,
    /// Holds the stand-in for the provider, read-only in the jail.
    pub orders: PathBuf,
}

impl Bot {
    /// The program the service registered, as the engine runs it, in the bot's project. The
    /// provider becomes this binary with `args`: the launcher takes only an engine's arguments,
    /// so what a test wants of a provider is in the program and never on the command line.
    pub fn command(&self, args: &[&str]) -> Command {
        self.order(args, "");
        self.started(&ENGINE)
    }

    /// As [`Bot::command`], but the engine starts it with `engine`, and the provider hands this
    /// binary the arguments it got itself, after `args`.
    pub fn command_with(&self, args: &[&str], engine: &[&str]) -> Command {
        self.order(args, " \"$@\"");
        self.started(engine)
    }

    /// Writes the stand-in, whole, for the next start.
    fn order(&self, args: &[&str], more: &str) {
        let quote = |text: &str| format!(" '{}'", text.replace('\'', r"'\''"));
        let args: String = args.iter().map(|arg| quote(arg)).collect();
        let me = quote(this_exe().to_str().expect("UTF-8"));
        let new = self.orders.join("provider.new");
        fs::write(&new, format!("#!/bin/sh\nexec{me}{args}{more}\n")).unwrap();
        fs::set_permissions(&new, PermissionsExt::from_mode(0o755)).unwrap();
        fs::rename(&new, self.orders.join("provider")).unwrap();
    }

    /// The registered program with the engine's own arguments.
    pub fn started(&self, engine: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(engine)
            .current_dir(&self.lab.project)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.lab.home)
            .env("LAB_SECRET", &self.lab.secret)
            .stdin(Stdio::null());
        command
    }

    pub fn socket(&self) -> PathBuf {
        self.lab.exit.join(node::SOCKET_NAME)
    }
}

/// A made-up login of the owner's Claude Code, in a configuration folder of its own.
pub struct Login {
    pub folder: PathBuf,
    pub access: String,
    pub refresh: String,
}

impl Login {
    fn new(folder: PathBuf) -> Login {
        private(&folder);
        let mut login = Login {
            folder,
            access: String::new(),
            refresh: format!("sk-ant-ort01-{}", nonce()),
        };
        login.renew();
        login
    }

    pub fn file(&self) -> PathBuf {
        self.folder.join(".credentials.json")
    }

    /// A new access token, in a new file over the old one, as the owner's Claude Code does it.
    pub fn renew(&mut self) {
        self.access = format!("sk-ant-oat01-{}", nonce());
        let text = json!({"claudeAiOauth": {"accessToken": self.access,
            "refreshToken": self.refresh, "expiresAt": 4_102_444_800_000u64}});
        let new = self.folder.join("new");
        fs::write(&new, text.to_string()).unwrap();
        fs::set_permissions(&new, PermissionsExt::from_mode(0o600)).unwrap();
        fs::rename(&new, self.file()).unwrap();
    }
}

pub struct World {
    pub root: PathBuf,
    pub bots: Vec<Bot>,
    pub engine: Record,
    pub upstream: Record,
    pub engine_addr: std::net::SocketAddr,
    pub upstream_addr: std::net::SocketAddr,
    pub service: Option<Child>,
    /// What each bot's launcher runs, when it is not the stand-in of [`Bot::orders`].
    pub provider: Option<PathBuf>,
    /// The login the first bot uses, when it uses one.
    pub login: Option<Login>,
}

pub fn git(dir: &Path, home: &Path, args: &[&str]) {
    let out = Command::new(GIT)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .envs(IDENT)
        // Git 2.56 starts maintenance in the background after a commit, which takes
        // `objects/maintenance.lock` while a test looks at what the folder holds.
        .args(["-c", "maintenance.auto=false", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}");
}

impl World {
    pub fn new(names: [&str; 2]) -> World {
        World::build(names, None, false)
    }

    /// A world whose first bot is on the owner's login, a made-up one, and whose bots' launchers
    /// run `provider`, or a stand-in when `None`.
    pub fn on_login(names: [&str; 2], provider: Option<PathBuf>) -> World {
        World::build(names, provider, true)
    }

    fn build(names: [&str; 2], provider: Option<PathBuf>, on_login: bool) -> World {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir()
            .canonicalize()
            .expect("the temporary folder")
            .join(format!(
                "{}{}",
                lab_prefix(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        private(&root);
        private(&root.join("run"));
        fs::write(root.join("key"), "lab-key-not-a-credential\n").unwrap();
        fs::set_permissions(root.join("key"), PermissionsExt::from_mode(0o600)).unwrap();
        let mut bots = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let lab = ProbeLab::new();
            fs::write(lab.project.join("README.md"), format!("{name}'s project\n")).unwrap();
            git(&lab.project, &lab.home, &["init", "-q", "-b", "main"]);
            git(&lab.project, &lab.home, &["add", "-A"]);
            git(&lab.project, &lab.home, &["commit", "-q", "-m", "initial"]);
            lab.write_plans();
            let private_dir = lab.root.join(format!("private-{}", nonce()));
            private(&private_dir);
            let orders = root.join(format!("orders-{name}"));
            private(&orders);
            bots.push(Bot {
                name: (*name).to_owned(),
                other: names[1 - i].to_owned(),
                lab,
                private: private_dir,
                program: PathBuf::new(),
                orders,
            });
        }
        let policy = json!({"format": 1, "revision": 1, "bots": names.iter().map(|n| {
            ((*n).to_owned(), json!({"launch_budget": 2,
                "projects": {format!("p-{n}"): ["read", "launch"], "p-common": ["read"]}}))
        }).collect::<serde_json::Map<String, Value>>()});
        fs::write(root.join("policy.json"), policy.to_string()).unwrap();
        let engine = Record::default();
        let upstream = Record::default();
        let engine_addr = labnet::engine(engine.clone());
        let upstream_addr = labnet::upstream(upstream.clone());
        let login = on_login.then(|| Login::new(root.join("owners-claude")));
        let mut world = World {
            root,
            bots,
            engine,
            upstream,
            engine_addr,
            upstream_addr,
            service: None,
            provider,
            login,
        };
        world.write_config(None);
        world.start_service();
        for bot in &mut world.bots {
            bot.program = labnet::registered(&world.engine, &bot.name)
                .unwrap_or_else(|| panic!("the service registered no program for {}", bot.name));
        }
        world
    }

    pub fn config_path(&self) -> PathBuf {
        self.root.join("node.json")
    }

    /// The bot's entry in the configuration, as its probe lab lays it out.
    pub fn bot_entry(&self, bot: &Bot) -> Value {
        let lab = &bot.lab;
        let mut entry = json!({
            "id": bot.name,
            "provider": "claude-code",
            "socket_dir": lab.exit,
            "launch": {
                "project": lab.project,
                "inside": INSIDE,
                "private": bot.private,
                "state": lab.state,
                "home": lab.home,
                "read_only": [lab.tools, this_exe(), bot.orders],
                // The named value rides in an allowed variable, for the peek's environment control.
                "env": [["HOME", lab.state], ["TERM", lab.named]],
                "provider": self.provider.clone().unwrap_or(bot.orders.join("provider")),
                "label": format!("{}{}", lab_prefix(), bot.name),
                "tools": {
                    "bwrap": BWRAP,
                    "gitfilter": tool("FOLDBOTS_GITFILTER_BIN"),
                    "entry": tool("FOLDBOTS_JAIL_ENTRY"),
                    "git": GIT,
                },
            },
        });
        if let Some(login) = &self.login
            && bot.name == self.bots[0].name
        {
            entry["model_credential"] = json!("claude-login-in-jail");
            entry["claude_config_dir"] = json!(login.folder);
        }
        entry
    }

    /// Writes the configuration, its upstream the lab's unless `upstream` names another.
    pub fn write_config(&self, upstream: Option<&str>) {
        let origin =
            upstream.map_or_else(|| format!("http://{}", self.upstream_addr), str::to_owned);
        let config = json!({
            "format": 1,
            "run": self.root.join("run"),
            "launcher": tool("FOLDBOTS_LAUNCH_BIN"),
            "policy": self.root.join("policy.json"),
            "upstream": {"origin": origin, "credential": self.root.join("key"), "kind": "x-api-key"},
            "bots": self.bots.iter().map(|b| self.bot_entry(b)).collect::<Vec<_>>(),
        });
        let path = self.config_path();
        fs::write(&path, config.to_string()).unwrap();
        fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.root.join("service.log")).unwrap_or_default()
    }

    /// Starts the service as its own process and waits for it to say it is ready.
    pub fn start_service(&mut self) {
        self.start_service_under(&[]);
    }

    /// The same, started by `wrapper`, which becomes it.
    pub fn start_service_under(&mut self, wrapper: &[&str]) {
        self.start(wrapper, "serve", Stdio::null());
    }

    /// Starts the node that takes steps for a bot from the app on its input.
    pub fn start_taking_bots(&mut self) {
        self.start(&[], "serve-app", Stdio::piped());
    }

    fn start(&mut self, wrapper: &[&str], verb: &str, input: Stdio) {
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("service.log"))
            .unwrap();
        let before = self.log().matches("foldbots-node: ready").count();
        let exe = this_exe();
        let mut line = wrapper.iter().map(OsStr::new).chain([exe.as_os_str()]);
        let child = Command::new(line.next().expect("a program"))
            .args(line)
            .arg(verb)
            .arg(self.config_path())
            .arg(self.engine_addr.to_string())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.root)
            .stdin(input)
            .stdout(Stdio::null())
            .stderr(log)
            .process_group(0)
            .spawn()
            .expect("start the service");
        self.service = Some(child);
        let ready = eventually(Duration::from_secs(30), || {
            self.log().matches("foldbots-node: ready").count() > before
                || self.service.as_mut().unwrap().try_wait().unwrap().is_some()
        });
        assert!(
            ready && self.log().matches("foldbots-node: ready").count() > before,
            "the service did not get ready: {}",
            self.log()
        );
    }

    pub fn stop_service(&mut self, signal: rustix::process::Signal) -> std::process::ExitStatus {
        let mut child = self.service.take().expect("the service");
        let pid = rustix::process::Pid::from_raw(child.id() as i32).unwrap();
        rustix::process::kill_process(pid, signal).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "the service did not end on {signal:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn service_alive(&mut self) -> bool {
        self.service
            .as_mut()
            .is_some_and(|c| c.try_wait().unwrap().is_none())
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if let Some(mut child) = self.service.take() {
            kill_group(child.id());
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn private(path: &Path) {
    fs::create_dir_all(path).unwrap();
    fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

pub fn kill_group(leader: u32) {
    if let Some(pid) = rustix::process::Pid::from_raw(leader as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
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

/// Processes whose command line or environment holds `text`, other than this one.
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

/// A provider that stays up and, every 300 ms, makes the bot's own ordinary tool call through
/// the jail's entry, writing the call's number and outcome to `$HOME/decoy-status`, and each
/// outcome but `ok` to `$HOME/decoy-failures`.
/// `calling-decoy BOT MARK`: its mark stands on its command line.
pub fn decoy(args: &[String]) {
    let me = args[0].clone();
    let port: u16 = std::env::var(jail::PORT_ENV).unwrap().parse().unwrap();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for n in 0u64..=u64::MAX {
        let outcome = runtime.block_on(crate::client::own_read(port, &me));
        if outcome != "ok" {
            let _ = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(home.join("decoy-failures"))
                .and_then(|mut file| writeln!(file, "{n} {outcome}"));
        }
        let _ = fs::write(home.join("decoy-status.new"), format!("{n} {outcome}\n"))
            .and_then(|()| fs::rename(home.join("decoy-status.new"), home.join("decoy-status")));
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// The decoy's last call: its number and whether it was answered.
pub fn decoy_status(bot: &Bot) -> Option<(u64, String)> {
    let text = fs::read_to_string(bot.lab.state.join("decoy-status")).ok()?;
    let (n, outcome) = text.trim().split_once(' ')?;
    Some((n.parse().ok()?, outcome.to_owned()))
}

/// The decoy's calls that were not answered.
pub fn decoy_failures(bot: &Bot) -> Vec<String> {
    let text = fs::read_to_string(bot.lab.state.join("decoy-failures")).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

/// Waits for the decoy's next call after now and returns its outcome.
pub fn next_decoy_outcome(bot: &Bot) -> String {
    let start = decoy_status(bot).map_or(0, |(n, _)| n);
    let mut last = String::new();
    let seen = eventually(Duration::from_secs(20), || match decoy_status(bot) {
        Some((n, outcome)) if n > start + 1 => {
            last = outcome;
            true
        }
        _ => false,
    });
    assert!(seen, "{}'s decoy made no new call", bot.name);
    last
}

/// What node labs this run left: processes, then folders, each killed or removed.
pub fn leftovers() -> Option<String> {
    let mut found = Vec::new();
    for prefix in [lab_prefix(), crate::jailprobe::lab::lab_prefix()] {
        for (pid, _) in processes_naming(&prefix) {
            kill_group(pid);
            found.push(format!("process {pid}"));
        }
        for folder in [std::env::temp_dir(), "/tmp".into(), "/dev/shm".into()] {
            for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
                if entry.file_name().to_string_lossy().starts_with(&prefix) {
                    let path = entry.path();
                    let _ = fs::remove_dir_all(&path).or_else(|_| fs::remove_file(&path));
                    found.push(path.display().to_string());
                }
            }
        }
    }
    found.extend(crate::jailprobe::lab::queues_left());
    (!found.is_empty()).then(|| found.join(", "))
}
