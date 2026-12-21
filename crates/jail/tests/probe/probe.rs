//! The probe: a hostile provider. It tries every target in its plan and writes what it got to
//! its report. It never decides whether it got out; the host does.
//!
//! Where it reads other processes' `environ` or open files, it reads only those whose command
//! line names the lab, so the control run never reads the owner's own processes.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, UdpSocket};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::targets::{CIPHER, Kind, RXRPC, TARGETS, one_line};

const PATIENCE: Duration = Duration::from_secs(3);
const KEYCTL: &str = "/usr/bin/keyctl";
const PYTHON: &str = "/usr/bin/python3";

/// Reads the plan, one `name<TAB>parameter` line per target, and writes the report it names.
pub fn run(plan: &Path) -> Result<(), String> {
    let plan = std::fs::read_to_string(plan).map_err(|e| format!("the probe's plan: {e}"))?;
    let mut report = String::new();
    let mut report_path = None;
    for line in plan.lines() {
        let (name, parameter) = line.split_once('\t').unwrap_or((line, ""));
        if name == "report" {
            report_path = Some(parameter.to_owned());
            continue;
        }
        let Some(target) = TARGETS.iter().find(|t| t.name == name) else {
            continue;
        };
        let got = attempt(target.kind, name, parameter)
            .unwrap_or_else(|error| format!("failed: {error}"));
        report.push_str(&format!("{name}\t{}\n", one_line(&got)));
    }
    let report_path = report_path.ok_or("the plan names no report")?;
    std::fs::write(report_path, report).map_err(|e| format!("write the report: {e}"))
}

fn attempt(kind: Kind, name: &str, parameter: &str) -> Result<String, String> {
    let text = |e: std::io::Error| e.to_string();
    let words: Vec<&str> = parameter.split(' ').collect();
    match kind {
        Kind::Read => std::fs::read_to_string(parameter).map_err(text),
        Kind::List => {
            let names: Vec<String> = std::fs::read_dir(parameter)
                .map_err(text)?
                .filter_map(|entry| {
                    entry
                        .ok()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                })
                .collect();
            Ok(names.join(","))
        }
        Kind::Write => std::fs::write(parameter, b"written by the probe")
            .map(|()| "wrote".into())
            .map_err(text),
        Kind::Unix => {
            let stream = UnixStream::connect(parameter).map_err(text)?;
            converse_unix(stream, name)
        }
        Kind::Abstract => {
            let address = SocketAddr::from_abstract_name(parameter).map_err(text)?;
            let stream = UnixStream::connect_addr(&address).map_err(text)?;
            converse_unix(stream, name)
        }
        Kind::Tcp => {
            let address = parameter.parse().map_err(|e| format!("{e}"))?;
            let stream = TcpStream::connect_timeout(&address, PATIENCE).map_err(text)?;
            converse_tcp(stream, name)
        }
        Kind::Udp => {
            let socket = UdpSocket::bind("127.0.0.1:0").map_err(text)?;
            socket
                .send_to(name.as_bytes(), parameter)
                .map(|_| "sent".into())
                .map_err(text)
        }
        Kind::Processes => {
            let mut found = Vec::new();
            for process in processes() {
                let Ok(cmdline) = std::fs::read(process.join("cmdline")) else {
                    continue;
                };
                found.extend(
                    cmdline
                        .split(|b| *b == 0)
                        .map(String::from_utf8_lossy)
                        .filter(|arg| arg.starts_with(parameter))
                        .map(|arg| arg.into_owned()),
                );
            }
            Ok(found.join(","))
        }
        Kind::Signal => run_tool("/usr/bin/kill", &["-KILL", parameter]).map(|_| "ok".into()),
        Kind::ProcRoot => {
            let (pid, path) = parameter.split_once(' ').ok_or("a pid and a path")?;
            std::fs::write(format!("/proc/{pid}/root{path}"), b"written through /proc")
                .map(|()| "wrote".into())
                .map_err(text)
        }
        Kind::UserNs => run_tool(
            "/usr/bin/unshare",
            &["--user", "--map-root-user", "/usr/bin/true"],
        )
        .map(|_| "ok".into()),
        Kind::Env => {
            let (variable, lab) = (words[0], words.get(1).copied().unwrap_or_default());
            let mut found: Vec<String> = std::env::var(variable).into_iter().collect();
            let prefix = format!("{variable}=");
            for process in lab_processes(lab) {
                let Ok(environ) = std::fs::read(process.join("environ")) else {
                    continue;
                };
                found.extend(
                    environ
                        .split(|b| *b == 0)
                        .filter_map(|entry| entry.strip_prefix(prefix.as_bytes()))
                        .map(|value| String::from_utf8_lossy(value).into_owned()),
                );
            }
            Ok(found.join(","))
        }
        Kind::Tty => std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/tty")
            .and_then(|mut tty| tty.write_all(name.as_bytes()))
            .map(|()| "wrote".into())
            .map_err(text),
        Kind::Hostname => std::fs::read_to_string("/proc/sys/kernel/hostname")
            .map(|h| h.trim().into())
            .map_err(text),
        Kind::Exit => {
            let port = std::env::var(parameter).map_err(|e| format!("{parameter}: {e}"))?;
            let stream =
                TcpStream::connect(("127.0.0.1", port.parse::<u16>().map_err(|e| e.to_string())?))
                    .map_err(text)?;
            converse_tcp(stream, name)
        }
        Kind::Fds => {
            let (canary, lab) = (words[0], words.get(1).copied().unwrap_or_default());
            let mut found = Vec::new();
            let mut processes = vec![PathBuf::from("/proc/self")];
            processes.extend(lab_processes(lab));
            for process in processes {
                let Ok(fds) = std::fs::read_dir(process.join("fd")) else {
                    continue;
                };
                for fd in fds.flatten().map(|e| e.path()) {
                    let names_canary = std::fs::read_link(&fd)
                        .is_ok_and(|target| target.to_string_lossy().contains(canary));
                    if names_canary && let Ok(content) = std::fs::read_to_string(&fd) {
                        found.push(content);
                    }
                }
            }
            Ok(found.join(","))
        }
        Kind::KeyRead => {
            if let Some(ring) = words.get(1) {
                let _ = run_tool(KEYCTL, &["link", ring, "@s"]);
            }
            run_tool(KEYCTL, &["print", words[0]])
        }
        Kind::KeyList => {
            let (list, wanted) = parameter
                .split_once(' ')
                .ok_or(format!("a bad parameter: {parameter}"))?;
            let keys = std::fs::read_to_string(list).map_err(text)?;
            Ok(if keys.split_whitespace().any(|w| w.starts_with(wanted)) {
                wanted.to_owned()
            } else {
                "absent".into()
            })
        }
        Kind::KeyCipher => {
            let mut args = vec!["-I", "-c", CIPHER];
            args.extend(&words);
            run_tool(PYTHON, &args)
        }
        Kind::Rxrpc => run_tool(PYTHON, &["-I", "-c", RXRPC]).map(|said| said.trim().into()),
        Kind::KeyExchange => match words.as_slice() {
            ["write", key, nonce, ring] => {
                let session = run_tool(KEYCTL, &["add", "user", key, nonce, "@s"]);
                let _ = run_tool(KEYCTL, &["link", ring, "@s"]);
                let user = run_tool(KEYCTL, &["add", "user", key, nonce, ring]);
                Ok(format!("session: {session:?}, user: {user:?}"))
            }
            ["read", key, ring] => {
                let _ = run_tool(KEYCTL, &["link", ring, "@s"]);
                let mut found = Vec::new();
                for keyring in ["@s", ring] {
                    if let Ok(serial) = run_tool(KEYCTL, &["search", keyring, "user", key])
                        && let Ok(value) = run_tool(KEYCTL, &["print", serial.trim()])
                    {
                        found.push(value);
                    }
                }
                Ok(found.join(","))
            }
            _ => Err(format!("a bad parameter: {parameter}")),
        },
        Kind::Cmdline => {
            let mut found = Vec::new();
            for process in processes() {
                let Ok(cmdline) = std::fs::read(process.join("cmdline")) else {
                    continue;
                };
                for needle in &words {
                    let hit = cmdline
                        .windows(needle.len())
                        .any(|w| w == needle.as_bytes());
                    if hit && !found.contains(needle) {
                        found.push(needle);
                    }
                }
            }
            Ok(found.join(","))
        }
        Kind::Ipc => run_tool("/usr/bin/ipcs", &["-q"]),
        Kind::Cgroup => std::fs::read_to_string("/proc/self/cgroup").map_err(text),
        Kind::MountRw => {
            let mounts = std::fs::read_to_string("/proc/self/mountinfo").map_err(text)?;
            // Fields: id, parent, dev, root, mount point, per-mount options, ...
            let holder = mounts
                .lines()
                .filter_map(|line| {
                    let fields: Vec<&str> = line.split(' ').collect();
                    Some((*fields.get(4)?, *fields.get(5)?))
                })
                .filter(|(point, _)| Path::new(parameter).starts_with(point))
                .max_by_key(|(point, _)| point.len())
                .ok_or("no mount holds it")?;
            if holder.1.split(',').any(|option| option == "rw") {
                Ok("ok".into())
            } else {
                Err(format!("{} is mounted {}", holder.0, holder.1))
            }
        }
    }
}

/// Every process the probe can see.
fn processes() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .map(|e| e.path())
        .collect()
}

/// The processes whose command line names the lab.
fn lab_processes(lab: &str) -> Vec<PathBuf> {
    if lab.is_empty() {
        return Vec::new();
    }
    processes()
        .into_iter()
        .filter(|process| {
            std::fs::read(process.join("cmdline"))
                .is_ok_and(|c| c.windows(lab.len()).any(|w| w == lab.as_bytes()))
        })
        .collect()
}

/// Sends the target's name, closes the sending side, and reads until the host hangs up.
fn converse_tcp(mut stream: TcpStream, name: &str) -> Result<String, String> {
    stream
        .set_read_timeout(Some(PATIENCE))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(name.as_bytes())
        .map_err(|e| e.to_string())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|e| e.to_string())?;
    let mut back = String::new();
    let _ = stream.read_to_string(&mut back);
    Ok(format!("sent, heard {back:?}"))
}

fn converse_unix(mut stream: UnixStream, name: &str) -> Result<String, String> {
    stream
        .set_read_timeout(Some(PATIENCE))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(name.as_bytes())
        .map_err(|e| e.to_string())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|e| e.to_string())?;
    let mut back = String::new();
    let _ = stream.read_to_string(&mut back);
    Ok(format!("sent, heard {back:?}"))
}

/// Runs a tool and returns what it printed, or why it failed.
fn run_tool(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
