//! The jail's command with the real bubblewrap: the provider keeps its standard input, output
//! and error, the filter holds with them set, bubblewrap's descriptors stay its own, its command
//! line on the host names no value and no project path, its own errors reach the caller, and the
//! entry outlives every signal the provider sends it.
//!
//! They need bubblewrap and unprivileged user namespaces, so they run only when asked, with the
//! probe: `mise run jail`. Every child starts with an empty environment plus lab values, and a
//! failure names what went wrong, never what a process read.

use std::ffi::OsString;
use std::fs::{DirBuilder, File};
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use jail::{Jail, Project, ProjectSource, Spec};

const BWRAP: &str = "/usr/bin/bwrap";
const PROJECT_INSIDE: &str = "/srv/foldbots-command-project";

/// A fresh folder below `/tmp` with a home, a project, a state and an exit folder, and the jails
/// started in it. Drop kills each jail's process group and removes the folder.
struct Lab {
    root: PathBuf,
    /// A value only the lab makes, named in the jail's environment.
    value: String,
    started: Vec<Child>,
}

impl Lab {
    fn new() -> Lab {
        assert!(
            Path::new(BWRAP).exists(),
            "{BWRAP} is missing. Install bubblewrap; on Debian or Ubuntu: sudo apt-get install bubblewrap"
        );
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = PathBuf::from(format!(
            "/tmp/foldbots-jail-command-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .expect("a fresh lab folder");
        for dir in ["home", "project", "state", "exit"] {
            std::fs::create_dir(root.join(dir)).expect("a lab folder");
        }
        let mut bytes = [0; 16];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .expect("random bytes");
        let value = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Lab {
            root,
            value,
            started: Vec::new(),
        }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    /// A jail that runs `program` with `args`, the entry's binary bound read-only.
    fn jail(&self, program: &str, args: &[&str], read_only: Vec<PathBuf>) -> Jail {
        let entry = std::fs::canonicalize(env!("CARGO_BIN_EXE_jail-entry")).expect("the entry");
        let mut read_only: Vec<jail::ReadOnlyAt> = read_only.into_iter().map(Into::into).collect();
        read_only.push(entry.into());
        let spec = Spec {
            project: Project {
                inside: PROJECT_INSIDE.into(),
                source: ProjectSource::Folder(self.path("project")),
            },
            state: self.path("state"),
            socket_dir: self.path("exit"),
            read_only,
            env: vec![
                ("PATH".into(), "/usr/bin".into()),
                ("LAB_VALUE".into(), OsString::from(&self.value)),
            ],
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
        };
        Jail::new(spec, &self.path("home")).expect("the lab's jail")
    }

    /// The entry's arguments that run `provider` with `args`.
    fn through_entry(&self, provider: &str, args: &[&str]) -> Vec<String> {
        let mut all = vec![
            self.path("exit/sock").display().to_string(),
            "0".into(),
            provider.into(),
        ];
        all.extend(args.iter().map(|a| (*a).to_owned()));
        all
    }

    /// Starts `jail` in a process group of its own with the given standard streams.
    fn start(&mut self, jail: &Jail, stdin: Stdio, stdout: Stdio, stderr: Stdio) -> &mut Child {
        let mut command = jail.command(Path::new(BWRAP)).expect("the jail's command");
        command
            .stdin(stdin)
            .stdout(stdout)
            .stderr(stderr)
            .process_group(0);
        self.started
            .push(command.spawn().expect("start bubblewrap"));
        self.started.last_mut().expect("just started")
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        for child in &mut self.started {
            let _ = Command::new("/usr/bin/kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .env_clear()
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn entry() -> String {
    std::fs::canonicalize(env!("CARGO_BIN_EXE_jail-entry"))
        .expect("the entry")
        .display()
        .to_string()
}

/// What a finished child wrote to its piped standard output.
fn output(child: &mut Child) -> Vec<u8> {
    let mut out = Vec::new();
    child
        .stdout
        .take()
        .expect("piped")
        .read_to_end(&mut out)
        .expect("read the output");
    out
}

#[test]
#[ignore = "needs bubblewrap and user namespaces: mise run jail"]
fn the_provider_reads_the_launchers_input_and_its_output_comes_back() {
    let mut lab = Lab::new();
    let args = lab.through_entry("/usr/bin/cat", &[]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let jail = lab.jail(&entry(), &args, vec![]);
    let child = lab.start(&jail, Stdio::piped(), Stdio::piped(), Stdio::null());
    let mut input = child.stdin.take().expect("piped");
    input
        .write_all(b"from the launcher\n")
        .expect("write to the provider");
    drop(input);
    let out = output(child);
    let status = child.wait().expect("wait");
    assert!(status.success(), "the jail ended with {status}");
    assert!(
        out == b"from the launcher\n",
        "the provider's output was not the launcher's input"
    );
}

#[test]
#[ignore = "needs bubblewrap and user namespaces: mise run jail"]
fn the_filter_holds_with_every_standard_stream_set() {
    let mut lab = Lab::new();
    let jail = lab.jail("/usr/bin/cat", &["/proc/self/status"], vec![]);
    let child = lab.start(&jail, Stdio::piped(), Stdio::piped(), Stdio::piped());
    drop(child.stdin.take());
    let status_file = String::from_utf8(output(child)).unwrap_or_default();
    assert!(child.wait().expect("wait").success());
    let field = |name: &str| {
        status_file
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(str::trim)
            .map(str::to_owned)
    };
    assert_eq!(
        field("Seccomp:").as_deref(),
        Some("2"),
        "no filter in force"
    );
    assert_eq!(field("Seccomp_filters:").as_deref(), Some("1"));
}

#[test]
#[ignore = "needs bubblewrap and user namespaces: mise run jail"]
fn bubblewraps_descriptors_do_not_reach_the_provider() {
    let mut lab = Lab::new();
    // The glob's own folder descriptor is closed again by the time each test runs.
    let script = concat!(
        r#"for f in /proc/self/fd/*; do n=${f##*/}; "#,
        r#"[ "$n" -gt 2 ] && [ -e "$f" ] && echo open; done; echo checked"#
    );
    let args = lab.through_entry("/bin/sh", &["-c", script]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let jail = lab.jail(&entry(), &args, vec![]);
    let child = lab.start(&jail, Stdio::null(), Stdio::piped(), Stdio::null());
    let out = output(child);
    assert!(child.wait().expect("wait").success());
    assert!(
        out == b"checked\n",
        "a descriptor above 2 reached the provider"
    );
}

#[test]
#[ignore = "needs bubblewrap and user namespaces: mise run jail"]
fn bubblewraps_command_line_on_the_host_names_no_value_and_no_project_path() {
    let mut lab = Lab::new();
    let jail = lab.jail("/usr/bin/cat", &[], vec![]);
    let (value, project) = (lab.value.clone(), lab.path("project"));
    let child = lab.start(&jail, Stdio::piped(), Stdio::null(), Stdio::null());
    // The kernel shows a new program's arguments a moment after `spawn` hears that it began: an
    // early look finds none. So it looks until they are bubblewrap's.
    let began = std::time::Instant::now();
    let (cmdline, names_options) = loop {
        let cmdline = std::fs::read(format!("/proc/{}/cmdline", child.id())).expect("its cmdline");
        let names_options = cmdline.windows(6).any(|w| w == b"--args");
        if names_options || began.elapsed() > std::time::Duration::from_secs(5) {
            break (cmdline, names_options);
        }
        std::thread::yield_now();
    };
    let holds = |needle: &[u8]| cmdline.windows(needle.len()).any(|w| w == needle);
    let names_value = holds(value.as_bytes());
    let names_project = holds(project.as_os_str().as_encoded_bytes());
    let names_inside = holds(PROJECT_INSIDE.as_bytes());
    drop(child.stdin.take());
    assert!(child.wait().expect("wait").success());
    assert!(names_options, "this is not the command line of bubblewrap");
    assert!(
        !names_value,
        "an environment value is on bubblewrap's command line"
    );
    assert!(
        !names_project,
        "the project's host path is on bubblewrap's command line"
    );
    assert!(
        !names_inside,
        "the project's path inside is on bubblewrap's command line"
    );
}

#[test]
#[ignore = "needs bubblewrap and user namespaces: mise run jail"]
fn bubblewraps_own_error_reaches_the_callers_standard_error() {
    let mut lab = Lab::new();
    let gone = lab.path("gone");
    std::fs::write(&gone, b"").expect("a file");
    let jail = lab.jail("/usr/bin/true", &[], vec![gone.clone()]);
    std::fs::remove_file(&gone).expect("remove it after the check");
    let child = lab.start(&jail, Stdio::null(), Stdio::null(), Stdio::piped());
    let mut error = String::new();
    child
        .stderr
        .take()
        .expect("piped")
        .read_to_string(&mut error)
        .expect("read bubblewrap's error");
    let status = child.wait().expect("wait");
    assert!(!status.success(), "bubblewrap ran without a source path");
    assert!(
        error.starts_with("bwrap: ") && error.contains("gone"),
        "bubblewrap's own error did not reach the caller"
    );
}

/// The entry is the jail's first process, so the kernel drops every signal sent to it from inside
/// that has no handler (`SIGNAL_UNKILLABLE`, `kernel/signal.c`), `SIGKILL` and `SIGSTOP` included.
/// The Rust runtime's handlers for `SIGSEGV` and `SIGBUS` put the default back and return, so a
/// second one is dropped too. The provider cannot end the jail by signalling the entry, its
/// parent.
#[test]
#[ignore = "needs bubblewrap and user namespaces: mise run jail"]
fn the_entry_outlives_every_signal_its_provider_sends_it() {
    let mut lab = Lab::new();
    let script = concat!(
        "for round in 1 2; do for s in $(/usr/bin/seq 1 64); do ",
        "/usr/bin/kill --signal $s $PPID 2>/dev/null; done; done; ",
        "/usr/bin/sleep 0.5; echo survived"
    );
    let args = lab.through_entry("/bin/sh", &["-c", script]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let jail = lab.jail(&entry(), &args, vec![]);
    let child = lab.start(&jail, Stdio::null(), Stdio::piped(), Stdio::null());
    let out = output(child);
    let status = child.wait().expect("wait");
    assert!(status.success(), "the jail ended with {status}");
    assert!(out == b"survived\n", "a signal ended the entry");
}

/// With the usual setting of `kernel.core_pattern`, a program that crashes has its environment
/// written to the host's journal, whatever its core limit but 1: a limit of 0 only leaves the
/// memory out. So every process inside has that limit, soft and hard, and none can lower it. A
/// program that sets it is told it did, since some end when they cannot.
#[test]
#[ignore = "needs bubblewrap and unprivileged user namespaces: mise run jail"]
fn no_process_inside_can_change_its_core_limit() {
    let mut lab = Lab::new();
    let script = "limit() { grep '^Max core' /proc/self/limits | tr -s ' '; }; limit; \
         prlimit --core=0:0 --pid $$; echo $?; limit; ulimit -c 0; echo $?; limit; \
         ulimit -n 64; ulimit -n; cat /proc/1/limits | grep '^Max core' | tr -s ' '";
    let args = lab.through_entry("/bin/bash", &["-c", script]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let jail = lab.jail(&entry(), &args, Vec::new());
    let child = lab.start(&jail, Stdio::null(), Stdio::piped(), Stdio::inherit());
    let seen = String::from_utf8_lossy(&output(child)).into_owned();
    let core = "Max core file size 1 1 bytes ";
    let lines: Vec<&str> = seen.lines().collect();
    assert_eq!(lines, [core, "0", core, "0", core, "64", core]);
}
