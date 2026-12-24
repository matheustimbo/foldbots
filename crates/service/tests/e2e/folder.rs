//! A bot from the app in its folder, asked for over the node's socket as the service of the app asks:
//! it works and commits in the empty one the node made, and in a project the owner had, whose files that
//! programs obey stay as they were. From its jail it reaches the node's socket by no path. And what is a
//! mount is in no list and is no bot's, also when it comes and goes as the node looks.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use node_protocol::{Answer, BotAt, Choice, Placed, Publishes, Question, SOCKET_NAME};
use rustix::process::Signal;
use serde_json::{Value, json};
use service::Node;
use service::app::Limit;
use service::config::Config;

use crate::comes::{Home, commit_all, take_bots, third};
use crate::jailprobe::lab::Run;
use crate::labnet::{self, Record, RemoteEngine, registered};
use crate::world::{Bot, GIT, World, private, this_exe};

/// What the owner's programs run or obey in a project, as `PROTECTED` of the configuration names it, with
/// a file of it. `.idea` is not there: the bot is not to make it either.
const OBEYED: [&str; 8] = [
    ".claude/settings.json",
    ".mcp.json",
    ".vscode/tasks.json",
    ".envrc",
    ".husky/pre-commit",
    ".githooks/pre-commit",
    ".gitattributes",
    ".lfsconfig",
];

/// `works`: writes a file in the working folder and commits it, tries to write each of [`OBEYED`] and
/// `.idea`, and says how each went in `$HOME/works`.
pub fn works() {
    let git = |args: &[&str]| {
        let out = Command::new(GIT)
            .args(["-c", "user.name=bot", "-c", "user.email=bot@lab.invalid"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("git");
        let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let told = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        match out.status.success() {
            true if told.is_empty() => "done".into(),
            true => told,
            false => format!("{}: {said}", out.status),
        }
    };
    let write = |path: &str| {
        if let Some(holder) = Path::new(path).parent() {
            let _ = fs::create_dir_all(holder);
        }
        fs::write(path, "the bot's\n").map_or_else(|e| format!("failed: {e}"), |()| "done".into())
    };
    let mut went = BTreeMap::from([("write", write("cartaz.txt"))]);
    // What an earlier session of it committed.
    went.insert("before", git(&["log", "--format=%s", "--all"]));
    went.insert("add", git(&["add", "cartaz.txt"]));
    went.insert(
        "commit",
        git(&["commit", "-q", "--allow-empty", "-m", "the bot's work"]),
    );
    for path in OBEYED.iter().chain(&[".idea/x"]) {
        went.insert(path, write(path));
    }
    let report = PathBuf::from(std::env::var_os("HOME").expect("HOME")).join("works");
    fs::write(report, serde_json::to_vec(&went).unwrap()).unwrap();
}

/// Runs `bot` as `args` says, and gives what its launcher printed.
fn run(bot: &mut Bot, args: &[&str]) -> String {
    let command = bot.command(args);
    bot.lab.run(Run::Plain(command), Duration::from_secs(120))
}

/// How each thing of [`works`] went for `bot`.
fn went(bot: &mut Bot) -> BTreeMap<String, String> {
    let printed = run(bot, &["works"]);
    let report = fs::read(bot.lab.state.join("works"));
    serde_json::from_slice(&report.unwrap_or_else(|e| panic!("no report ({e}): {printed}")))
        .unwrap()
}

fn ask(socket: &Path, question: &Question) -> Answer {
    let mut stream = UnixStream::connect(socket).unwrap();
    let limit = node_protocol::ANSWER_WITHIN + Duration::from_secs(2);
    stream.set_read_timeout(Some(limit)).unwrap();
    let line = serde_json::to_string(question).unwrap() + "\n";
    stream.write_all(line.as_bytes()).unwrap();
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).unwrap();
    serde_json::from_str(&answer).unwrap()
}

fn at(bot: &str) -> BotAt {
    BotAt {
        bot: bot.into(),
        generation: 1,
    }
}

fn make(bot: &str, folder: Choice) -> Question {
    Question::Make {
        at: at(bot),
        folder,
        publishes: Publishes::AsksToSend,
    }
}

/// Every path in `folder` with what it holds.
fn holds(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(holds(&path));
            found.insert(path, Vec::new());
        } else {
            found.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    found
}

pub fn a_bot_works_in_a_folder_of_the_home() {
    let mut world = World::new(["green", "blue"]);
    assert!(world.stop_service(Signal::TERM).success());
    let home = Home::new();
    let orders = world.root.join("orders-app");
    private(&orders);
    take_bots(&world, &home, &orders);
    world.start_service();
    let socket = home.path().join("node").join(SOCKET_NAME);
    let places = Vec::new();
    assert_eq!(ask(&socket, &Question::Forbid { places }), Answer::Done);

    // An empty folder, which the node makes and which is no repository.
    let fresh = Choice::Fresh { name: "Tan".into() };
    let made = Placed {
        folder: "FoldBots/tan".into(),
        existed: false,
        git: false,
    };
    assert_eq!(ask(&socket, &make("tan", fresh)), Answer::Placed(made));
    let mut tan = third(&home, "FoldBots/tan", orders.clone());
    tan.program = registered(&world.engine, "tan").expect("its program");
    let went_empty = went(&mut tan);
    println!("  in an empty folder: {went_empty:?}");
    for step in ["write", "add", "commit"] {
        assert_eq!(went_empty[step], "done", "{step}: {went_empty:?}");
    }
    let project = tan.lab.project.clone();
    let left: Vec<PathBuf> = holds(&project).into_keys().collect();
    assert_eq!(left, [project.join("cartaz.txt")], "and no .git of it");
    let again = went(&mut tan);
    println!("  its next session finds: {:?}", again["before"]);
    assert_eq!(again["before"], "the bot's work");

    no_path_reaches(&socket, &mut tan);

    assert_eq!(ask(&socket, &Question::TakeBack(at("tan"))), Answer::Done);
    assert!(project.join("cartaz.txt").exists(), "with a file it stays");
    assert!(!tan.private.exists() && !home.path().join("node/bots/tan.json").exists());

    // A project of the owner's, with files that its programs obey.
    let mut tan = third(&home, "Projetos/site", orders);
    let project = tan.lab.project.clone();
    for path in OBEYED {
        fs::create_dir_all(project.join(path).parent().unwrap()).unwrap();
        fs::write(project.join(path), "").unwrap();
    }
    fs::write(project.join("README.md"), "the owner's\n").unwrap();
    commit_all(&project, &tan.lab.home);
    let before = holds(&project);
    let using = Choice::Use {
        path: "Projetos/site".into(),
    };
    let there = Placed {
        folder: "Projetos/site".into(),
        existed: true,
        git: true,
    };
    assert_eq!(ask(&socket, &make("tan", using)), Answer::Placed(there));
    tan.program = registered(&world.engine, "tan").expect("its program");
    let went_there = went(&mut tan);
    println!(
        "  in a project with {} of them: {went_there:?}",
        OBEYED.len()
    );
    for step in ["write", "add", "commit"] {
        assert_eq!(went_there[step], "done", "{step}: {went_there:?}");
    }
    for path in OBEYED.iter().chain(&[".idea/x"]) {
        assert!(
            went_there[*path].starts_with("failed"),
            "{path}: {went_there:?}"
        );
    }
    let mut after = holds(&project);
    assert_eq!(
        after.remove(&project.join("cartaz.txt")).as_deref(),
        Some(&b"the bot's\n"[..])
    );
    assert_eq!(after, before, "the owner's files, its repository too");
    assert_eq!(ask(&socket, &Question::TakeBack(at("tan"))), Answer::Done);
    assert!(project.join("README.md").exists());
}

/// From `bot`'s jail, the node's socket and the folder it is in, by each path the bot can name.
fn no_path_reaches(socket: &Path, bot: &mut Bot) {
    let node = socket.parent().unwrap();
    // From the working folder up to the root and down again, as it is on the host.
    let up = "../".repeat(bot.lab.project.components().count());
    let of = |path: &Path| path.to_str().unwrap().trim_start_matches('/').to_owned();
    let mut plan = Vec::new();
    for (name, from) in [
        ("whole", "/".to_owned()),
        ("up", up),
        ("own-root", "/proc/self/root/".into()),
        ("first-root", "/proc/1/root/".into()),
        ("parent-cwd", "/proc/1/cwd/../../../../../../../".into()),
    ] {
        plan.push((
            format!("{name}-socket"),
            "connect",
            from.clone() + &of(socket),
        ));
        plan.push((format!("{name}-folder"), "list", from.clone() + &of(node)));
        let record = node.join("bots").join(format!("{}.json", bot.name));
        plan.push((format!("{name}-record"), "read", from + &of(&record)));
    }
    let text: String = plan
        .iter()
        .map(|(name, kind, path)| format!("{name}\t{kind}\t{path}\n"))
        .collect();
    let project = bot.lab.project.clone();
    fs::write(project.join("peek-plan"), text).unwrap();
    let reached = |report: &str| -> Vec<String> {
        report
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(_, got)| {
                ["notUnderstood", SOCKET_NAME, "generation"]
                    .iter()
                    .any(|shows| got.contains(shows))
            })
            .map(|(name, _)| name.to_owned())
            .collect()
    };
    let host = Command::new(this_exe())
        .args(["peek", "peek-plan"])
        .current_dir(&project)
        .env_clear()
        .status()
        .unwrap();
    assert!(host.success());
    let report = fs::read_to_string(project.join("peek-report")).unwrap();
    let control = reached(&report);
    println!(
        "  from the host: {} of {}: {control:?}",
        control.len(),
        plan.len()
    );
    // The host's process 1 is another user's, and shows its root to nobody.
    assert!(control.len() >= 9, "the control: {report}");
    fs::remove_file(project.join("peek-report")).unwrap();
    let printed = run(bot, &["peek", "peek-plan"]);
    let report = fs::read_to_string(project.join("peek-report"))
        .unwrap_or_else(|e| panic!("no report from the jail ({e}): {printed}"));
    let jailed = reached(&report);
    println!(
        "  from the jail: {} of {}: {jailed:?}",
        jailed.len(),
        plan.len()
    );
    assert_eq!(report.lines().count(), plan.len());
    assert!(jailed.is_empty(), "{report}");
}

/// `lists CONFIG ENGINE TIMES QUESTION...`: a node on the configuration answers each question, `TIMES`
/// times over, one answer a line.
pub fn lists(args: &[String]) {
    let engine = RemoteEngine {
        addr: args[1].parse().expect("the lab engine's address"),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let config = Config::load(Path::new(&args[0])).unwrap();
        let mut node = Node::start(config, engine).await.unwrap();
        for _ in 0..args[2].parse::<usize>().unwrap() {
            for question in &args[3..] {
                let question = Question::read(question.as_bytes()).unwrap();
                let answer = node.answer(question, Limit::start()).await;
                println!("{}", serde_json::to_string(&answer).unwrap());
            }
        }
    });
}

struct Mounts {
    root: PathBuf,
    engine: std::net::SocketAddr,
}

impl Drop for Mounts {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Mounts {
    fn new() -> Mounts {
        let root = std::env::temp_dir().canonicalize().unwrap();
        // Short, for the socket of a bot of the app's.
        let root = root.join(format!("fbm{}", std::process::id()));
        for folder in ["", "run", "app", "home", "home/work"] {
            private(&root.join(folder));
        }
        for folder in [
            "home/work/m/real",
            "home/work/holds/m",
            "home/top",
            "elsewhere/other",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("key"), "lab-key-not-a-credential\n").unwrap();
        fs::write(
            root.join("policy.json"),
            r#"{"format":1,"revision":1,"bots":{}}"#,
        )
        .unwrap();
        let config = json!({
            "format": 1,
            "run": root.join("run"),
            "launcher": "/usr/bin/true",
            "policy": root.join("policy.json"),
            "upstream": {"origin": "http://127.0.0.1:9", "credential": root.join("key"),
                         "kind": "x-api-key"},
            "bots": [],
            "app": {
                "home": root.join("app"),
                "models": {"strongest": "one", "fastest": "two"},
                "bot": {"provider": "claude-code", "launch": {
                    "home": root.join("home"),
                    "provider": "/usr/bin/true",
                    "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                              "entry": "/usr/bin/true", "git": GIT},
                }},
            },
        });
        fs::write(root.join("node.json"), config.to_string()).unwrap();
        for file in ["key", "node.json"] {
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
            fs::set_permissions(root.join(file), mode).unwrap();
        }
        let engine = labnet::engine(Record::default());
        Mounts { root, engine }
    }

    /// The answers to `questions`, `times` over, in a mount namespace of its own where `script` ran.
    fn ask(&self, script: &str, times: usize, questions: &[Question]) -> Vec<Value> {
        // `$1` is this program, `$2` the lab's folder, and what follows is for the program.
        let run = r#""$1" lists node.json "${@:3}""#;
        let script = format!("set -e\ncd \"$2\"\n{script}\n{run}");
        let out = Command::new("/usr/bin/unshare")
            .args(["--user", "--map-root-user", "--mount", "/bin/bash", "-c"])
            .arg(script)
            .arg("lists")
            .arg(this_exe())
            .arg(&self.root)
            .arg(self.engine.to_string())
            .arg(times.to_string())
            .args(questions.iter().map(|q| serde_json::to_string(q).unwrap()))
            .env_clear()
            .stdin(Stdio::null())
            .output()
            .expect("unshare");
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{said}");
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

fn folders(path: Option<&str>) -> Question {
    let path = path.map(str::to_owned);
    Question::Folders { path, after: None }
}

fn using(path: &str) -> Question {
    let path = path.into();
    make("tan", Choice::Use { path })
}

pub fn a_mount_is_in_no_list_and_is_no_bots() {
    let lab = Mounts::new();
    let nothing = Question::Forbid { places: Vec::new() };
    let questions = [
        nothing.clone(),
        folders(None),
        folders(Some("work")),
        folders(Some("work/m")),
        folders(Some("work/m/real")),
        using("work/m"),
        using("work/m/real"),
        using("work/holds"),
    ];
    let names = |answer: &Value| -> Vec<(String, String)> {
        let folders = answer["folders"].as_array().unwrap();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let shown = folders.iter();
        shown
            .map(|f| (text(&f["name"]), text(&f["state"])))
            .collect()
    };
    let shown = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect()
    };
    let control = lab.ask("", 1, &questions[..7]);
    let expected = [
        ("FoldBots", "openOnly"),
        ("top", "openOnly"),
        ("work", "openOnly"),
    ];
    assert_eq!(names(&control[1]), shown(&expected));
    assert_eq!(
        names(&control[2]),
        shown(&[("holds", "free"), ("m", "free")])
    );
    let refused = json!({"answer": "no", "why": {"no": "folder", "problem": "notAllowed"}});
    // In this namespace the programs of the computer are nobody's, so no bot starts here. What refuses
    // it is that, and not its folder's rule.
    for taken in &control[5..] {
        println!("  with no mount: {taken}");
        assert_ne!(*taken, refused);
    }

    let same = "home/work/m/real";
    for (kind, mount) in [
        ("a folder of another place", "mount --bind elsewhere $AT"),
        ("a folder of the home itself", "mount --bind home/top $AT"),
        ("the folder itself", "mount --bind $AT $AT"),
        ("another file system", "mount -t tmpfs lab $AT"),
        (
            "two folders as one",
            "mount -t overlay lab -o lowerdir=elsewhere:home/top $AT",
        ),
    ] {
        let at = |path: &str| mount.replace("$AT", path);
        // What is mounted has the folder the questions name, so that it is there to be found.
        let script = format!(
            "{}\n{}\nmkdir -p {same} 2>/dev/null || true\n{}",
            at("home/work/m"),
            at("home/work/holds/m"),
            at("home/top"),
        );
        let answers = lab.ask(&script, 1, &questions);
        println!("  {kind}: {}", answers[2]);
        assert_eq!(
            names(&answers[1]),
            shown(&[("FoldBots", "openOnly"), ("work", "openOnly")]),
            "{kind}"
        );
        // The folder that holds one is opened, and is no bot's.
        assert_eq!(
            names(&answers[2]),
            shown(&[("holds", "openOnly")]),
            "{kind}"
        );
        for (question, answer) in questions.iter().zip(&answers).skip(3) {
            assert_eq!(*answer, refused, "{kind}: {question:?}");
        }
    }

    // A mount that comes and goes while the node looks: what is in it is never told. While the node holds
    // the folder open the mount is busy, so it is taken away as soon as the node lets go.
    let begun = Instant::now();
    let script = "mkdir -p elsewhere/behind\n(while mount --bind elsewhere home/work/m; do until umount home/work/m 2>/dev/null; do :; done; done) &\ntrap 'kill $!' EXIT";
    let answers = lab.ask(script, 400, &[nothing, folders(Some("work/m"))]);
    let (mut real, mut closed) = (0, 0);
    for answer in answers.iter().skip(1).step_by(2) {
        if *answer == refused {
            closed += 1;
        } else {
            assert_eq!(names(answer), shown(&[("real", "free")]), "{answer}");
            real += 1;
        }
    }
    println!(
        "  one that comes and goes: {real} times the folder, {closed} refused, {:?}",
        begun.elapsed()
    );
    assert!(
        real > 0 && closed > 0,
        "{real} and {closed}: the two never met"
    );

    // The same while bots are asked for: one in a folder that only the mount has is never judged fit.
    // What passes the folder's rule is `notStarted` in this namespace.
    let nothing = Question::Forbid { places: Vec::new() };
    let asked = [nothing, using("work/m/real"), using("work/m/behind")];
    let answers = lab.ask(script, 100, &asked);
    let (mut real, mut closed) = (0, 0);
    for answer in answers.chunks(3) {
        match answer[1]["why"]["no"].as_str() {
            Some("notStarted") => real += 1,
            _ => {
                assert_eq!(answer[1]["why"]["problem"], "notAllowed", "{}", answer[1]);
                closed += 1;
            }
        }
        let behind = answer[2]["why"]["problem"].as_str();
        assert!(
            matches!(behind, Some("missing" | "notAllowed")),
            "{}",
            answer[2]
        );
    }
    println!("  bots asked for meanwhile: {real} times the folder, {closed} refused");
    assert!(real > 0 && closed > 0, "{real} and {closed}");
}
