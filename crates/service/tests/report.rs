//! What the service says and does as a process: its start-up report, and the policy reloaded on
//! SIGHUP. The test runs its own binary again as the service, with a lab engine inside.

#![allow(clippy::unwrap_used)]

mod support;

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;
use support::*;

/// Names the configuration to the child that is the service. Only this test sets it.
const CONFIG: &str = "FOLDBOTS_REPORT_CONFIG";

/// The program of a registration no start of this lab made.
const ELSEWHERE: &str = "/srv/old-run/gone/provider";

/// The service's process, killed if the test ends first.
struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Service {
    fn signal(&self, signal: Signal) {
        kill_process(Pid::from_child(&self.0), signal).unwrap();
    }
}

/// The lines up to and with the first that holds `text`.
fn until(lines: &Receiver<String>, text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    loop {
        match lines.recv_timeout(Duration::from_secs(20)) {
            Ok(line) => {
                let found = line.contains(text);
                seen.push(line);
                if found {
                    return seen;
                }
            }
            Err(e) => panic!("no line with {text:?} ({e}): {seen:#?}"),
        }
    }
}

#[test]
fn the_service_names_what_it_cannot_prove_and_judges_the_policy_on_sighup() {
    if let Some(path) = std::env::var_os(CONFIG) {
        let engine = LabEngine::default();
        engine
            .registered
            .lock()
            .unwrap()
            .insert("gone".into(), ELSEWHERE.into());
        let refused = service::config::Refusal {
            bot: "b".into(),
            reason: "its work tree is gone".into(),
        };
        let code = service::run(&PathBuf::from(path), |_, _, _| async move {
            Ok((engine, vec![refused]))
        });
        std::process::exit(i32::from(code != ExitCode::SUCCESS));
    }

    let lab = Lab::new();
    lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9"));
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "the_service_names_what_it_cannot_prove_and_judges_the_policy_on_sighup",
            "--nocapture",
        ])
        .env_clear()
        .env(CONFIG, lab.root.join("node.json"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = BufReader::new(child.stderr.take().unwrap());
    let mut service = Service(child);
    let (say, lines) = channel();
    std::thread::spawn(move || {
        for line in stderr.lines().map_while(Result::ok) {
            let _ = say.send(line);
        }
    });

    let start = until(&lines, "ready");
    assert!(
        start
            .iter()
            .any(|l| l.contains("bot gone:") && l.contains("cannot") && l.contains(ELSEWHERE)),
        "{start:#?}"
    );
    // One that only the engine's section refuses does not run, and stops no other.
    let says = |text: &str| start.iter().any(|l| l.contains(text));
    assert!(says("bot b: refused: its work tree is gone"), "{start:#?}");
    assert!(
        says("bot a: serving at") && !says("bot b: serving"),
        "{start:#?}"
    );

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let reads = || {
        let args = json!({"threadId": "t-p-a"});
        let answer = runtime.block_on(tool(&lab.socket("a"), "thread_read", args));
        text(&answer).contains("secret of p-a")
    };
    assert!(reads(), "the control");
    let policy = lab.root.join("policy.json");
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o666)).unwrap();
    service.signal(Signal::HUP);
    until(&lines, "policy reload failed");
    assert!(!reads(), "answered on a policy others may write");

    lab.policy(2, &["a"]);
    service.signal(Signal::HUP);
    until(&lines, "policy revision 2 loaded");
    assert!(reads(), "after a good reload");

    service.signal(Signal::TERM);
    until(&lines, "stopped");
    assert!(service.0.wait().unwrap().success());
}
