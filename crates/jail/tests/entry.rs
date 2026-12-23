//! The entry program on the host, without a jail: what it relays, how many connections it
//! takes, and how it ends.
//!
//! Every child starts with an empty environment, and a failure names what went wrong, never
//! what a process read.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use jail::{MAX_CONNECTIONS, PORT_ENV};

const ENTRY: &str = env!("CARGO_BIN_EXE_jail-entry");

/// A temporary folder with an exit socket, removed with everything in it on drop.
struct Lab {
    root: PathBuf,
    entries: Vec<Child>,
}

impl Lab {
    fn new() -> Lab {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let tmp = std::fs::canonicalize(std::env::temp_dir()).expect("a temporary folder");
        let root = tmp.join(format!(
            "jail-entry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).expect("a fresh folder");
        Lab {
            root,
            entries: Vec::new(),
        }
    }

    fn socket(&self) -> PathBuf {
        self.root.join("sock")
    }

    /// Starts the entry with a shell script as the provider. The script gets the port file as
    /// `$1` and the entry's standard input.
    fn start(&mut self, script: &str) -> usize {
        self.start_as(Command::new(ENTRY), script)
    }

    /// The same, with `entry` as the command that becomes the entry.
    fn start_as(&mut self, mut entry: Command, script: &str) -> usize {
        let child = entry
            .arg(self.socket())
            .arg("0")
            .args(["/bin/sh", "-c", script, "provider"])
            .arg(self.root.join("port"))
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .expect("start the entry");
        self.entries.push(child);
        self.entries.len() - 1
    }

    /// The port the provider was told, once it has written it.
    fn port(&self) -> u16 {
        let file = self.root.join("port");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(text) = std::fs::read_to_string(&file)
                && let Ok(port) = text.trim().parse()
            {
                return port;
            }
            assert!(
                Instant::now() < deadline,
                "the provider never wrote its port"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn entry(&mut self, index: usize) -> &mut Child {
        &mut self.entries[index]
    }

    /// Waits for the entry to exit and returns its code.
    fn exit_code(&mut self, index: usize, within: Duration) -> i32 {
        let deadline = Instant::now() + within;
        loop {
            if let Some(status) = self.entry(index).try_wait().expect("wait") {
                return status.code().expect("the entry exits, not killed");
            }
            assert!(
                Instant::now() < deadline,
                "the entry did not end within {within:?}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        for child in &mut self.entries {
            let group = format!("-{}", child.id());
            let _ = Command::new("/usr/bin/kill")
                .args(["-KILL", "--", &group])
                .env_clear()
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The host side of the exit: echoes every connection and counts those open at once.
struct Echo {
    open: Arc<Mutex<usize>>,
    accepted: Arc<AtomicUsize>,
}

fn echo(socket: &Path) -> Echo {
    let listener = UnixListener::bind(socket).expect("bind the exit socket");
    let open = Arc::new(Mutex::new(0));
    let accepted = Arc::new(AtomicUsize::new(0));
    let (open_in, accepted_in) = (Arc::clone(&open), Arc::clone(&accepted));
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            accepted_in.fetch_add(1, Ordering::SeqCst);
            *open_in.lock().expect("lock") += 1;
            let open = Arc::clone(&open_in);
            thread::spawn(move || {
                let mut writer = stream.try_clone().expect("clone");
                let _ = std::io::copy(&mut stream, &mut writer);
                *open.lock().expect("lock") -= 1;
            });
        }
    });
    Echo { open, accepted }
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to the entry");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    stream
}

const WAIT_FOR_STDIN: &str = r#"echo "$JAIL_EXIT_PORT" > "$1"; read _; exit 7"#;

#[test]
fn bytes_pass_both_ways_unchanged() {
    let mut lab = Lab::new();
    let _echo = echo(&lab.socket());
    lab.start(WAIT_FOR_STDIN);
    let mut bot = connect(lab.port());
    // Not HTTP: a request line, a header end, a NUL and bytes that are not UTF-8.
    let sent: Vec<u8> = b"GET /x HTTP/1.1\r\n\r\n\0\xff\xfe"
        .iter()
        .copied()
        .chain((0..=255).cycle().take(300_000))
        .collect();
    let writer = {
        let mut bot = bot.try_clone().expect("clone");
        let sent = sent.clone();
        thread::spawn(move || {
            bot.write_all(&sent).expect("send");
            bot.shutdown(std::net::Shutdown::Write).expect("half close");
        })
    };
    let mut back = Vec::new();
    bot.read_to_end(&mut back)
        .expect("read the echo to its end");
    writer.join().expect("writer");
    assert!(back == sent, "the relay changed the bytes");
}

#[test]
fn an_exit_that_answers_and_hangs_up_ends_the_bots_read() {
    let mut lab = Lab::new();
    let listener = UnixListener::bind(lab.socket()).expect("bind the exit socket");
    thread::spawn(move || {
        let (mut exit, _) = listener.accept().expect("accept");
        let mut request = [0; 5];
        exit.read_exact(&mut request).expect("request");
        exit.write_all(b"answer").expect("answer");
    });
    lab.start(WAIT_FOR_STDIN);
    let mut bot = connect(lab.port());
    // The bot keeps its own side open, as an HTTP client waiting for the answer's end does.
    bot.write_all(b"asked").expect("send");
    let mut answer = Vec::new();
    bot.read_to_end(&mut answer).expect("the answer ends");
    assert_eq!(answer, b"answer");
}

#[test]
fn the_provider_learns_the_port_from_its_environment() {
    let mut lab = Lab::new();
    let _echo = echo(&lab.socket());
    lab.start(r#"echo "$JAIL_EXIT_PORT" > "$1"; read _"#);
    let port = lab.port();
    assert_ne!(port, 0);
    assert_eq!(PORT_ENV, "JAIL_EXIT_PORT");
    connect(port);
}

#[test]
fn the_entry_exits_with_the_providers_code() {
    let mut lab = Lab::new();
    let _echo = echo(&lab.socket());
    let entry = lab.start(WAIT_FOR_STDIN);
    lab.port();
    drop(lab.entry(entry).stdin.take());
    assert_eq!(lab.exit_code(entry, Duration::from_secs(10)), 7);
}

#[test]
fn a_provider_killed_by_a_signal_gives_128_plus_the_signal() {
    let mut lab = Lab::new();
    let entry = lab.start(r#"echo "$JAIL_EXIT_PORT" > "$1"; kill -TERM $$"#);
    assert_eq!(lab.exit_code(entry, Duration::from_secs(10)), 128 + 15);
}

#[test]
fn the_entry_ends_with_the_provider_even_with_connections_open() {
    let mut lab = Lab::new();
    let _echo = echo(&lab.socket());
    let entry = lab.start(WAIT_FOR_STDIN);
    let mut bot = connect(lab.port());
    bot.write_all(b"held open").expect("send");
    let mut echoed = [0; 9];
    bot.read_exact(&mut echoed).expect("echo");
    drop(lab.entry(entry).stdin.take());
    assert_eq!(lab.exit_code(entry, Duration::from_secs(2)), 7);
    drop(bot);
}

#[test]
fn at_most_max_connections_are_relayed_at_once() {
    let mut lab = Lab::new();
    let echo = echo(&lab.socket());
    lab.start(WAIT_FOR_STDIN);
    let port = lab.port();
    let mut bots: Vec<TcpStream> = (0..MAX_CONNECTIONS + 4).map(|_| connect(port)).collect();
    let settled = |want: usize| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while echo.accepted.load(Ordering::SeqCst) < want && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(300));
        echo.accepted.load(Ordering::SeqCst)
    };
    assert_eq!(settled(MAX_CONNECTIONS), MAX_CONNECTIONS);
    assert_eq!(*echo.open.lock().expect("lock"), MAX_CONNECTIONS);
    // One relayed connection ends both ways, and one waiting connection takes its slot.
    let first = bots.remove(0);
    first.shutdown(std::net::Shutdown::Both).expect("close");
    drop(first);
    assert_eq!(settled(MAX_CONNECTIONS + 1), MAX_CONNECTIONS + 1);
}

#[test]
fn a_missing_socket_closes_the_connection_and_the_entry_keeps_serving() {
    let mut lab = Lab::new();
    lab.start(WAIT_FOR_STDIN);
    let port = lab.port();
    let mut bot = connect(port);
    let mut rest = Vec::new();
    assert_eq!(bot.read_to_end(&mut rest).expect("closed, not reset"), 0);
    let _echo = echo(&lab.socket());
    let mut bot = connect(port);
    bot.write_all(b"ok").expect("send");
    let mut back = [0; 2];
    bot.read_exact(&mut back).expect("echo");
    assert_eq!(&back, b"ok");
}

#[test]
fn bad_arguments_fail_with_125_before_any_provider_runs() {
    for args in [
        &["/nowhere/sock", "8444"][..],
        &["/nowhere/sock", "x", "/bin/true"],
    ] {
        let status = Command::new(env!("CARGO_BIN_EXE_jail-entry"))
            .args(args)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .expect("run the entry");
        assert_eq!(status.status.code(), Some(125), "{args:?}");
        let message = BufReader::new(&status.stderr[..]).lines().next();
        assert!(message.is_some_and(|line| line.is_ok_and(|l| l.starts_with("jail-entry: "))));
    }
}

#[test]
fn a_provider_that_cannot_start_fails_with_125() {
    let status = Command::new(env!("CARGO_BIN_EXE_jail-entry"))
        .args(["/nowhere/sock", "0", "/nowhere/provider"])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run the entry");
    assert_eq!(status.code(), Some(125));
}

/// Waits for a file the provider writes last, and returns what it holds.
fn written(path: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(text) = std::fs::read_to_string(path)
            && text.ends_with("end\n")
        {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "the provider never wrote {path:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_descriptor_the_launcher_left_open_does_not_reach_the_provider() {
    let mut lab = Lab::new();
    let secret = lab.root.join("host-secret");
    std::fs::write(&secret, "held by the launcher").expect("a host file");
    let file = std::fs::File::open(&secret).expect("open it");
    rustix::io::fcntl_setfd(&file, rustix::io::FdFlags::empty()).expect("not close-on-exec");
    let fd = std::os::fd::AsRawFd::as_raw_fd(&file);
    let seen = lab.root.join("seen");
    lab.start(&format!(
        r#"echo "$JAIL_EXIT_PORT" > "$1"; {{ cat /proc/self/fd/{fd}; echo end; }} > {} 2>&1"#,
        seen.display()
    ));
    drop(file);
    let text = written(&seen);
    assert!(
        !text.contains("held by the launcher"),
        "the provider read the file the launcher left open"
    );
}

#[test]
fn the_provider_cannot_read_the_entrys_memory_or_environment() {
    let mut lab = Lab::new();
    let seen = lab.root.join("seen");
    let child = Command::new(env!("CARGO_BIN_EXE_jail-entry"))
        .arg(lab.socket())
        .arg("0")
        .args(["/bin/sh", "-c"])
        .arg(format!(
            r#"{{ cat /proc/$PPID/environ; echo; echo end; }} > {} 2>&1"#,
            seen.display()
        ))
        .env_clear()
        .env("ENTRY_MARK", "the entry's own variable")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("start the entry");
    lab.entries.push(child);
    let text = written(&seen);
    assert!(
        !text.contains("the entry's own variable"),
        "the provider read the entry's environment"
    );
}

#[test]
fn a_terminal_on_stdio_stops_the_entry_before_the_provider_runs() {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    let lab = Lab::new();
    let marker = lab.root.join("provider-ran");
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pseudo-terminal");
    grantpt(&master).expect("grantpt");
    unlockpt(&master).expect("unlockpt");
    let name = ptsname(&master, Vec::new()).expect("its name");
    let terminal = std::fs::OpenOptions::new()
        .write(true)
        .open(std::ffi::OsStr::from_bytes(name.as_bytes()))
        .expect("open the terminal");
    let status = Command::new(env!("CARGO_BIN_EXE_jail-entry"))
        .arg(lab.socket())
        .arg("0")
        .args(["/usr/bin/touch"])
        .arg(&marker)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(terminal)
        .stderr(Stdio::null())
        .status()
        .expect("run the entry");
    assert_eq!(status.code(), Some(125));
    assert!(
        !marker.exists(),
        "the provider ran with a terminal on its output"
    );
}

#[test]
fn the_entry_adopts_and_reaps_what_the_provider_leaves_behind() {
    let mut lab = Lab::new();
    let orphan = lab.root.join("orphan");
    // The provider's child starts a grandchild and exits at once, so the grandchild is orphaned
    // while the provider waits on its stdin. The entry adopts it, as the jail's first process
    // does, and reaps it when it ends.
    let entry = lab.start(&format!(
        r#"echo "$JAIL_EXIT_PORT" > "$1"; sh -c 'sh -c "echo \$\$ > {}; sleep 0.5" & exit'; read _; exit 7"#,
        orphan.display()
    ));
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&orphan)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            break pid;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let entry_pid = lab.entry(entry).id().to_string();
    thread::sleep(Duration::from_millis(150));
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).expect("still alive");
    let parent = status
        .lines()
        .find_map(|l| l.strip_prefix("PPid:"))
        .map(str::trim);
    assert_eq!(
        parent,
        Some(entry_pid.as_str()),
        "the entry did not adopt the orphan"
    );
    thread::sleep(Duration::from_millis(800));
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let state = stat
        .rsplit(") ")
        .next()
        .and_then(|rest| rest.split(' ').next());
    assert_ne!(state, Some("Z"), "the entry left the orphan a zombie");
    drop(lab.entry(entry).stdin.take());
    assert_eq!(lab.exit_code(entry, Duration::from_secs(10)), 7);
}

/// The entry sets the limit itself, whatever starts it: nothing but the entry does here. One whose
/// hard limit is 0 already keeps it and goes on.
#[test]
fn the_provider_starts_with_the_core_limit_lowered() {
    for (given, core) in [("2:3", "1 1"), ("0:0", "0 0")] {
        let mut lab = Lab::new();
        let _echo = echo(&lab.socket());
        let mut entry = Command::new("/usr/bin/prlimit");
        entry.arg(format!("--core={given}")).arg(ENTRY);
        let script = r#"grep '^Max core' /proc/self/limits | tr -s ' ' >"$1.limit""#;
        let index = lab.start_as(entry, script);
        assert_eq!(lab.exit_code(index, Duration::from_secs(10)), 0, "{given}");
        let seen = std::fs::read_to_string(lab.root.join("port.limit")).expect("a limit");
        assert_eq!(seen.trim(), format!("Max core file size {core} bytes"));
    }
}
