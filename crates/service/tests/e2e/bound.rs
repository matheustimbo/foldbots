//! Places and owner's paths are judged on disk, not by their names: a bind mount that shows one
//! bot's folder, or a file in it, at another path is seen through `mountinfo`. Each case loads
//! the configuration in a mount namespace of its own (`unshare -Urm`) where one bind is made,
//! and a bind from outside every place, at the same path, is its control.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::world::{lab_prefix, private, this_exe};

/// `load-config PATH`: what the service makes of the configuration, on one line.
pub fn load(args: &[String]) {
    match service::config::Config::load(Path::new(&args[0])) {
        Ok(config) => {
            let bots: Vec<String> = config.bots.iter().map(|b| b.id.to_string()).collect();
            let refused: Vec<String> = config
                .refused
                .iter()
                .map(|r| format!("{}: {}", r.bot, r.reason))
                .collect();
            println!("loaded {bots:?} refused {refused:?}");
        }
        Err(e) => println!("stopped: {e}"),
    }
}

struct Lab {
    root: PathBuf,
}

impl Lab {
    fn new() -> Lab {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "{}bound-{}",
            lab_prefix(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        private(&root);
        private(&root.join("run"));
        private(&root.join("run/blue"));
        let file = |name: &str, mode: u32| {
            fs::write(root.join(name), "lab-key-not-a-credential\n").unwrap();
            fs::set_permissions(root.join(name), PermissionsExt::from_mode(mode)).unwrap();
        };
        file("key", 0o600);
        fs::write(
            root.join("policy.json"),
            r#"{"format":1,"revision":1,"bots":{}}"#,
        )
        .unwrap();
        fs::set_permissions(root.join("policy.json"), PermissionsExt::from_mode(0o644)).unwrap();
        // Outside every place: the controls bind from here.
        // Closed to others, as the run folder must be, so only where it comes from differs.
        private(&root.join("elsewhere/sub"));
        file("elsewhere/key", 0o600);
        let lab = Lab { root };
        let bots = vec![lab.bot("green"), lab.bot("blue")];
        private(&lab.at("green-project/sub"));
        fs::write(lab.at("green-state/key"), "lab-key-not-a-credential\n").unwrap();
        fs::set_permissions(lab.at("green-state/key"), PermissionsExt::from_mode(0o600)).unwrap();
        let config = json!({
            "format": 1,
            "run": lab.at("run"),
            "launcher": "/usr/bin/true",
            "policy": lab.at("policy.json"),
            "upstream": {"origin": "http://127.0.0.1:9", "credential": lab.at("key"),
                         "kind": "x-api-key"},
            "bots": bots,
        });
        fs::write(lab.at("node.json"), config.to_string()).unwrap();
        fs::set_permissions(lab.at("node.json"), PermissionsExt::from_mode(0o600)).unwrap();
        lab
    }

    fn at(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn bot(&self, id: &str) -> Value {
        let at = |what: &str| self.at(&format!("{id}-{what}"));
        for what in ["project", "state", "exit"] {
            fs::create_dir_all(at(what)).unwrap();
        }
        private(&at("private"));
        json!({
            "id": id,
            "provider": "claude-code",
            "socket_dir": at("exit"),
            "launch": {
                "project": at("project"),
                "private": at("private"),
                "state": at("state"),
                "home": at("state"),
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git"},
            },
        })
    }

    /// Loads the configuration in a mount namespace of its own, after binding `source` (a
    /// path in the lab) onto `target` when one is given.
    fn load(&self, bind: Option<(&str, &str)>) -> String {
        let mut command = Command::new("/usr/bin/unshare");
        command.args(["--user", "--map-root-user", "--mount", "/bin/sh", "-c"]);
        match bind {
            Some((source, target)) => command
                .arg(r#"/usr/bin/mount --bind "$1" "$2" && exec "$3" load-config "$4""#)
                .args(["bind"])
                .arg(self.at(source))
                .arg(self.at(target)),
            None => command
                .arg(r#"exec "$3" load-config "$4""#)
                .args(["bind", "", ""]),
        };
        let out = command
            .arg(this_exe())
            .arg(self.at("node.json"))
            .env_clear()
            .stdin(Stdio::null())
            .output()
            .expect("unshare");
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout).trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        )
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn binds_are_judged_on_disk() {
    let lab = Lab::new();
    let both = r#"loaded ["green", "blue"] refused []"#;
    let mut wrong = Vec::new();
    let mut check = |what: &str, bind: Option<(&str, &str)>, expect: &dyn Fn(&str) -> bool| {
        let got = lab.load(bind);
        println!("  {what}: {got}");
        if !expect(&got) {
            wrong.push(format!("{what}: {got}"));
        }
    };
    check("no bind", None, &|got| got == both);
    // A folder in green's project shown as blue's state: apart by name, one inside the other
    // on disk, and no inode of either is the other's or above it.
    check(
        "control: a folder from elsewhere as blue's state",
        Some(("elsewhere/sub", "blue-state")),
        &|got| got == both,
    );
    check(
        "green's project folder as blue's state",
        Some(("green-project/sub", "blue-state")),
        &|got| got.starts_with("stopped:") && got.contains("share a place"),
    );
    // A secret in green's state shown as the credential.
    check(
        "control: a key from elsewhere as the credential",
        Some(("elsewhere/key", "key")),
        &|got| got == both,
    );
    check(
        "a key in green's state as the credential",
        Some(("green-state/key", "key")),
        &|got| got.starts_with("stopped:") && got.contains("upstream.credential"),
    );
    // A folder in green's project shown as the run folder.
    check(
        "control: a folder from elsewhere as the run folder",
        Some(("elsewhere/sub", "run")),
        &|got| got == both,
    );
    check(
        "green's project folder as the run folder",
        Some(("green-project/sub", "run")),
        &|got| got.starts_with("stopped:") && got.contains("run"),
    );
    // A folder in green's project shown below the run folder, where blue's files would go.
    check(
        "control: a folder from elsewhere as blue's run folder",
        Some(("elsewhere/sub", "run/blue")),
        &|got| got == both,
    );
    check(
        "green's project folder as blue's run folder",
        Some(("green-project/sub", "run/blue")),
        &|got| got.starts_with("stopped:") && got.contains("run"),
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
}
