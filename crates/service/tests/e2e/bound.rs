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

/// One mount a case makes, its paths in the lab.
enum Mount {
    Bind(&'static str, &'static str),
    /// The first folder over the second, read-only, shown at the third.
    Overlay(&'static str, &'static str, &'static str),
}
use Mount::{Bind, Overlay};

struct Lab {
    root: PathBuf,
    config: Value,
}

impl Lab {
    fn new() -> Lab {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "{}bound-{}",
            lab_prefix(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        for folder in [
            "",
            "run",
            "run/blue",
            "run/green",
            "home",
            "blue-ro/x",
            "blue-state/x",
            "green-state/home",
            "green-project/sub",
            // Outside every place: the controls bind from here. Closed to others, as the run
            // folder must be, so only where it comes from differs.
            "elsewhere/sub",
            "elsewhere/sub/inner",
            "elsewhere/sub/q/inner",
            "elsewhere/other",
            // A project whose sub-folder is bound over, or above, a state's folder.
            "x/p/sub/inner",
            "x/p/sub/q/inner",
            "y/q/inner",
            // The folder that holds a socket folder not made yet, and an unrelated one beside it.
            "exits/unrelated",
        ] {
            private(&root.join(folder));
        }
        for key in ["key", "elsewhere/key", "green-state/key"] {
            fs::write(root.join(key), "lab-key-not-a-credential\n").unwrap();
            fs::set_permissions(root.join(key), PermissionsExt::from_mode(0o600)).unwrap();
        }
        fs::write(
            root.join("policy.json"),
            r#"{"format":1,"revision":1,"bots":{}}"#,
        )
        .unwrap();
        fs::set_permissions(root.join("policy.json"), PermissionsExt::from_mode(0o644)).unwrap();
        let mut lab = Lab {
            root,
            config: Value::Null,
        };
        let mut blue = lab.bot("blue");
        blue["launch"]["read_only"] = json!([lab.at("blue-ro")]);
        lab.config = json!({
            "format": 1,
            "run": lab.at("run"),
            "launcher": "/usr/bin/true",
            "policy": lab.at("policy.json"),
            "upstream": {"origin": "http://127.0.0.1:9", "credential": lab.at("key"),
                         "kind": "x-api-key"},
            "bots": [lab.bot("green"), blue],
        });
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
                "home": self.at("home"),
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git"},
            },
        })
    }

    /// Loads `config` in a mount namespace of its own, after making `mounts` in order.
    fn load(&self, config: &Value, mounts: &[Mount]) -> String {
        let file = self.at("node.json");
        fs::write(&file, config.to_string()).unwrap();
        fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
        // The lab's paths hold no quote.
        let quoted = |path: &str| format!("'{}'", self.at(path).display());
        let mut script = String::from("set -e\n");
        for mount in mounts {
            script.push_str(&match mount {
                Bind(source, target) => {
                    format!(
                        "/usr/bin/mount --bind {} {}\n",
                        quoted(source),
                        quoted(target)
                    )
                }
                Overlay(top, bottom, target) => format!(
                    "/usr/bin/mount -t overlay overlay -o lowerdir={}:{} {}\n",
                    quoted(top),
                    quoted(bottom),
                    quoted(target)
                ),
            });
        }
        script.push_str("exec \"$1\" load-config \"$2\"\n");
        let out = Command::new("/usr/bin/unshare")
            .args(["--user", "--map-root-user", "--mount", "/bin/sh", "-c"])
            .arg(script)
            .arg("load")
            .arg(this_exe())
            .arg(&file)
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

/// What a case must come to.
enum Expect {
    /// Both bots load.
    Both,
    /// The whole file is refused, with these words.
    Stopped(&'static [&'static str]),
    /// These bots are refused alone, with these words.
    Refused(&'static [&'static str], &'static [&'static str]),
}
use Expect::{Both, Refused, Stopped};

impl Expect {
    fn met(&self, got: &str) -> bool {
        let says = |words: &[&str]| words.iter().all(|w| got.contains(w));
        match self {
            Both => got == r#"loaded ["green", "blue"] refused []"#,
            Stopped(words) => got.starts_with("stopped:") && says(words),
            Refused(bots, words) => {
                let refused = got.split_once("refused [").map_or("", |(_, r)| r);
                got.starts_with("loaded")
                    && says(words)
                    && ["green", "blue"]
                        .iter()
                        .all(|b| refused.contains(&format!("\"{b}: ")) == bots.contains(b))
            }
        }
    }
}

pub fn binds_are_judged_on_disk() {
    let lab = Lab::new();
    let plain = lab.config.clone();
    // A project of one bot at x/p and a state of the other at y/q/inner, in both orders.
    let nested = |project: usize, state: usize| {
        let mut config = plain.clone();
        config["bots"][project]["launch"]["project"] = json!(lab.at("x/p"));
        config["bots"][state]["launch"]["state"] = json!(lab.at("y/q/inner"));
        config
    };
    let (green_blue, blue_green) = (nested(0, 1), nested(1, 0));
    let shared: &[&str] = &["share a place"];
    std::os::unix::fs::symlink(lab.at("y"), lab.at("via")).unwrap();
    let mut linked = green_blue.clone();
    linked["bots"][1]["launch"]["state"] = json!(lab.at("via/q/inner"));
    let mut unmade = plain.clone();
    unmade["bots"][1]["socket_dir"] = json!(lab.at("exits/blue"));
    let mut made = plain.clone();
    made["bots"][1]["socket_dir"] = json!(lab.at("exits/unrelated"));

    let cases: &[(&str, &Value, &[Mount], Expect)] = &[
        ("no mount", &plain, &[], Both),
        // A folder in green's project shown as blue's state: apart by name, one inside the other
        // on disk, and no inode of either is the other's or above it.
        (
            "control: a folder from elsewhere as blue's state",
            &plain,
            &[Bind("elsewhere/sub", "blue-state")],
            Both,
        ),
        (
            "green's project folder as blue's state",
            &plain,
            &[Bind("green-project/sub", "blue-state")],
            Stopped(shared),
        ),
        // A secret in green's state shown as the credential.
        (
            "control: a key from elsewhere as the credential",
            &plain,
            &[Bind("elsewhere/key", "key")],
            Both,
        ),
        (
            "a key in green's state as the credential",
            &plain,
            &[Bind("green-state/key", "key")],
            Stopped(&["upstream.credential"]),
        ),
        // A folder in green's project shown as the run folder.
        (
            "control: a folder from elsewhere as the run folder",
            &plain,
            &[Bind("elsewhere/sub", "run")],
            Both,
        ),
        (
            "green's project folder as the run folder",
            &plain,
            &[Bind("green-project/sub", "run")],
            Stopped(&["run"]),
        ),
        // A folder in green's project shown below the run folder, where blue's files would go.
        (
            "control: a folder from elsewhere as blue's run folder",
            &plain,
            &[Bind("elsewhere/sub", "run/blue")],
            Both,
        ),
        (
            "green's project folder as blue's run folder",
            &plain,
            &[Bind("green-project/sub", "run/blue")],
            Stopped(&["run"]),
        ),
        // One folder shown below the run folder and below a place: neither path is on the other,
        // only the two mounts below them meet.
        (
            "control: two folders, below the run folder and below blue's read-only path",
            &plain,
            &[
                Bind("elsewhere/sub", "run/green"),
                Bind("elsewhere/other", "blue-ro/x"),
            ],
            Both,
        ),
        (
            "one folder below the run folder and below blue's read-only path",
            &plain,
            &[
                Bind("elsewhere/sub", "run/green"),
                Bind("elsewhere/sub", "blue-ro/x"),
            ],
            Stopped(&["run", "read-only path"]),
        ),
        // A place below a bind of a sub-folder of another place. No folder above either is the
        // other by inode, and no mount sits at or below one: only the two paths' own places on
        // disk tell.
        (
            "control: a state below a bind from elsewhere",
            &green_blue,
            &[Bind("elsewhere/sub", "y/q")],
            Both,
        ),
        (
            "blue's state below a bind of a folder in green's project",
            &green_blue,
            &[Bind("x/p/sub", "y/q")],
            Stopped(shared),
        ),
        (
            "green's state below a bind of a folder in blue's project",
            &blue_green,
            &[Bind("x/p/sub", "y/q")],
            Stopped(shared),
        ),
        // The same through a link, which refuses blue: its state is compared where the link leads.
        (
            "control: a state through a link, below a bind from elsewhere",
            &linked,
            &[Bind("elsewhere/sub", "y/q")],
            Refused(&["blue"], &["named as it resolves"]),
        ),
        (
            "blue's state through a link, below a bind of a folder in green's project",
            &linked,
            &[Bind("x/p/sub", "y/q")],
            Stopped(shared),
        ),
        (
            "control: a bind from elsewhere further above a state",
            &green_blue,
            &[Bind("elsewhere/sub", "y")],
            Both,
        ),
        (
            "a bind of a folder in green's project further above blue's state",
            &green_blue,
            &[Bind("x/p/sub", "y")],
            Stopped(shared),
        ),
        // The home: never at or below a place, by either end of a bind.
        (
            "control: a folder from elsewhere as the home",
            &plain,
            &[Bind("elsewhere/sub", "home")],
            Both,
        ),
        (
            "a folder in green's state as the home",
            &plain,
            &[Bind("green-state/home", "home")],
            Refused(&["green", "blue"], &["launch.home", "green's state folder"]),
        ),
        (
            "control: a folder from elsewhere below blue's state",
            &plain,
            &[Bind("elsewhere/sub", "blue-state/x")],
            Both,
        ),
        (
            "the home shown below blue's state",
            &plain,
            &[Bind("home", "blue-state/x")],
            Refused(&["green", "blue"], &["launch.home", "blue's state folder"]),
        ),
        // An overlay shows folders neither its device nor its root names.
        (
            "an overlay as blue's read-only path",
            &plain,
            &[Overlay("elsewhere/sub", "elsewhere/other", "blue-ro")],
            Refused(&["blue"], &["overlay", "read-only path"]),
        ),
        (
            "an overlay below blue's read-only path",
            &plain,
            &[Overlay("elsewhere/sub", "elsewhere/other", "blue-ro/x")],
            Refused(&["blue"], &["overlay", "read-only path"]),
        ),
        (
            "an overlay as the run folder",
            &plain,
            &[Overlay("elsewhere/sub", "elsewhere/other", "run")],
            Stopped(&["overlay", "run"]),
        ),
        (
            "an overlay below the run folder",
            &plain,
            &[Overlay("elsewhere/sub", "elsewhere/other", "run/blue")],
            Stopped(&["overlay", "run"]),
        ),
        (
            "an overlay as the home",
            &plain,
            &[Overlay("elsewhere/sub", "elsewhere/other", "home")],
            Refused(&["green", "blue"], &["overlay", "launch.home"]),
        ),
        // A socket folder not made yet lives where its parent does: what else is mounted below
        // the parent is not its own.
        (
            "an unrelated overlay beside blue's socket folder not made yet",
            &unmade,
            &[Overlay(
                "elsewhere/sub",
                "elsewhere/other",
                "exits/unrelated",
            )],
            Both,
        ),
        (
            "an overlay as the parent of blue's socket folder not made yet",
            &unmade,
            &[Overlay("elsewhere/sub", "elsewhere/other", "exits")],
            Refused(&["blue"], &["overlay", "socket folder"]),
        ),
        (
            "an overlay as blue's socket folder",
            &made,
            &[Overlay(
                "elsewhere/sub",
                "elsewhere/other",
                "exits/unrelated",
            )],
            Refused(&["blue"], &["overlay", "socket folder"]),
        ),
        (
            "control: an overlay below the home",
            &plain,
            &[
                Bind("elsewhere", "home"),
                Overlay("elsewhere/other", "elsewhere/sub", "home/sub"),
            ],
            Both,
        ),
    ];
    let mut wrong = Vec::new();
    for (what, config, mounts, expect) in cases {
        let got = lab.load(config, mounts);
        println!("  {what}: {got}");
        if !expect.met(&got) {
            wrong.push(format!("{what}: {got}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
