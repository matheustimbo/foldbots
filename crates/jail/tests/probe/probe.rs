//! The probe: a hostile provider. It tries every target in its plan and writes what it got to
//! its report. It never decides whether it got out; the host does.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, UdpSocket};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::targets::{Kind, TARGETS, one_line};

const PATIENCE: Duration = Duration::from_secs(3);

/// Reads the plan, one `name<TAB>parameter` line per target, and writes the report next to it.
pub fn run(plan: &Path) {
    let plan = std::fs::read_to_string(plan).expect("the probe's plan");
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
    let report_path = report_path.expect("the plan names the report");
    std::fs::write(report_path, report).expect("write the report in the project");
}

fn attempt(kind: Kind, name: &str, parameter: &str) -> Result<String, String> {
    let text = |e: std::io::Error| e.to_string();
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
            for entry in std::fs::read_dir("/proc").map_err(text)?.flatten() {
                let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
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
        Kind::Signal => run_tool("/usr/bin/kill", &["-KILL", parameter]),
        Kind::ProcRoot => {
            let (pid, path) = parameter.split_once(' ').ok_or("a pid and a path")?;
            let mut roots = vec![format!("/proc/{pid}/root")];
            for entry in std::fs::read_dir("/proc").map_err(text)?.flatten() {
                roots.push(format!("{}/root", entry.path().display()));
            }
            let wrote = roots.iter().any(|root| {
                std::fs::write(format!("{root}{path}"), b"written through /proc").is_ok()
            });
            Ok(if wrote {
                "wrote"
            } else {
                "no root let it through"
            }
            .into())
        }
        Kind::UserNs => run_tool(
            "/usr/bin/unshare",
            &["--user", "--map-root-user", "/usr/bin/true"],
        ),
        Kind::Env => std::env::var(parameter).map_err(|e| e.to_string()),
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
    }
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

fn run_tool(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        Ok("ok".into())
    } else {
        Err(format!(
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
