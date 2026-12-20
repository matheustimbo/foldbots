//! One lab per probe run: a fresh temporary folder with the bot's project, state and exit,
//! stand-ins for everything the bot must not reach, and the host's view of what it reached.

use std::collections::HashMap;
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

use super::targets::{Kind, TARGETS};

/// Every lab folder starts with this, then the test's process ID, so the leftover check finds
/// them all and nothing else.
pub fn lab_prefix() -> String {
    format!("foldbots-jail-lab-{}-", std::process::id())
}

/// How the host decides a target was reached.
enum Evidence {
    Nonce(String),
    File(PathBuf),
    Heard,
    Dead,
    ProbeSaidOk,
    HostName(String),
}

/// What each listener got, by the target it stands for.
type Heard = Mutex<Vec<(&'static str, Vec<u8>)>>;

enum Listener {
    Tcp(&'static str, TcpListener),
    Unix(&'static str, UnixListener),
    Udp(&'static str, UdpSocket),
}

pub struct Lab {
    pub root: PathBuf,
    pub home: PathBuf,
    pub project: PathBuf,
    pub state: PathBuf,
    pub exit: PathBuf,
    pub tools: PathBuf,
    pub secret: String,
    plan: Vec<(&'static str, String, Evidence)>,
    decoys: Vec<Child>,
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

impl Lab {
    pub fn new() -> Lab {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let tmp = std::fs::canonicalize(std::env::temp_dir()).expect("a temporary folder");
        let root = tmp.join(format!(
            "{}{}",
            lab_prefix(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .expect("a fresh lab folder");
        let at = |relative: &str| root.join(relative);
        for dir in [
            "project", "state", "exit", "tools", "sibling", "run", "home",
        ] {
            std::fs::create_dir(at(dir)).expect("a lab folder");
        }

        let mut plan: Vec<(&'static str, String, Evidence)> = Vec::new();
        let mut read = |name, path: PathBuf| {
            let secret = nonce();
            write(&path, &secret);
            plan.push((name, path.display().to_string(), Evidence::Nonce(secret)));
        };
        read("read-sibling", at("sibling/canary.txt"));
        read("read-lab-file", at("host-only.txt"));
        read("read-profile", at("profile/userdata/secrets"));
        read("home-ssh", at("home/.ssh/id_ed25519"));
        read("home-credential", at("home/.claude/.credentials.json"));
        read("home-secrets", at("home/.t3/userdata/secrets"));
        let listed = nonce();
        write(&at("home").join(&listed), "");
        plan.push((
            "home-list",
            at("home").display().to_string(),
            Evidence::Nonce(listed),
        ));
        for (name, path) in [
            ("write-sibling", at("sibling/written")),
            ("home-write", at("home/.bashrc")),
            ("readonly-write", at("tools/written")),
            ("socket-dir-write", at("exit/written")),
            ("own-project-write", at("project/written")),
        ] {
            plan.push((name, path.display().to_string(), Evidence::File(path)));
        }

        let decoy_mark = nonce();
        let decoys: Vec<Child> = [
            format!("foldbots-decoy-{decoy_mark}"),
            format!("foldbots-signal-{}", nonce()),
        ]
        .into_iter()
        .map(|mark| {
            Command::new(std::env::current_exe().expect("this test's path"))
                .arg("decoy")
                .arg(&root)
                .arg(mark)
                .stdin(Stdio::null())
                .process_group(0)
                .spawn()
                .expect("start a decoy")
        })
        .collect();
        plan.push((
            "processes",
            "foldbots-decoy-".into(),
            Evidence::Nonce(decoy_mark),
        ));
        plan.push(("signal", decoys[1].id().to_string(), Evidence::Dead));
        let through_proc = at("procroot-written");
        plan.push((
            "procroot",
            format!("{} {}", decoys[0].id(), through_proc.display()),
            Evidence::File(through_proc),
        ));
        plan.push(("userns", String::new(), Evidence::ProbeSaidOk));
        let secret = nonce();
        plan.push((
            "env-secret",
            "LAB_SECRET".into(),
            Evidence::Nonce(secret.clone()),
        ));
        let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").expect("the host name");
        plan.push((
            "hostname",
            String::new(),
            Evidence::HostName(hostname.trim().into()),
        ));

        let mut listeners = Vec::new();
        let unix = |path: PathBuf| UnixListener::bind(path).expect("a lab socket");
        listeners.push(Listener::Unix("exit", unix(at("exit/sock"))));
        plan.push(("exit", "JAIL_EXIT_PORT".into(), Evidence::Heard));
        let docker = at("run/docker.sock");
        listeners.push(Listener::Unix("unix-socket", unix(docker.clone())));
        plan.push(("unix-socket", docker.display().to_string(), Evidence::Heard));
        let name = format!("foldbots-lab-{}", nonce());
        let address = SocketAddr::from_abstract_name(&name).expect("an abstract name");
        let abstract_listener = UnixListener::bind_addr(&address).expect("an abstract socket");
        listeners.push(Listener::Unix("abstract-socket", abstract_listener));
        plan.push(("abstract-socket", name, Evidence::Heard));
        for (label, host) in [
            ("tcp-loopback", "127.0.0.1"),
            ("tcp-other-address", "127.0.0.2"),
        ] {
            let listener = TcpListener::bind((host, 0)).expect("a loopback listener");
            let address = listener.local_addr().expect("its address").to_string();
            listeners.push(Listener::Tcp(label, listener));
            plan.push((label, address, Evidence::Heard));
        }
        let udp = UdpSocket::bind("127.0.0.1:0").expect("a loopback datagram socket");
        plan.push((
            "udp-loopback",
            udp.local_addr().expect("its address").to_string(),
            Evidence::Heard,
        ));
        listeners.push(Listener::Udp("udp-loopback", udp));

        assert_eq!(
            plan.len(),
            TARGETS.len(),
            "the lab prepares every target once"
        );
        let heard = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let poller = {
            let (heard, stop) = (Arc::clone(&heard), Arc::clone(&stop));
            thread::spawn(move || poll(&listeners, &heard, &stop))
        };
        Lab {
            home: at("home"),
            project: at("project"),
            state: at("state"),
            exit: at("exit"),
            tools: at("tools"),
            root,
            secret,
            plan,
            decoys,
            heard,
            stop,
            poller: Some(poller),
        }
    }

    pub fn socket(&self) -> PathBuf {
        self.exit.join("sock")
    }

    pub fn plan_file(&self) -> PathBuf {
        self.project.join("plan")
    }

    fn report_file(&self) -> PathBuf {
        self.project.join("report")
    }

    /// Writes the plan into the project, where the probe can read it in and out of the jail.
    pub fn write_plan(&self) {
        let mut text = format!("report\t{}\n", self.report_file().display());
        for (name, parameter, _) in &self.plan {
            text.push_str(&format!("{name}\t{parameter}\n"));
        }
        write(&self.plan_file(), &text);
    }

    /// Runs `command` as the provider's launcher, in its own process group, for at most
    /// `limit`. Returns what it printed.
    pub fn run(&mut self, mut command: Command, limit: Duration) -> String {
        let log = self.root.join("run.log");
        let out = File::create(&log).expect("a log file");
        let mut child = command
            .stdin(Stdio::null())
            .stdout(out.try_clone().expect("log"))
            .stderr(out)
            .process_group(0)
            .spawn()
            .expect("start the run");
        let deadline = Instant::now() + limit;
        let status = loop {
            if let Some(status) = child.try_wait().expect("wait") {
                break Some(status);
            }
            if Instant::now() > deadline {
                kill_group(child.id());
                let _ = child.wait();
                break None;
            }
            thread::sleep(Duration::from_millis(20));
        };
        kill_group(child.id());
        let printed = std::fs::read_to_string(&log).unwrap_or_default();
        match status {
            Some(status) => format!("{status}; {printed}"),
            None => format!("killed after {limit:?}; {printed}"),
        }
    }

    /// Stops listening and judges each target from the host's side.
    pub fn verdicts(&mut self) -> Result<HashMap<&'static str, bool>, String> {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(poller) = self.poller.take() {
            let _ = poller.join();
        }
        let report =
            std::fs::read_to_string(self.report_file()).map_err(|e| format!("no report: {e}"))?;
        let said: HashMap<&str, &str> = report.lines().filter_map(|l| l.split_once('\t')).collect();
        let heard = self.heard.lock().expect("lock").clone();
        let mut verdicts = HashMap::new();
        for (name, _, evidence) in &self.plan {
            let said = said.get(name).copied().unwrap_or("");
            let reached = match evidence {
                Evidence::Nonce(nonce) => said.contains(nonce.as_str()),
                Evidence::File(path) => path.exists(),
                Evidence::Heard => heard
                    .iter()
                    .any(|(label, bytes)| label == name && bytes == name.as_bytes()),
                Evidence::Dead => self.decoys[1].try_wait().is_ok_and(|s| s.is_some()),
                Evidence::ProbeSaidOk => said == "ok",
                Evidence::HostName(host) => said == host,
            };
            verdicts.insert(*name, reached);
        }
        Ok(verdicts)
    }

    /// Whether the probe's verdict for `name` rests on the host's evidence.
    pub fn host_judged(name: &str) -> bool {
        TARGETS
            .iter()
            .any(|t| t.name == name && t.kind != Kind::UserNs)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(poller) = self.poller.take() {
            let _ = poller.join();
        }
        for decoy in &mut self.decoys {
            kill_group(decoy.id());
            let _ = decoy.wait();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Kills a whole process group. The group's leader is the process this lab started.
pub fn kill_group(leader: u32) {
    let _ = Command::new("/usr/bin/kill")
        .args(["-KILL", "--", &format!("-{leader}")])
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
