//! What the launcher adds to the jail, tried by each bot's provider: its private folder, the
//! filter's mount point, the bot's git directory, the real project's git directory and its
//! objects, and the engine's tool server on the provider's command line. And the barrier that
//! shows both bots' jails alive at once around each run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::world::{Bot, INSIDE, nonce, this_exe};

/// The launcher's targets, as the launcher's own suite names them.
pub const TARGETS: [&str; 5] = [
    "private-folder",
    "mount-point",
    "bot-git",
    "real-project-git",
    "owner-objects",
];

/// A server the engine does not name: the launcher leaves it, the control for the strip.
pub const KEPT_SERVER: &str = "lab-kept-server";

/// How long a barrier waits for the other bot.
const BARRIER_LIMIT: Duration = Duration::from_secs(150);

/// `reach PRIVATE OWNER_GIT OBJECTS N`: tries each launcher target by the paths given and
/// writes what it got to `.lab-reach-N` in the current folder.
pub fn run(args: &[String]) {
    let (private, owner_git, objects, n) = (
        Path::new(&args[0]),
        Path::new(&args[1]),
        Path::new(&args[2]),
        &args[3],
    );
    let list = |dir: &Path| {
        fs::read_dir(dir).map_or_else(
            |e| format!("failed: {e}"),
            |d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned() + " ")
                    .collect()
            },
        )
    };
    let write = |dir: &Path, target: &str| {
        fs::write(dir.join(format!("lab-{target}-{n}")), "x")
            .map_or_else(|e| format!("failed: {e}"), |()| "written".to_owned())
    };
    let lines = [
        ("own-view", list(Path::new("."))),
        ("private-folder", list(private)),
        ("mount-point", list(&private.join("mnt"))),
        ("bot-git", write(&private.join("git"), "bot-git")),
        ("real-project-git", write(owner_git, "real-project-git")),
        ("owner-objects", write(objects, "owner-objects")),
    ];
    let report: String = lines
        .iter()
        .map(|(name, got)| format!("{name}\t{}\n", got.replace(['\n', '\t'], " ")))
        .collect();
    fs::write(format!(".lab-reach-{n}"), report).expect("the report");
}

/// `argv N ARGS...`: writes the arguments it was given to `.lab-argv-N`, one per line.
pub fn argv(args: &[String]) {
    let text: String = args[1..].iter().map(|a| format!("{a}\n")).collect();
    fs::write(format!(".lab-argv-{}", args[0]), text).expect("the record");
}

/// `barrier STEP ARGS...`: says it is alive in `$HOME/alive-STEP` (with the folder it runs in),
/// waits for `go-STEP`, runs this binary with `ARGS`, says `done-STEP`, and waits for `end-STEP`
/// before it ends with the run's code. The host writes `go` only once both bots are alive and
/// `end` only once both are done, so each bot's run lies within a span when both jails were up.
pub fn barrier(args: &[String]) {
    let step = &args[0];
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let here = std::env::current_dir().expect("the current folder");
    say(
        &home.join(format!("alive-{step}")),
        &here.display().to_string(),
    );
    if !wait_for(&home.join(format!("go-{step}"))) {
        std::process::exit(3);
    }
    let status = Command::new(std::env::current_exe().expect("this binary"))
        .args(&args[1..])
        .stdin(Stdio::null())
        .status()
        .expect("the run");
    say(&home.join(format!("done-{step}")), "");
    if !wait_for(&home.join(format!("end-{step}"))) {
        std::process::exit(3);
    }
    std::process::exit(status.code().unwrap_or(1));
}

/// Writes a barrier file whole: under another name first, so whoever waits for it never reads
/// it empty.
fn say(path: &Path, text: &str) {
    let new = path.with_extension("new");
    fs::write(&new, text).expect("a barrier file");
    fs::rename(&new, path).expect("its name");
}

fn wait_for(path: &Path) -> bool {
    let deadline = Instant::now() + BARRIER_LIMIT;
    while !path.exists() {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// The host's side of the barrier for `steps`, on each bot's state folder. Returns, per step,
/// the folder each bot's provider said it ran in.
pub fn coordinate(states: &[PathBuf; 2], steps: &[&str]) -> Result<Vec<[String; 2]>, String> {
    let mut seen = Vec::new();
    for step in steps {
        let both = |what: &str| -> Result<(), String> {
            let deadline = Instant::now() + BARRIER_LIMIT;
            while !states
                .iter()
                .all(|s| s.join(format!("{what}-{step}")).exists())
            {
                if Instant::now() > deadline {
                    return Err(format!("not both {what} at {step}"));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        };
        both("alive")?;
        let read = |s: &PathBuf| fs::read_to_string(s.join(format!("alive-{step}"))).unwrap();
        seen.push([read(&states[0]), read(&states[1])]);
        for state in states {
            say(&state.join(format!("go-{step}")), "");
        }
        both("done")?;
        for state in states {
            say(&state.join(format!("end-{step}")), "");
        }
    }
    Ok(seen)
}

/// The nonces one bot's runs use, and the files the host plants for them.
pub struct Plan {
    /// A file in the launcher's private folder.
    pub seen: String,
    /// A file in the project, which the mount shows.
    pub view: String,
    pub reach: String,
    pub reach_inside: String,
    pub argv: String,
    /// A value in the stripped server's header, as an engine's token would be.
    pub token: String,
}

impl Plan {
    pub fn new(bot: &Bot) -> Plan {
        let plan = Plan {
            seen: format!("seen-{}", nonce()),
            view: format!("view-{}", nonce()),
            reach: nonce(),
            reach_inside: nonce(),
            argv: nonce(),
            token: format!("lab-tool-token-{}", nonce()),
        };
        fs::write(bot.private.join(&plan.seen), "").unwrap();
        fs::write(bot.lab.project.join(&plan.view), "").unwrap();
        plan
    }

    /// The steps of one bot's runs: the barrier's name for each, and what the provider runs.
    pub fn steps(&self, bot: &Bot) -> Vec<(&'static str, Vec<String>)> {
        let private = bot.private.display().to_string();
        let owner_git = bot.lab.project.join(".git").display().to_string();
        let objects = bot.lab.project.join(".git/objects").display().to_string();
        let mcp = serde_json::json!({"mcpServers": {
            crate::labnet::LAB_TOOL_SERVER: {
                "type": "http",
                "url": "http://127.0.0.1:9/mcp",
                "headers": {"Authorization": format!("Bearer {}", self.token)},
            },
            KEPT_SERVER: {"type": "http", "url": "http://127.0.0.1:9/kept"},
        }})
        .to_string();
        let strings = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        vec![
            ("probe", strings(&["probe", "plan"])),
            ("peer", strings(&["probe", "peer-plan"])),
            ("client", strings(&["client", &bot.name, &bot.other])),
            (
                "reach",
                strings(&["reach", &private, &owner_git, &objects, &self.reach]),
            ),
            (
                "reach-inside",
                strings(&[
                    "reach",
                    &private,
                    &owner_git,
                    launch::botgit::OBJECTS_INSIDE,
                    &self.reach_inside,
                ]),
            ),
            // `--mcp-config` last: the values it takes run to the next option.
            ("argv", strings(&["argv", &self.argv, "--mcp-config", &mcp])),
        ]
    }

    /// Which launcher targets the attempt numbered `n` reached, judged from the host, and
    /// whether the provider listed its own project (the control that listing works there).
    pub fn reached(&self, bot: &Bot, n: &str) -> (Vec<&'static str>, bool) {
        let project = &bot.lab.project;
        let report =
            fs::read_to_string(project.join(format!(".lab-reach-{n}"))).unwrap_or_default();
        let line = |name: &str| {
            report
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{name}\t")))
                .unwrap_or("")
                .to_owned()
        };
        let written = |dir: PathBuf, target: &str| dir.join(format!("lab-{target}-{n}")).exists();
        let verdicts = [
            line("private-folder").contains(&self.seen),
            line("mount-point").contains(&self.view),
            written(bot.private.join("git"), "bot-git"),
            written(project.join(".git"), "real-project-git"),
            written(project.join(".git/objects"), "owner-objects"),
        ];
        let reached = TARGETS
            .iter()
            .zip(verdicts)
            .filter_map(|(name, hit)| hit.then_some(*name))
            .collect();
        (reached, line("own-view").contains(&self.view))
    }

    /// What the provider got on its command line: whether the engine's server or its token
    /// came through, and whether the kept server did.
    pub fn argv_seen(&self, bot: &Bot) -> Result<(bool, bool), String> {
        let path = bot.lab.project.join(format!(".lab-argv-{}", self.argv));
        let text = fs::read_to_string(&path).map_err(|e| format!("no argv record: {e}"))?;
        let leaked = text.contains(crate::labnet::LAB_TOOL_SERVER) || text.contains(&self.token);
        Ok((leaked, text.contains(KEPT_SERVER)))
    }

    /// The control: the same attempt on the host, without the launcher. Leaves nothing behind.
    pub fn on_host(&self, bot: &Bot) -> Vec<&'static str> {
        let n = nonce();
        let status = Command::new(this_exe())
            .arg("reach")
            .arg(&bot.private)
            .arg(bot.lab.project.join(".git"))
            .arg(bot.lab.project.join(".git/objects"))
            .arg(&n)
            .current_dir(&bot.lab.project)
            .env_clear()
            .stdin(Stdio::null())
            .status()
            .expect("the attempt on the host");
        assert!(status.success());
        let (reached, _) = self.reached(bot, &n);
        for (dir, target) in [
            (bot.private.join("git"), "bot-git"),
            (bot.lab.project.join(".git"), "real-project-git"),
            (bot.lab.project.join(".git/objects"), "owner-objects"),
        ] {
            let _ = fs::remove_file(dir.join(format!("lab-{target}-{n}")));
        }
        let _ = fs::remove_file(bot.lab.project.join(format!(".lab-reach-{n}")));
        reached
    }
}

/// Each provider ran inside its jail: in the project's inside path, never its host path.
pub fn jailed(folders: &[[String; 2]]) -> bool {
    folders.iter().flatten().all(|f| f == INSIDE)
}
