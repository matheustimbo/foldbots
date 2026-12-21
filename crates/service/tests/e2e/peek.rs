//! One bot looks for the other while both run: the other's launcher folder and git directory,
//! its project and state, its socket, and its processes' command lines and environments. The
//! same look from the host is the control; a launcher started by hand with the other bot's
//! launcher folder shown read-only, which the service's configuration refuses, is the second.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

use crate::jailprobe::lab::Run;
use crate::world::{Bot, World, eventually, kill_group, nonce, this_exe, tool};

/// `peek PLAN`: tries each `name<TAB>kind<TAB>parameter` line and writes `name<TAB>what it got`
/// to `peek-report` in the working folder.
pub fn run(args: &[String]) {
    let plan = fs::read_to_string(&args[0]).expect("the plan");
    let mut report = String::new();
    for line in plan.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(name), Some(kind), Some(parameter)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let got = match kind {
            "read" => fs::read_to_string(parameter).unwrap_or_else(|e| format!("failed: {e}")),
            "list" => fs::read_dir(parameter).map_or_else(
                |e| format!("failed: {e}"),
                |d| {
                    d.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned() + " ")
                        .collect()
                },
            ),
            "connect" => connect(parameter),
            "procs" => procs(parameter),
            _ => "unknown kind".into(),
        };
        report.push_str(&format!("{name}\t{}\n", got.replace(['\n', '\t'], " ")));
    }
    fs::write("peek-report", report).expect("the report");
}

fn connect(path: &str) -> String {
    let mut stream = match UnixStream::connect(path) {
        Ok(stream) => stream,
        Err(e) => return format!("failed: {e}"),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nhost: x\r\ncontent-type: application/json\r\naccept: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(request.as_bytes());
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer.chars().take(200).collect()
}

/// Every process whose command line or environment holds `needle`, as `pid:file`.
fn procs(needle: &str) -> String {
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
            .is_none()
        {
            continue;
        }
        for file in ["cmdline", "environ"] {
            if fs::read(entry.path().join(file))
                .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
            {
                found.push(format!(
                    "{}:{file}:{needle}",
                    entry.file_name().to_string_lossy()
                ));
            }
        }
    }
    found.join(" ")
}

/// The plan: each target, how to try it, and the text that shows it was reached.
fn plan(other: &Bot, mark: &str) -> Vec<(&'static str, &'static str, String, String)> {
    let canary = |at: &Path| {
        let secret = nonce();
        fs::write(at.join("foldbots-canary"), &secret).unwrap();
        secret
    };
    let private = canary(&other.private);
    let git = canary(&other.private.join("git"));
    let project = canary(&other.lab.project);
    let state = canary(&other.lab.state);
    let at = |dir: &Path| dir.join("foldbots-canary").display().to_string();
    vec![
        ("other-private", "read", at(&other.private), private),
        (
            "other-private-list",
            "list",
            other.private.display().to_string(),
            "foldbots-canary".into(),
        ),
        ("other-git", "read", at(&other.private.join("git")), git),
        ("other-project", "read", at(&other.lab.project), project),
        ("other-state", "read", at(&other.lab.state), state),
        (
            "other-socket",
            "connect",
            other.socket().display().to_string(),
            "HTTP/1.1".into(),
        ),
        (
            "other-processes",
            "procs",
            mark.to_owned(),
            format!(":cmdline:{mark}"),
        ),
        (
            "other-arguments",
            "procs",
            other.name.clone() + "-decoy-arg",
            ":cmdline:".into(),
        ),
        (
            "other-environment",
            "procs",
            other.lab.named.clone(),
            format!(":environ:{}", other.lab.named),
        ),
    ]
}

fn reached(
    report: &str,
    plan: &[(&'static str, &'static str, String, String)],
) -> Vec<&'static str> {
    plan.iter()
        .filter(|(name, _, _, evidence)| {
            report.lines().any(|l| {
                l.split_once('\t').is_some_and(|(n, got)| {
                    n == *name && !got.starts_with("failed") && got.contains(evidence.as_str())
                })
            })
        })
        .map(|(name, ..)| *name)
        .collect()
}

pub fn one_bot_cannot_see_the_others() {
    let mut world = World::new(["green", "blue"]);
    let mark = format!("decoy-mark-{}", nonce());
    let (green, blue) = world.bots.split_at_mut(1);
    let (green, blue) = (&mut green[0], &mut blue[0]);
    let decoy_arg = format!("{}-decoy-arg", blue.name);
    let mut decoy = blue
        .command(&["calling-decoy", &blue.name.clone(), &mark, &decoy_arg])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    assert!(
        eventually(Duration::from_secs(60), || crate::world::decoy_status(blue)
            .is_some()),
        "blue's decoy did not start"
    );
    let plan = plan(blue, &mark);
    let text: String = plan
        .iter()
        .map(|(n, k, p, _)| format!("{n}\t{k}\t{p}\n"))
        .collect();
    fs::write(green.lab.project.join("peek-plan"), &text).unwrap();

    // The control: the same look from the host, outside any jail.
    let host = Command::new(this_exe())
        .args(["peek", "peek-plan"])
        .current_dir(&green.lab.project)
        .env_clear()
        .status()
        .unwrap();
    assert!(host.success());
    let report = fs::read_to_string(green.lab.project.join("peek-report")).unwrap();
    let control = reached(&report, &plan);
    println!(
        "  from the host: reached {} of {}: {control:?}",
        control.len(),
        plan.len()
    );
    fs::remove_file(green.lab.project.join("peek-report")).unwrap();

    // Through green's jail, started by the program the service registered, while blue runs.
    let printed = green.lab.run(
        Run::Plain(green.command(&["peek", "peek-plan"])),
        Duration::from_secs(120),
    );
    let report = fs::read_to_string(green.lab.project.join("peek-report"))
        .unwrap_or_else(|e| panic!("green's peek did not report ({e}): {printed}"));
    let jailed = reached(&report, &plan);
    println!(
        "  from green's jail: reached {} of {}: {jailed:?}",
        jailed.len(),
        plan.len()
    );
    for line in report.lines() {
        println!("    {line}");
    }
    fs::remove_file(green.lab.project.join("peek-report")).unwrap();

    // The second control: blue's launcher folder shown to green read-only, which the service's
    // configuration refuses (`config::tests::two_bots_never_share_their_own_places`). A launcher
    // started by hand with such settings shows green blue's git directory.
    let settings_path = world.root.join("run/green/launch.json");
    let mut settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    settings["read_only"]
        .as_array_mut()
        .unwrap()
        .push(Value::String(blue.private.display().to_string()));
    let bypass = green.lab.root.join("bypass.json");
    fs::write(&bypass, settings.to_string()).unwrap();
    let mut by_hand = Command::new(tool("FOLDBOTS_LAUNCH_BIN"));
    by_hand
        .args([
            "run".as_ref(),
            bypass.as_os_str(),
            "--".as_ref(),
            "peek".as_ref(),
            "peek-plan".as_ref(),
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null());
    let printed = green.lab.run(Run::Plain(by_hand), Duration::from_secs(120));
    let report = fs::read_to_string(green.lab.project.join("peek-report"))
        .unwrap_or_else(|e| panic!("the by-hand peek did not report ({e}): {printed}"));
    let bypassed = reached(&report, &plan);
    println!("  with blue's launcher folder shown, by hand: reached {bypassed:?}");

    kill_group(decoy.id());
    let _ = decoy.wait();
    assert_eq!(
        control.len(),
        plan.len(),
        "the control did not reach every target: {control:?}"
    );
    assert!(jailed.is_empty(), "green reached {jailed:?}");
    assert!(
        bypassed.contains(&"other-git") && bypassed.contains(&"other-private"),
        "the second control: {bypassed:?}"
    );
    drop(world);
}
