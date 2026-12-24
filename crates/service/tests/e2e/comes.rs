//! A third bot made, stopped and forgotten while two bots' providers run in their jails: the two
//! answer every call, and the third runs in a jail of its own over places the node made.

use std::fs::File;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;

use broker::Provision;
use node_protocol::Choice;
use rustix::process::Signal;
use serde_json::{Value, json};
use service::Node;
use service::app::Make;
use service::config::Config;
use service::records::Publishes;

use crate::jailprobe::lab::Lab as ProbeLab;
use crate::labnet::{RemoteEngine, engine_calls, registered};
use crate::lifecycle::decoys;
use crate::world::{
    BWRAP, Bot, GIT, INSIDE, World, decoy_status, eventually, git, kill_group, next_decoy_outcome,
    nonce, private, this_exe, tool,
};

/// `serve-app CONFIG ENGINE`: the node, which takes one step a line from its standard input, as
/// `STEP BOT FOLDER`, the folder from the home on, and says each answer on its standard error.
pub fn serve(args: &[String]) {
    let engine = RemoteEngine {
        addr: args[1].parse().expect("the lab engine's address"),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let start = Node::start(Config::load(Path::new(&args[0])).unwrap(), engine);
    let mut node = runtime.block_on(start).unwrap();
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    eprintln!("foldbots-node: ready");
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let answer = runtime.block_on(step(&mut node, &line));
        eprintln!("{line}: {answer}");
    }
}

async fn step<E: broker::Engine + Provision>(node: &mut Node<E>, line: &str) -> String {
    let words: Vec<&str> = line.split(' ').collect();
    let bot = words[1];
    let answer = match words[0] {
        "make" => {
            let ask = Make {
                bot: bot.into(),
                generation: 1,
                folder: Choice::Use {
                    path: words[2].into(),
                },
                publishes: Publishes::AsksToSend,
            };
            node.make(ask).await.map(|_| ())
        }
        "keep" => node.keep(bot, 1).await,
        "stop" => node.stop(bot, 1).await,
        "forget" => node.forget(bot, 1).await,
        other => panic!("no step {other}"),
    };
    answer.map_or_else(|no| no.to_string(), |()| "done".into())
}

/// A folder removed at the end. The app's home stands beside the lab's root, whose path would leave
/// no room for a socket's, in a folder closed to others, as the node wants it. That folder is in the
/// suite's temporary one, which `scripts/node.sh` clears when a test does not get to its end.
pub struct Home(PathBuf);

impl Home {
    pub fn new() -> Home {
        let home = Home(std::env::temp_dir().join(format!("fb{}", std::process::id())));
        private(&home.0);
        private(&home.path());
        private(&home.owner());
        home
    }

    pub fn path(&self) -> PathBuf {
        self.0.join("app")
    }

    /// The owner's home, where the bots' folders are.
    pub fn owner(&self) -> PathBuf {
        self.0.join("owner")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Asks the node for `line` and waits for its answer.
fn ask(world: &mut World, line: &str) -> String {
    let before = world.log().len();
    let input = world.service.as_mut().unwrap().stdin.as_mut().unwrap();
    writeln!(input, "{line}").unwrap();
    let mut answer = None;
    let answered = eventually(Duration::from_secs(60), || {
        let log = world.log();
        answer = log[before..]
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{line}: ")).map(str::to_owned));
        answer.is_some()
    });
    assert!(answered, "no answer to {line}: {}", world.log());
    answer.unwrap()
}

/// The third bot: its own project, `folder` of the owner's home, and what stands for its provider. Its
/// places are the node's.
pub fn third(home: &Home, folder: &str, orders: PathBuf) -> Bot {
    let mut lab = ProbeLab::new();
    lab.project = home.owner().join(folder);
    let home = home.path();
    let own = home.join("bots/tan/g1");
    lab.state = own.join("state");
    lab.exit = own.join("exit");
    Bot {
        name: "tan".into(),
        other: "green".into(),
        lab,
        private: own.join("private"),
        program: PathBuf::new(),
        orders,
    }
}

/// `folder` as a repository of the owner's with what is in it.
pub fn commit_all(folder: &Path, home: &Path) {
    git(folder, home, &["init", "-q", "-b", "main"]);
    git(folder, home, &["add", "-A"]);
    git(folder, home, &["commit", "-q", "-m", "initial"]);
}

pub fn take_bots(world: &World, home: &Home, orders: &Path) {
    let path = world.config_path();
    let mut config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    config["app"] = json!({
        "home": home.path(),
        "models": {"strongest": "lab-model", "fastest": "lab-model"},
        "bot": {"provider": "claude-code", "launch": {
            "inside": INSIDE,
            "home": home.owner(),
            "read_only": [this_exe(), orders],
            "provider": orders.join("provider"),
            "label": format!("{}app", crate::world::lab_prefix()),
            "tools": {
                "bwrap": BWRAP,
                "gitfilter": tool("FOLDBOTS_GITFILTER_BIN"),
                "entry": tool("FOLDBOTS_JAIL_ENTRY"),
                "git": GIT,
            },
        }},
    });
    std::fs::write(&path, config.to_string()).unwrap();
}

pub fn a_third_bot_comes_and_goes() {
    let mut world = World::new(["green", "blue"]);
    assert!(world.stop_service(Signal::TERM).success());
    let kept = Home::new();
    let home = kept.path();
    let orders = world.root.join("orders-app");
    private(&orders);
    let mut tan = third(&kept, "Projetos/tan", orders.clone());
    std::fs::create_dir_all(&tan.lab.project).unwrap();
    std::fs::write(tan.lab.project.join("README.md"), "tan's project\n").unwrap();
    commit_all(&tan.lab.project, &tan.lab.home);
    take_bots(&world, &kept, &orders);
    world.start_taking_bots();

    let mut children = decoys(&world);
    let counts = |world: &World| -> Vec<u64> {
        world
            .bots
            .iter()
            .map(|bot| decoy_status(bot).unwrap().0)
            .collect()
    };
    let before = counts(&world);
    let make = "make tan Projetos/tan";
    let record = home.join("node/bots/tan.json");
    for round in 1..=2 {
        assert_eq!(ask(&mut world, make), "done");
        assert_eq!(ask(&mut world, "keep tan"), "done");
        tan.program = registered(&world.engine, "tan").expect("its program");
        let mut decoy = running(&tan);
        // Its exit answers it, and it reads no project of anyone's.
        assert_eq!(next_decoy_outcome(&tan), "refused");
        assert_eq!(ask(&mut world, "stop tan"), "done");
        let cut = next_decoy_outcome(&tan);
        assert!(
            cut != "refused" && cut != "ok",
            "stopped, it was answered: {cut}"
        );
        let stays = ask(&mut world, "forget tan");
        assert!(stays.contains("still runs"), "{stays}");
        assert!(tan.lab.state.exists() && record.exists());
        kill_group(decoy.id());
        let _ = decoy.wait();
        // What is left of its session ends after the launcher does, and lets go of the lock then.
        let lock = File::open(launch::settings::Private::at(&tan.private).lock()).unwrap();
        let ended = eventually(Duration::from_secs(60), || lock.try_lock().is_ok());
        assert!(ended, "the session did not end");
        drop(lock);
        assert_eq!(ask(&mut world, "forget tan"), "done");
        assert!(!home.join("bots/tan").exists() && tan.lab.project.join("README.md").exists());
        assert!(!record.exists(), "its record");
        assert!(!tan.program.parent().unwrap().exists(), "its folder in run");
        let calls = engine_calls(&world.engine);
        let last = calls.iter().rfind(|(_, bot, _)| bot == "tan").unwrap();
        assert_eq!(last.0, "unregister", "the engine still has it");
        let outcomes: Vec<String> = world.bots.iter().map(next_decoy_outcome).collect();
        println!("  round {round}: tan stopped: {cut}; then: {stays}; the two: {outcomes:?}");
        println!("    forgotten: its places, record, folder in run and registration are gone");
    }
    let after = counts(&world);
    let failed: Vec<Vec<String>> = world
        .bots
        .iter()
        .map(crate::world::decoy_failures)
        .collect();
    println!("  calls of the two: {before:?} to {after:?}, not answered: {failed:?}");
    assert!(failed.iter().all(Vec::is_empty), "{failed:?}");
    for child in &mut children {
        assert!(
            child.try_wait().unwrap().is_none(),
            "a running provider ended"
        );
        kill_group(child.id());
        let _ = child.wait();
    }
    drop(world.service.as_mut().unwrap().stdin.take());
    let status = world.service.take().unwrap().wait().unwrap();
    assert!(status.success(), "{status}: {}", world.log());
}

fn running(bot: &Bot) -> Child {
    let mark = format!("decoy-mark-{}", nonce());
    let said = bot.lab.root.join("said");
    let child = bot
        .command(&["calling-decoy", &bot.name, &mark])
        .stdout(Stdio::null())
        .stderr(File::create(&said).unwrap())
        .process_group(0)
        .spawn()
        .unwrap();
    let started = eventually(Duration::from_secs(60), || decoy_status(bot).is_some());
    let said = std::fs::read_to_string(&said).unwrap();
    assert!(started, "{}'s decoy did not start: {said}", bot.name);
    child
}
