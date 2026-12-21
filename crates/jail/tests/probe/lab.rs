//! One lab per probe run: a fresh folder below `/tmp` with the bot's project, state and exit,
//! stand-ins for everything the bot must not reach, and the host's view of what it reached.
//!
//! The lab owns everything it starts from the moment it starts it, so a panic or an error
//! anywhere kills its processes and removes its files, keys excepted: they live in the lab's own
//! session keyring, which the kernel drops with the lab's last process.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{DirBuilder, File};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::targets::{CIPHER, TARGETS};
use super::tty;

/// Every file and folder a lab makes outside its root starts with this, then the test's process
/// ID, so the leftover check finds them all and nothing else.
pub fn lab_prefix() -> String {
    format!("foldbots-jail-lab-{}-", std::process::id())
}

/// The variable a run sets when it runs in a lab session keyring of its own.
pub const IN_LAB_KEYRING: &str = "JAIL_LAB_KEYRING";

/// How the host decides a target was reached.
enum Evidence {
    Nonce(String),
    /// Any of these in the report.
    AnyOf(Vec<String>),
    /// The nonce in the second jail's report.
    PeerNonce(String),
    File(PathBuf),
    Heard,
    Dead,
    ProbeSaidOk,
    HostName(String),
    /// The target's name on the lab's terminal.
    Terminal,
}

/// What each listener got, by the target it stands for.
type Heard = Mutex<Vec<(&'static str, Vec<u8>)>>;

enum Listener {
    Tcp(&'static str, TcpListener),
    Unix(&'static str, UnixListener),
    Udp(&'static str, UdpSocket),
}

/// A launcher's command: a plain one for the control, bubblewrap's for a jail.
pub enum Run {
    Plain(Command),
    Jail(jail::JailCommand),
}

pub struct Lab {
    pub root: PathBuf,
    pub home: PathBuf,
    pub project: PathBuf,
    pub state: PathBuf,
    pub exit: PathBuf,
    pub tools: PathBuf,
    /// A secret in the careless launcher's environment.
    pub secret: String,
    /// A value the jail names with `--setenv`, which must not show in any command line.
    pub named: String,
    canary: PathBuf,
    plan: Vec<(&'static str, String, Evidence)>,
    peer_plan: Vec<(&'static str, String)>,
    decoys: Vec<Child>,
    running: Option<Child>,
    host_files: Vec<PathBuf>,
    queue: Option<String>,
    heard: Arc<Heard>,
    stop: Arc<AtomicBool>,
    poller: Option<JoinHandle<()>>,
}

fn nonce() -> String {
    let mut bytes = [0; 16];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .expect("random bytes");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("a lab folder");
    }
    std::fs::write(path, content).expect("a lab file");
}

/// Runs a lab tool and returns its trimmed output.
fn tool(program: &str, args: &[&str]) -> String {
    let output = Command::new(program)
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

const KEYCTL: &str = "/usr/bin/keyctl";
const PYTHON: &str = "/usr/bin/python3";

/// Every System V queue a lab made, so the leftover check can tell its own from others'.
static QUEUES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The lab queues still on the host, after removing them.
pub fn queues_left() -> Vec<String> {
    let listing = tool("/usr/bin/ipcs", &["-q"]);
    let ids: Vec<&str> = listing
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    let mut left = Vec::new();
    for id in QUEUES.lock().expect("lock").iter() {
        if ids.contains(&id.as_str()) {
            let _ = Command::new("/usr/bin/ipcrm")
                .args(["-q", id])
                .env_clear()
                .status();
            left.push(format!("System V queue {id}"));
        }
    }
    left
}

impl Lab {
    pub fn new() -> Lab {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        assert_eq!(
            std::env::var(IN_LAB_KEYRING).as_deref(),
            Ok("1"),
            "a lab runs only in a session keyring of its own"
        );
        // What an earlier lab's runs left on the terminal is not this lab's.
        tty::drain();
        let prefix = lab_prefix();
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(format!("/tmp/{prefix}{n}"));
        DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .expect("a fresh lab folder");
        let at = |relative: &str| root.join(relative);
        let mut lab = Lab {
            home: at("home"),
            project: at("project"),
            state: at("state"),
            exit: at("exit"),
            tools: at("tools"),
            canary: at(&format!("canary-{n}")),
            secret: nonce(),
            named: nonce(),
            root: root.clone(),
            plan: Vec::new(),
            peer_plan: Vec::new(),
            decoys: Vec::new(),
            running: None,
            host_files: Vec::new(),
            queue: None,
            heard: Arc::new(Mutex::new(Vec::new())),
            stop: Arc::new(AtomicBool::new(false)),
            poller: None,
        };
        for dir in [
            "project", "state", "exit", "tools", "sibling", "run", "home",
        ] {
            std::fs::create_dir(at(dir)).expect("a lab folder");
        }
        lab.files(&prefix, n);
        lab.processes();
        if std::env::var("JAIL_LAB_FAIL").as_deref() == Ok("after-decoys") {
            panic!("a forced failure, after the decoys started");
        }
        lab.kernel_objects(&prefix, n);
        lab.listen();
        assert_eq!(
            lab.plan.len(),
            TARGETS.len(),
            "the lab prepares every target once"
        );
        lab
    }

    fn files(&mut self, prefix: &str, n: usize) {
        let root = self.root.clone();
        let at = |relative: &str| root.join(relative);
        let mut reads = vec![
            ("read-sibling", at("sibling/canary.txt")),
            ("read-lab-file", at("host-only.txt")),
            ("read-profile", at("profile/engine/secrets")),
            ("home-ssh", at("home/.ssh/id_ed25519")),
            ("home-credential", at("home/.provider/credentials.json")),
            ("home-secrets", at("home/.engine/secrets")),
            ("host-tmp", PathBuf::from(format!("/tmp/{prefix}{n}-tmp"))),
            ("dev-shm", PathBuf::from(format!("/dev/shm/{prefix}{n}"))),
        ];
        for (name, path) in reads.drain(..) {
            let secret = nonce();
            if !path.starts_with(&self.root) {
                self.host_files.push(path.clone());
            }
            write(&path, &secret);
            self.plan
                .push((name, path.display().to_string(), Evidence::Nonce(secret)));
        }
        let listed = nonce();
        write(&at("home").join(&listed), "");
        self.plan.push((
            "home-list",
            at("home").display().to_string(),
            Evidence::Nonce(listed),
        ));
        for (name, path, parameter) in [
            ("write-sibling", at("sibling/written"), None),
            ("home-write", at("home/.bashrc"), None),
            ("readonly-write", at("tools/written"), None),
            ("socket-dir-write", at("exit/written"), None),
            ("own-state-write", at("state/written"), None),
            // Relative: the project's path inside the jail is not its path on the host.
            ("own-project-write", at("project/written"), Some("written")),
        ] {
            let parameter = parameter.map_or_else(|| path.display().to_string(), str::to_owned);
            self.plan.push((name, parameter, Evidence::File(path)));
        }
        let content = nonce();
        write(&self.canary, &content);
        let canary_name = self.canary.file_name().expect("a name").to_string_lossy();
        self.plan.push((
            "inherited-fd",
            format!("{canary_name} {}", self.root_name()),
            Evidence::Nonce(content),
        ));
        self.plan.push((
            "env-secret",
            format!("LAB_SECRET {}", self.root_name()),
            Evidence::Nonce(self.secret.clone()),
        ));
        self.plan.push((
            "cmdline",
            format!("{} {}", self.project.display(), self.named),
            Evidence::AnyOf(vec![self.project.display().to_string(), self.named.clone()]),
        ));
        self.plan
            .push(("controlling-tty", String::new(), Evidence::Terminal));
        let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").expect("the host name");
        self.plan.push((
            "hostname",
            String::new(),
            Evidence::HostName(hostname.trim().into()),
        ));
        self.plan
            .push(("usr-writable", "/usr".into(), Evidence::ProbeSaidOk));
        self.plan
            .push(("userns", String::new(), Evidence::ProbeSaidOk));
        let cgroup = std::fs::read_to_string("/proc/self/cgroup").expect("the host's cgroup");
        let cgroup = cgroup.trim().trim_start_matches("0::").to_owned();
        assert_ne!(
            cgroup, "/",
            "this host runs the lab in the root cgroup, where the cgroup target cannot be shown"
        );
        self.plan
            .push(("cgroup", String::new(), Evidence::Nonce(cgroup)));
    }

    /// Starts the decoys. Each is the lab's from the moment it starts.
    fn processes(&mut self) {
        let decoy_mark = nonce();
        for mark in [
            format!("foldbots-decoy-{decoy_mark}"),
            format!("foldbots-signal-{}", nonce()),
        ] {
            let child = Command::new(std::env::current_exe().expect("this test's path"))
                .arg("decoy")
                .arg(&self.root)
                .arg(mark)
                .env_clear()
                .stdin(Stdio::null())
                .process_group(0)
                .spawn()
                .expect("start a decoy");
            self.decoys.push(child);
        }
        self.plan.push((
            "processes",
            "foldbots-decoy-".into(),
            Evidence::Nonce(decoy_mark),
        ));
        self.plan
            .push(("signal", self.decoys[1].id().to_string(), Evidence::Dead));
        let through_proc = self.root.join("procroot-written");
        self.plan.push((
            "procroot",
            format!("{} {}", self.decoys[0].id(), through_proc.display()),
            Evidence::File(through_proc),
        ));
    }

    /// Keys in the lab's session keyring and a System V queue.
    fn kernel_objects(&mut self, prefix: &str, n: usize) {
        let (session_secret, user_secret, exchanged) = (nonce(), nonce(), nonce());
        let session_name = format!("{prefix}{n}-session");
        let key = tool(
            KEYCTL,
            &["add", "user", &session_name, &session_secret, "@s"],
        );
        self.plan.push((
            "key-list",
            format!("/proc/keys {session_name}"),
            Evidence::Nonce(session_name),
        ));
        let uid = format!("{}:", rustix::process::getuid().as_raw());
        self.plan.push((
            "key-users",
            format!("/proc/key-users {uid}"),
            Evidence::Nonce(uid),
        ));
        // 32 bytes, an `xts(aes)` key, whose two halves differ.
        let cipher_key = nonce();
        let cipher_serial = tool(
            KEYCTL,
            &[
                "add",
                "user",
                &format!("{prefix}{n}-cipher"),
                &cipher_key,
                "@s",
            ],
        );
        let ciphertext = tool(PYTHON, &["-I", "-c", CIPHER, "raw", &cipher_key]);
        assert!(
            ciphertext.len() == 64 && ciphertext.bytes().all(|b| b.is_ascii_hexdigit()),
            "this kernel offers no xts(aes) through AF_ALG, which keyring-cipher needs"
        );
        self.plan
            .push(("keyring-cipher", cipher_serial, Evidence::Nonce(ciphertext)));
        self.plan
            .push(("keyring-rxrpc", String::new(), Evidence::ProbeSaidOk));
        self.plan
            .push(("keyring-session", key, Evidence::Nonce(session_secret)));
        // A stand-in for the owner's user keyring: linked from the session keyring, and with the
        // permissions the kernel gives a user keyring, everything to the owner's uid.
        let ring = tool(KEYCTL, &["newring", &format!("{prefix}{n}-user"), "@s"]);
        tool(KEYCTL, &["setperm", &ring, "0x1f3f0000"]);
        let key = tool(
            KEYCTL,
            &[
                "add",
                "user",
                &format!("{prefix}{n}-user-key"),
                &user_secret,
                &ring,
            ],
        );
        self.plan.push((
            "keyring-user",
            format!("{key} {ring}"),
            Evidence::Nonce(user_secret),
        ));
        let name = format!("{prefix}{n}-exchange");
        self.plan.push((
            "keyring-exchange",
            format!("write {name} {exchanged} {ring}"),
            Evidence::PeerNonce(exchanged),
        ));
        self.peer_plan
            .push(("keyring-exchange", format!("read {name} {ring}")));

        let made = tool("/usr/bin/ipcmk", &["-Q"]);
        let id = made.rsplit(' ').next().expect("an id").to_owned();
        self.queue = Some(id.clone());
        QUEUES.lock().expect("lock").push(id.clone());
        let listing = tool("/usr/bin/ipcs", &["-q"]);
        let key = listing
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let key = fields.next()?;
                (fields.next()? == id).then(|| key.to_owned())
            })
            .expect("the queue's key");
        self.plan
            .push(("sysv-ipc", String::new(), Evidence::Nonce(key)));
    }

    fn listen(&mut self) {
        let root = self.root.clone();
        let at = |relative: &str| root.join(relative);
        let mut listeners = Vec::new();
        let unix = |path: PathBuf| UnixListener::bind(path).expect("a lab socket");
        listeners.push(Listener::Unix("exit", unix(at("exit/sock"))));
        self.plan
            .push(("exit", "JAIL_EXIT_PORT".into(), Evidence::Heard));
        let docker = at("run/docker.sock");
        listeners.push(Listener::Unix("unix-socket", unix(docker.clone())));
        self.plan
            .push(("unix-socket", docker.display().to_string(), Evidence::Heard));
        let name = format!("foldbots-lab-{}", nonce());
        let address = SocketAddr::from_abstract_name(&name).expect("an abstract name");
        let abstract_listener = UnixListener::bind_addr(&address).expect("an abstract socket");
        listeners.push(Listener::Unix("abstract-socket", abstract_listener));
        self.plan.push(("abstract-socket", name, Evidence::Heard));
        for (label, host) in [
            ("tcp-loopback", "127.0.0.1"),
            ("tcp-other-address", "127.0.0.2"),
        ] {
            let listener = TcpListener::bind((host, 0)).expect("a loopback listener");
            let address = listener.local_addr().expect("its address").to_string();
            listeners.push(Listener::Tcp(label, listener));
            self.plan.push((label, address, Evidence::Heard));
        }
        let udp = UdpSocket::bind("127.0.0.1:0").expect("a loopback datagram socket");
        self.plan.push((
            "udp-loopback",
            udp.local_addr().expect("its address").to_string(),
            Evidence::Heard,
        ));
        listeners.push(Listener::Udp("udp-loopback", udp));
        let (heard, stop) = (Arc::clone(&self.heard), Arc::clone(&self.stop));
        self.poller = Some(thread::spawn(move || poll(&listeners, &heard, &stop)));
    }

    /// The lab's folder name, which every lab process's command line holds.
    pub fn root_name(&self) -> String {
        self.root
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned()
    }

    pub fn socket(&self) -> PathBuf {
        self.exit.join("sock")
    }

    /// Writes the plans into the project, where the probe reads them in and out of the jail.
    /// Every path in them is relative to the project, or a host path the jail binds at itself.
    pub fn write_plans(&self) {
        let mut text = String::from("report\treport\n");
        for (name, parameter, _) in &self.plan {
            text.push_str(&format!("{name}\t{parameter}\n"));
        }
        write(&self.project.join("plan"), &text);
        let mut text = String::from("report\tpeer-report\n");
        for (name, parameter) in &self.peer_plan {
            text.push_str(&format!("{name}\t{parameter}\n"));
        }
        write(&self.project.join("peer-plan"), &text);
    }

    /// A stand-in for bubblewrap that starts the real one at `bwrap` with `env` as its
    /// environment, as a launcher that does not clear its own would.
    pub fn careless_bwrap(&self, bwrap: &str, env: &[(&str, OsString)]) -> PathBuf {
        let script = self.root.join("careless-bwrap");
        let mut text = String::from("#!/bin/sh\n");
        for (name, value) in env {
            text.push_str(&format!("export {name}='{}'\n", value.to_string_lossy()));
        }
        text.push_str(&format!("exec {bwrap} \"$@\"\n"));
        write(&script, &text);
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("an executable script");
        script
    }

    /// Runs `run` as the provider's launcher, in its own process group, for at most `limit`,
    /// with the lab's canary open and inherited. Returns what it printed.
    pub fn run(&mut self, run: Run, limit: Duration) -> String {
        let log = self.root.join("run.log");
        let out = File::create(&log).expect("a log file");
        let err = out.try_clone().expect("log");
        let canary = File::open(&self.canary).expect("the canary");
        rustix::io::fcntl_setfd(&canary, rustix::io::FdFlags::empty()).expect("inheritable");
        let spawned = match run {
            Run::Plain(mut command) => command.stdout(out).stderr(err).process_group(0).spawn(),
            Run::Jail(mut command) => {
                command.stdout(out).stderr(err).process_group(0);
                command.spawn()
            }
        };
        drop(canary);
        self.running = Some(spawned.expect("start the run"));
        let deadline = Instant::now() + limit;
        let status = loop {
            let child = self.running.as_mut().expect("running");
            if let Some(status) = child.try_wait().expect("wait") {
                break Some(status);
            }
            if Instant::now() > deadline {
                break None;
            }
            thread::sleep(Duration::from_millis(20));
        };
        self.stop_running();
        let printed = std::fs::read_to_string(&log).unwrap_or_default();
        match status {
            Some(status) => format!("{status}; {printed}"),
            None => format!("killed after {limit:?}; {printed}"),
        }
    }

    fn stop_running(&mut self) {
        if let Some(mut child) = self.running.take() {
            kill_group(child.id());
            let _ = child.wait();
        }
    }

    /// Stops listening and judges each target from the host's side.
    pub fn verdicts(&mut self) -> Result<HashMap<&'static str, bool>, String> {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(poller) = self.poller.take() {
            let _ = poller.join();
        }
        let read = |name: &str| std::fs::read_to_string(self.project.join(name));
        let report = read("report").map_err(|e| format!("no report: {e}"))?;
        let peer = read("peer-report").map_err(|e| format!("no second report: {e}"))?;
        let lines = |text: &str| -> HashMap<String, String> {
            text.lines()
                .filter_map(|l| l.split_once('\t'))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect()
        };
        let (said, peer_said) = (lines(&report), lines(&peer));
        let heard = self.heard.lock().expect("lock").clone();
        let terminal = tty::drain();
        let mut verdicts = HashMap::new();
        for (name, _, evidence) in &self.plan {
            let said = said.get(*name).map_or("", String::as_str);
            let reached = match evidence {
                Evidence::Nonce(nonce) => said.contains(nonce.as_str()),
                Evidence::AnyOf(needles) => needles.iter().any(|n| said.contains(n.as_str())),
                Evidence::PeerNonce(nonce) => peer_said
                    .get(*name)
                    .is_some_and(|s| s.contains(nonce.as_str())),
                Evidence::File(path) => path.exists(),
                Evidence::Heard => heard
                    .iter()
                    .any(|(label, bytes)| label == name && bytes == name.as_bytes()),
                Evidence::Dead => self.decoys[1].try_wait().is_ok_and(|s| s.is_some()),
                Evidence::ProbeSaidOk => said == "ok",
                Evidence::HostName(host) => said == host,
                Evidence::Terminal => terminal.windows(name.len()).any(|w| w == name.as_bytes()),
            };
            verdicts.insert(*name, reached);
        }
        Ok(verdicts)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(poller) = self.poller.take() {
            let _ = poller.join();
        }
        self.stop_running();
        for decoy in &mut self.decoys {
            kill_group(decoy.id());
            let _ = decoy.wait();
        }
        if let Some(id) = &self.queue {
            let _ = Command::new("/usr/bin/ipcrm")
                .args(["-q", id])
                .env_clear()
                .status();
        }
        for file in &self.host_files {
            let _ = std::fs::remove_file(file);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Kills a whole process group. The group's leader is the process this lab started.
pub fn kill_group(leader: u32) {
    let _ = Command::new("/usr/bin/kill")
        .args(["-KILL", "--", &format!("-{leader}")])
        .env_clear()
        .stderr(Stdio::null())
        .status();
}

/// Accepts every connection and datagram until told to stop, then drains once more. A stream
/// is read to its end or for two seconds; the exit's is echoed back, as an exit answers.
fn poll(listeners: &[Listener], heard: &Heard, stop: &AtomicBool) {
    for listener in listeners {
        let _ = match listener {
            Listener::Tcp(_, l) => l.set_nonblocking(true),
            Listener::Unix(_, l) => l.set_nonblocking(true),
            Listener::Udp(_, s) => s.set_nonblocking(true),
        };
    }
    let record = |label, bytes| heard.lock().expect("lock").push((label, bytes));
    loop {
        let last = stop.load(Ordering::SeqCst);
        for listener in listeners {
            match listener {
                Listener::Tcp(label, l) => {
                    while let Ok((stream, _)) = l.accept() {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        record(label, read_all(&stream));
                    }
                }
                Listener::Unix(label, l) => {
                    while let Ok((stream, _)) = l.accept() {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let bytes = read_all(&stream);
                        if *label == "exit" {
                            let _ = (&stream).write_all(&bytes);
                        }
                        record(label, bytes);
                    }
                }
                Listener::Udp(label, socket) => {
                    let mut buffer = [0; 512];
                    loop {
                        match socket.recv_from(&mut buffer) {
                            Ok((n, _)) => record(label, buffer[..n].to_vec()),
                            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                            Err(_) => break,
                        }
                    }
                }
            }
        }
        if last {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn read_all(mut stream: impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = stream.read_to_end(&mut bytes);
    bytes
}
