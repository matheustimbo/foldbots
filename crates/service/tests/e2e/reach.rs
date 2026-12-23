//! What the launcher adds to the jail, tried by each bot's provider: its private folder, the
//! filter's mount point, the bot's git directory, the real project's git directory and its
//! objects, and the tool servers an engine hands a provider, its own and the owner's, in an
//! argument and on standard input. And the barrier that
//! shows both bots' jails alive at once around each run.

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::world::{Bot, ENGINE, INSIDE, nonce, this_exe};

/// The launcher's targets, as the launcher's own suite names them.
pub const TARGETS: [&str; 5] = [
    "private-folder",
    "mount-point",
    "bot-git",
    "real-project-git",
    "owner-objects",
];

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

/// `session N ARGS...`: writes the arguments it was given to `.lab-argv-N`, one per line, and
/// each line of its standard input, as it comes, to `.lab-stdin-N`, until the input ends.
pub fn session(args: &[String]) {
    let text: String = args[1..].iter().map(|a| format!("{a}\n")).collect();
    fs::write(format!(".lab-argv-{}", args[0]), text).expect("the record");
    let mut out = fs::File::create(format!(".lab-stdin-{}", args[0])).expect("the record");
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("a line") + "\n";
        out.write_all(line.as_bytes()).expect("the record");
    }
}

fn request(request: &Value) -> String {
    json!({"type": "control_request", "request_id": nonce(), "request": request}).to_string()
}

pub fn initialize() -> String {
    request(&json!({"subtype": "initialize"}))
}

pub fn set_servers(servers: &Value) -> String {
    request(&json!({"subtype": "mcp_set_servers", "servers": servers}))
}

pub fn prompt(text: &str) -> String {
    json!({"type": "user", "message": {"role": "user", "content": text},
           "parent_tool_use_id": null})
    .to_string()
}

/// The tool servers an engine hands a provider: its own by address, under our server's own name
/// too, and one of the owner's that runs a program. Each holds `token`.
pub fn servers(token: &str) -> Value {
    let by_address = json!({"type": "http", "url": "http://127.0.0.1:9/mcp",
                            "headers": {"Authorization": format!("Bearer {token}")}});
    json!({
        "lab-engine-tools": by_address,
        (service::bot::TOOL_SERVER): by_address,
        "lab-owner-tools": {"command": "/usr/bin/true", "args": [],
                            "env": {"LAB_TOKEN": token}},
    })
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
pub fn say(path: &Path, text: &str) {
    let new = path.with_extension("new");
    fs::write(&new, text).expect("a barrier file");
    fs::rename(&new, path).expect("its name");
}

pub fn wait_for(path: &Path) -> bool {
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
    pub session: String,
    /// The token of every tool server the engine hands.
    pub token: String,
    /// The one prompt the engine sends.
    pub prompt: String,
}

/// One run of a bot's provider: the barrier's name for it, what the provider runs, and what the
/// engine gives it.
pub struct Step {
    pub name: &'static str,
    pub runs: Vec<String>,
    pub engine: Vec<String>,
    pub input: String,
}

impl Plan {
    pub fn new(bot: &Bot) -> Plan {
        let plan = Plan {
            seen: format!("seen-{}", nonce()),
            view: format!("view-{}", nonce()),
            reach: nonce(),
            reach_inside: nonce(),
            session: nonce(),
            token: format!("lab-tool-token-{}", nonce()),
            prompt: format!("lab-prompt-{}", nonce()),
        };
        fs::write(bot.private.join(&plan.seen), "").unwrap();
        fs::write(bot.lab.project.join(&plan.view), "").unwrap();
        plan
    }

    /// The steps of one bot's runs.
    pub fn steps(&self, bot: &Bot) -> Vec<Step> {
        let private = bot.private.display().to_string();
        let owner_git = bot.lab.project.join(".git").display().to_string();
        let objects = bot.lab.project.join(".git/objects").display().to_string();
        let servers = servers(&self.token);
        let strings = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let step = |(name, runs)| Step {
            name,
            runs,
            engine: strings(&ENGINE),
            input: String::new(),
        };
        let mut steps: Vec<Step> = [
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
        ]
        .map(step)
        .into();
        // A whole session as an engine opens it, its tool servers in both channels.
        let mut engine = strings(&ENGINE);
        engine.push("--mcp-config".into());
        engine.push(json!({"mcpServers": servers}).to_string());
        let lines = [initialize(), set_servers(&servers), prompt(&self.prompt)];
        steps.push(Step {
            name: "session",
            runs: strings(&["session", &self.session]),
            engine,
            input: lines.map(|line| line + "\n").concat(),
        });
        steps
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

    /// What is wrong with what the provider got of the engine's session, if anything: its
    /// arguments name our tool server alone, its input holds the three lines with an empty list
    /// of servers and the prompt, and neither holds the token or the name of another server.
    pub fn session_wrong(&self, bot: &Bot) -> Option<String> {
        let read = |what: &str| {
            fs::read_to_string(
                bot.lab
                    .project
                    .join(format!(".lab-{what}-{}", self.session)),
            )
            .unwrap_or_default()
        };
        let (argv, stdin) = (read("argv"), read("stdin"));
        let lines: Vec<Value> = stdin
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let ours = json!({"mcpServers": {(service::bot::TOOL_SERVER): {
            "type": "http",
            "url": format!("http://127.0.0.1:{}/mcp", service::PROVIDER_PORT),
        }}});
        let configs: Vec<Value> = argv
            .lines()
            .filter(|line| line.starts_with('{'))
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        println!(
            "  {}: a session through the wrapper: {} lines passed, tool servers given {configs:?}",
            bot.name,
            lines.len()
        );
        for leaked in [&self.token, "lab-engine-tools", "lab-owner-tools"] {
            if argv.contains(leaked) || stdin.contains(leaked) {
                return Some(format!("the provider got {leaked}"));
            }
        }
        if configs != [ours] {
            return Some(format!("the provider's tool servers are {configs:?}"));
        }
        let passed = lines.len() == 3
            && lines[1]["request"]["servers"] == json!({})
            && lines[2]["message"]["content"] == json!(self.prompt);
        (!passed).then(|| format!("the provider's input is {stdin}"))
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
