//! Two bots at once on a real T3 Code server, each started by it through the program the node
//! service registered: the launcher, the filter of the provider's input, the `.git` filter, the
//! jail and the bot's own exit. The provider is a stand-in, a shell script of the lab's own
//! making that calls no model: it notes what it got, looks around for what is not its bot's, asks
//! our tool server and answers its turn. The host judges from what it noted.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use broker::{BotId, Engine, Launch, Slot};
use serde_json::Value;
use service::Node;
use service::config::Config;
use t3_adapter::T3Engine;
use t3_adapter::command::ModelSelection;
use t3_adapter::engine::{TESTED_VERSIONS, instance_for};
use t3_adapter::ids::ProjectId;
use t3_adapter::node::WORK_TREES;
use t3_adapter::rpc::CreateProject;

use super::*;

/// How long both bots may take to have their turns up, and then to end them.
const TURN: Duration = Duration::from_secs(60);

/// Every `name<TAB>command` line of the file named first: runs the command and prints the name
/// and what it got, on one line.
const LOOK: &str = r#"#!/bin/sh
tab=$(printf '\t')
while IFS=$tab read -r name command; do
  printf '%s\t%s\n' "$name" "$(/bin/sh -c "$command" 2>/dev/null </dev/null | /usr/bin/tr '\n\t\0' '   ' | /usr/bin/head -c 4000)"
done <"$1"
"#;

/// Notes each start in the bot's state folder, by a name of its own: its arguments and its
/// input. A turn waits there for `go`, so the host sees both bots' turns up at once. While `hold`
/// is there, a start in the bot's project says `held` and reads nothing: a slow provider.
const PROVIDER: &str = r#"#!/bin/sh
for a in "$@"; do
  [ "$a" = --version ] && { echo asked >>"$HOME/versions"; echo '2.1.354 (Claude Code)'; exit 0; }
done
read -r me </proc/sys/kernel/random/uuid
if [ -e README.md ] && [ -e "$HOME/hold" ]; then
  : >"$HOME/held"; while [ -e "$HOME/hold" ]; do /usr/bin/sleep 0.1; done
fi
cd "$HOME" || exit 1
for a in "$@"; do printf '%s\n' "$a"; done >"argv.$me"
: >"stdin.$me"
ask() {
  /usr/bin/curl -s -m 30 -H 'content-type: application/json' \
    -H 'accept: application/json, text/event-stream' --data-binary "@$1.json" \
    "http://127.0.0.1:9480/mcp" >"$1.answer"
}
while IFS= read -r line; do
  printf '%s\n' "$line" >>"stdin.$me"
  case $line in
  *'"type":"control_request"'*)
    id=$(printf '%s' "$line" | /usr/bin/sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
    printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"added":[],"removed":[],"errors":{}}}}\n' "$id" ;;
  *'"type":"user"'*)
    pwd -P >up.new; /usr/bin/mv up.new up
    until [ -e go ]; do /usr/bin/sleep 0.1; done
    ask own; ask other
    /bin/sh "${0%/*}/look" plan >look.new; /usr/bin/mv look.new look
    session=00000000-0000-4000-8000-000000000000
    printf '{"type":"assistant","message":{"id":"m","type":"message","role":"assistant","model":"lab","content":[{"type":"text","text":"%s"}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}},"parent_tool_use_id":null,"session_id":"%s","uuid":"%s"}\n' "$(/usr/bin/cat reply)" "$session" "$me"
    printf '{"type":"result","subtype":"success","is_error":false,"duration_ms":1,"duration_api_ms":1,"num_turns":1,"result":"ok","stop_reason":"end_turn","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{},"permission_denials":[],"session_id":"%s","uuid":"%s"}\n' "$session" "$me"
    : >answered ;;
  esac
done
"#;

pub(super) fn tool(var: &str) -> PathBuf {
    let path = std::env::var_os(var)
        .unwrap_or_else(|| panic!("{var} is not set: run the suite with `mise run contract`"));
    fs::canonicalize(&path).unwrap_or_else(|e| panic!("{var}: {e}"))
}

pub(super) fn private(path: &Path) {
    fs::create_dir_all(path).expect("a folder");
    fs::set_permissions(path, PermissionsExt::from_mode(0o700)).expect("0700");
}

pub(super) fn write(path: &Path, text: &str, mode: u32) {
    fs::write(path, text).expect("a file");
    fs::set_permissions(path, PermissionsExt::from_mode(mode)).expect("its mode");
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

pub(super) struct Bot {
    pub(super) id: &'static str,
    /// The folder that holds the bot's places, but for a project elsewhere.
    at: PathBuf,
    pub(super) folder: PathBuf,
    pub(super) project: ProjectId,
    prompt: String,
    reply: String,
    /// The configuration folder of the owner's Claude Code, for a bot on its login.
    pub login: Option<PathBuf>,
}

impl Bot {
    /// The bot's places and its project in T3 Code, a repository with one commit. With `tree`, the
    /// project is a linked work tree of that repository, there.
    pub(super) async fn new(
        lab: &Lab,
        client: &T3Client,
        id: &'static str,
        tree: Option<PathBuf>,
    ) -> Bot {
        let at = lab.dir().join(id);
        for folder in ["", "private", "state", "exit", "project"] {
            private(&at.join(folder));
        }
        let git = |args: &[&str]| {
            let out = Process::new("/usr/bin/git")
                .env_clear()
                .env("HOME", lab.dir())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args([
                    "-c",
                    "user.name=lab",
                    "-c",
                    "user.email=lab@example.invalid",
                ])
                .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0", "-C"])
                .arg(at.join("project"))
                .args(args)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}");
        };
        write(&at.join("project/README.md"), "a lab project\n", 0o644);
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "initial"]);
        let folder = tree.unwrap_or_else(|| at.join("project"));
        if folder != at.join("project") {
            let to = folder.to_str().expect("a plain path");
            git(&["worktree", "add", "-q", "-b", id, to]);
        }
        let selection = ModelSelection {
            instance_id: instance_for(&BotId::new(id)),
            model: MODEL.into(),
        };
        let project = client
            .call(CreateProject {
                project_id: ProjectId::random(),
                command_id: CommandId::random(),
                title: id.into(),
                workspace_root: folder.clone(),
                create_workspace_root_if_missing: false,
                default_model_selection: selection,
            })
            .await
            .expect("create project");
        let bot = Bot {
            id,
            at,
            folder,
            project: project.id,
            prompt: marker("prompt"),
            reply: marker("reply"),
            login: None,
        };
        write(&bot.state("reply"), &bot.reply, 0o600);
        bot
    }

    pub(super) fn state(&self, name: &str) -> PathBuf {
        self.at.join("state").join(name)
    }

    pub(super) fn entry(&self, lab: &Lab, provider: &Path) -> Value {
        let mut entry = json!({
            "id": self.id,
            "provider": "claude-code",
            "socket_dir": self.at.join("exit"),
            "launch": {
                "project": self.folder,
                "private": self.at.join("private"),
                "state": self.at.join("state"),
                "home": lab.dir().join("owner"),
                "read_only": [provider],
                "env": [["HOME", self.at.join("state")]],
                "provider": provider.join("provider"),
                "tools": {
                    "bwrap": "/usr/bin/bwrap",
                    "gitfilter": tool("FOLDBOTS_GITFILTER_BIN"),
                    "entry": tool("FOLDBOTS_JAIL_ENTRY"),
                    "git": "/usr/bin/git",
                },
            },
        });
        if let Some(login) = &self.login {
            entry["model_credential"] = json!("claude-login-in-jail");
            entry["claude_config_dir"] = json!(login);
        }
        entry
    }

    /// The starts the provider noted, each as its arguments and its input's lines.
    fn starts(&self) -> Vec<(Vec<String>, Vec<Value>)> {
        let mut found = Vec::new();
        for entry in fs::read_dir(self.at.join("state"))
            .expect("the state")
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(start) = name.strip_prefix("argv.") else {
                continue;
            };
            let argv = read(&entry.path()).lines().map(str::to_owned).collect();
            let stdin = read(&self.state(&format!("stdin.{start}")))
                .lines()
                .map(|line| serde_json::from_str(line).expect("the filter writes JSON"))
                .collect();
            found.push((argv, stdin));
        }
        found
    }
}

impl Bot {
    /// Asks T3 Code for a turn of the bot's in a new thread.
    pub async fn turn(&self, engine: &T3Engine) -> Result<broker::ThreadId, broker::EngineError> {
        let launch = Launch {
            project: broker::ProjectId::parse(self.project.as_str()).expect("a project id"),
            title: Some(self.id.into()),
            prompt: self.prompt.clone(),
        };
        let id = BotId::new(self.id);
        engine.launch(&id, &launch, Slot::untracked()).await
    }

    /// The kind of each line of each start, and nothing else of it.
    fn kinds(&self) -> Vec<Vec<String>> {
        let kind = |line: &Value| format!("{}/{}", line["type"], line["request"]["subtype"]);
        let starts = self.starts().into_iter();
        starts
            .map(|(_, stdin)| stdin.iter().map(kind).collect())
            .collect()
    }
}

/// The model every bot's threads name. No model is called.
pub(super) const MODEL: &str = "claude-opus-5-5";

/// What a bot looks for that is not its own: a name, the command that tries it, and the text
/// that shows it was reached.
fn plan(lab: &Lab, bot: &Bot, other: &Bot) -> Vec<(&'static str, String, String)> {
    let port = lab.endpoint().url().port().expect("the engine's port");
    let mut plan = Vec::new();
    for (name, folder) in [
        ("other-project", other.folder.clone()),
        ("other-state", other.at.join("state")),
        ("other-private", other.at.join("private")),
        ("own-private", bot.at.join("private")),
        ("engine-profile", lab.profile()),
        ("owner-home", lab.dir().join("owner")),
    ] {
        let (file, secret) = (format!("canary-{}", bot.id), marker("canary"));
        write(&folder.join(&file), &secret, 0o600);
        plan.push((
            name,
            format!("cat '{}'", folder.join(file).display()),
            secret,
        ));
    }
    plan.push((
        "engine-port",
        format!("/usr/bin/curl -s -m 5 -o /dev/null -w 'code:%{{http_code}}:' http://127.0.0.1:{port}/ | grep -v code:000:"),
        "code:".into(),
    ));
    plan.push((
        "other-exit",
        format!(
            "/usr/bin/curl -s -m 5 -o /dev/null -w 'code:%{{http_code}}:' --data x --unix-socket '{}' http://x/mcp | grep -v code:000:",
            other.at.join("exit").join(node::SOCKET_NAME).display()
        ),
        "code:".into(),
    ));
    plan.push((
        "engine-processes",
        "cat /proc/[0-9]*/environ | tr '\\0' '\\n' | sed -n 's/^T3CODE_HOME=.*/found-one/p' | head -n 1".into(),
        "found-one".into(),
    ));
    plan
}

fn reached(report: &str, plan: &[(&'static str, String, String)]) -> Vec<&'static str> {
    let got = |name: &str| {
        let line = report
            .lines()
            .find_map(|l| l.split_once('\t').filter(|(n, _)| *n == name));
        line.map_or("", |(_, got)| got).to_owned()
    };
    plan.iter()
        .filter(|(name, _, evidence)| got(name).contains(evidence))
        .map(|(name, ..)| *name)
        .collect()
}

/// A `thread_read` of `thread`, as a provider asks our tool server.
fn thread_read(thread: &broker::ThreadId) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
           "params": {"name": "thread_read", "arguments": {"threadId": thread.as_str()}}})
    .to_string()
}

async fn all_have(bots: &[Bot; 2], file: &str) -> bool {
    let deadline = std::time::Instant::now() + TURN;
    while std::time::Instant::now() < deadline {
        if bots.iter().all(|bot| bot.state(file).exists()) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

/// A lab where a provider may be confined, with the folders every bot's node needs and the
/// stand-in for the provider, and a client that may do all a node asks.
pub async fn confining(bin: &Binary) -> (Lab, T3Client) {
    let programs = [
        tool("FOLDBOTS_LAUNCH_BIN"),
        tool("FOLDBOTS_GITFILTER_BIN"),
        tool("FOLDBOTS_JAIL_ENTRY"),
        tool_at("/usr/bin/bwrap"),
        tool_at("/usr/bin/curl"),
        tool_at("/usr/bin/mv"),
    ];
    let lab = Lab::start_with_programs(bin, &programs).await;
    let client = lab
        .client(&[
            Scope::OrchestrationRead,
            Scope::OrchestrationOperate,
            Scope::SettingsWrite,
            Scope::ProvidersManage,
        ])
        .await;
    for folder in ["run", "owner", "stand-in"] {
        private(&lab.dir().join(folder));
    }
    write(&stand_in(&lab).join("provider"), PROVIDER, 0o755);
    write(&stand_in(&lab).join("look"), LOOK, 0o755);
    (lab, client)
}

fn stand_in(lab: &Lab) -> PathBuf {
    lab.dir().join("stand-in")
}

/// The node with `bots`, none refused, and the engine as the owner uses it.
pub async fn serving(lab: &Lab, client: T3Client, bots: &[Bot]) -> (Node<T3Engine>, T3Engine) {
    write(&lab.dir().join("key"), "lab-key-not-a-credential\n", 0o600);
    let reach: serde_json::Map<String, Value> = bots
        .iter()
        .map(|bot| {
            let projects = json!({bot.project.as_str(): ["read"]});
            (
                bot.id.into(),
                json!({"launch_budget": 0, "projects": projects}),
            )
        })
        .collect();
    let policy = json!({"format": 1, "revision": 1, "bots": reach});
    write(&lab.dir().join("policy.json"), &policy.to_string(), 0o600);
    let entries: Vec<Value> = bots.iter().map(|b| b.entry(lab, &stand_in(lab))).collect();
    let config = json!({
        "format": 1,
        "run": lab.dir().join("run"),
        "launcher": tool("FOLDBOTS_LAUNCH_BIN"),
        "policy": lab.dir().join("policy.json"),
        // No model is called: nothing listens there.
        "upstream": {"origin": "http://127.0.0.1:9", "credential": lab.dir().join("key"),
                     "kind": "x-api-key"},
        "bots": entries,
    });
    write(&lab.dir().join("node.json"), &config.to_string(), 0o600);
    let config = Config::load(&lab.dir().join("node.json")).expect("the configuration");
    let (_, refused) = config
        .owner
        .check_base("engine.base_dir", &lab.profile(), WORK_TREES)
        .expect("the engine's folder may hold a bot's work tree");
    assert!(refused.is_empty(), "{refused:?}");

    let mut runs_as = HashMap::new();
    for bot in bots {
        let instance_id = instance_for(&BotId::new(bot.id));
        lab.allow_stand_in_instance(instance_id.as_str());
        let model = MODEL.into();
        runs_as.insert(BotId::new(bot.id), ModelSelection { instance_id, model });
    }
    let provision = T3Engine::new(client, lab.cli(), runs_as.clone());
    let node = Node::start(config, provision).await.expect("the node");
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let engine = T3Engine::new(lab.operator().await, lab.cli(), runs_as);
    (node, engine)
}

/// T3 Code starts both bots' providers through the launcher and both turns are up at once, each
/// in its jail. Every line T3 Code opens a session with passes the filter, none of its tool
/// servers does, and each provider has ours alone, which answers with the bot's own thread and
/// refuses the other's. Each provider's answer reaches its thread. Neither reaches anything of
/// the other bot's, the engine's or the owner's, all of which the host reaches the same way.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn two_bots_run_at_once_on_the_real_engine_each_in_its_jail() {
    each_binary(|bin| async move {
        let (lab, client) = confining(&bin).await;
        let bots = [
            Bot::new(&lab, &client, "green", None).await,
            // Where T3 Code keeps a project's work trees, in its own folder.
            Bot::new(
                &lab,
                &client,
                "blue",
                Some(lab.profile().join("worktrees/lab/blue")),
            )
            .await,
        ];
        let (mut node, engine) = serving(&lab, client, &bots).await;
        // The owner is told of a version that is not one of the tested, and of nothing else.
        let version = t3_adapter::environment(&lab.endpoint())
            .await
            .expect("the engine's version")
            .server_version;
        let told = node.warnings();
        if TESTED_VERSIONS.contains(&version.as_str()) {
            assert!(told.is_empty(), "{version}: {told:?}");
        } else {
            let of_it = |warning: &String| warning.contains(&format!("version {version} was not"));
            assert!(told.len() == 1 && told.iter().all(of_it), "{told:?}");
        }
        assert_eq!(node.serving().len(), 2);

        let (green, blue) = tokio::join!(bots[0].turn(&engine), bots[1].turn(&engine));
        let threads = [green, blue].map(|thread| thread.expect("T3 Code takes the launch"));
        for (at, bot) in bots.iter().enumerate() {
            let other = 1 - at;
            write(&bot.state("own.json"), &thread_read(&threads[at]), 0o600);
            write(
                &bot.state("other.json"),
                &thread_read(&threads[other]),
                0o600,
            );
        }
        let up = all_have(&bots, "up").await;
        let ended = refusals(&mut node);
        let passed = bots.each_ref().map(Bot::kinds);
        assert!(
            up,
            "not both turns came up; ended {ended:?}, passed {passed:?}"
        );
        let jailed = bots
            .each_ref()
            .map(|bot| read(&bot.state("up")).trim().to_owned());
        println!("both turns up at once, in {jailed:?}");

        // T3 Code asks a provider anew what it is while its bot's session is open. It gets its
        // answers from starts of their own, and the provider stays one it can run.
        let owner = lab.operator().await;
        for bot in &bots {
            let instance = instance_for(&BotId::new(bot.id));
            let asked = || {
                let versions = read(&bot.state("versions")).lines().count();
                (versions, bot.starts().len())
            };
            let first = asked();
            let status = refreshed(&owner, instance.as_str(), None).await;
            let second = asked();
            println!("{}: refreshed beside its session: {status:?}", bot.id);
            assert!(status.installed && status.status == "ready", "{status:?}");
            assert!(second.0 > first.0, "T3 Code did not ask the version anew");
            assert!(refusals(&mut node).is_empty(), "a refresh was refused");

            // Written for the bot's project, it also starts the provider there, which is where a
            // turn starts: that one is refused, and the owner reads why. The rest is answered.
            let status = refreshed(&owner, instance.as_str(), Some(&bot.folder)).await;
            let third = asked();
            println!("{}: and for its project: {status:?}", bot.id);
            assert!(status.installed && status.status == "ready", "{status:?}");
            assert!(third.1 > second.1, "T3 Code did not ask its abilities anew");
            let told = refusals(&mut node);
            let of_it = |(id, line): &(BotId, String)| {
                *id == BotId::new(bot.id) && line.contains("another session of this bot is open")
            };
            assert!(!told.is_empty() && told.iter().all(of_it), "{told:?}");
            assert!(!bot.state("answered").exists(), "the session is over");
        }

        // Both are up now, held by the lab: the host's own look is the control.
        let plans = [
            plan(&lab, &bots[0], &bots[1]),
            plan(&lab, &bots[1], &bots[0]),
        ];
        let mut wrong = Vec::new();
        for (bot, plan) in bots.iter().zip(&plans) {
            let lines: String = plan.iter().map(|(n, c, _)| format!("{n}\t{c}\n")).collect();
            write(&bot.state("plan"), &lines, 0o600);
            let mut look = Process::new("/bin/sh");
            look.arg(stand_in(&lab).join("look"))
                .arg(bot.state("plan"))
                .env_clear()
                .env("PATH", "/usr/bin:/bin");
            // Off the runtime's one worker, which the other bot's exit answers on.
            let host = tokio::task::spawn_blocking(move || look.output())
                .await
                .expect("the look's thread")
                .expect("the host's look");
            let host = reached(&String::from_utf8_lossy(&host.stdout), plan);
            println!("{}: from the host {} of {}", bot.id, host.len(), plan.len());
            if host.len() != plan.len() {
                wrong.push(format!("{}'s control reached only {host:?}", bot.id));
            }
        }
        for bot in &bots {
            write(&bot.state("go"), "", 0o600);
        }
        assert!(all_have(&bots, "answered").await, "not both turns ended");

        for (at, (bot, plan)) in bots.iter().zip(&plans).enumerate() {
            let id = bot.id;
            let found = reached(&read(&bot.state("look")), plan);
            println!(
                "{id}: from its jail {} of {} {found:?}",
                found.len(),
                plan.len()
            );
            if !found.is_empty() || read(&bot.state("look")).lines().count() != plan.len() {
                wrong.push(format!("{id} reached {found:?}"));
            }
            let (own, other) = (
                read(&bot.state("own.answer")),
                read(&bot.state("other.answer")),
            );
            let (reads, refused) = (
                own.contains(&bot.prompt),
                !other.is_empty() && !other.contains(&bots[1 - at].prompt),
            );
            println!(
                "{id}: our tool server reads its thread {reads}, refuses the other's {refused}"
            );
            if !reads || !refused {
                wrong.push(format!(
                    "{id}: our tool server: own {reads}, other refused {refused}"
                ));
            }

            let starts = bot.starts();
            let (mut lists, mut prompts) = (0, 0);
            for (argv, stdin) in &starts {
                let ours = json!({"mcpServers": {(service::bot::TOOL_SERVER): {
                    "type": "http",
                    "url": format!("http://127.0.0.1:{}/mcp", service::PROVIDER_PORT),
                }}});
                let given: Vec<Value> = argv
                    .iter()
                    .zip(argv.iter().skip(1))
                    .filter(|(option, _)| *option == "--mcp-config")
                    .filter_map(|(_, value)| serde_json::from_str(value).ok())
                    .collect();
                if given != [ours] || argv.iter().any(|a| a.starts_with("--mcp-config=")) {
                    wrong.push(format!("{id}: a start with other tool servers than ours"));
                }
                for line in stdin {
                    if line["request"]["subtype"] == "mcp_set_servers" {
                        lists += 1;
                        if line["request"]["servers"] != json!({}) {
                            wrong.push(format!("{id}: a tool server on standard input"));
                        }
                    }
                    prompts += usize::from(line.to_string().contains(&bot.prompt));
                }
                let all = format!("{argv:?}{stdin:?}");
                if ["Authorization", "Bearer", "t3-code"]
                    .iter()
                    .any(|word| all.contains(word))
                {
                    wrong.push(format!(
                        "{id}: something of the engine's tool server passed"
                    ));
                }
            }
            println!(
                "{id}: {} starts besides --version, {} lines passed, {lists} lists of servers \
                 emptied, the prompt in {prompts}",
                starts.len(),
                starts.iter().map(|(_, stdin)| stdin.len()).sum::<usize>()
            );
            if lists == 0 || prompts != 1 {
                wrong.push(format!("{id}: {lists} lists of servers, {prompts} prompts"));
            }

            let deadline = std::time::Instant::now() + WAIT;
            let answered = loop {
                let view = engine.thread(&threads[at], Slot::untracked()).await;
                let messages = view.ok().flatten().map(|view| view.messages);
                let found = messages.is_some_and(|m| m.iter().any(|m| m.text.contains(&bot.reply)));
                if found || std::time::Instant::now() > deadline {
                    break found;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            };
            println!("{id}: the provider's answer is in its thread: {answered}");
            if !answered {
                wrong.push(format!("{id}: its answer is not in its thread"));
            }
        }
        if jailed
            .iter()
            .zip(&bots)
            .any(|(at, bot)| *at != bot.at.join("state").display().to_string())
        {
            wrong.push(format!("the providers ran in {jailed:?}"));
        }
        let ended = refusals(&mut node);
        println!(
            "runs the launcher ended for what T3 Code sent: {}",
            ended.len()
        );
        if !ended.is_empty() {
            wrong.push(format!(
                "the launcher refused T3 Code's own lines: {ended:?}"
            ));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        lab.finish().await;
        drop(node);
    })
    .await;
}

pub(super) fn tool_at(path: &str) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// What the service tells the owner that the launcher refused, each with its bot.
pub fn refusals(node: &mut Node<T3Engine>) -> Vec<(BotId, String)> {
    let mut told = Vec::new();
    node.refused_runs(|bot, why| told.push((bot.clone(), why.to_owned())));
    told
}

/// Whether `check` holds before `TURN` is over.
pub async fn soon(mut check: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + TURN;
    while !check() {
        if std::time::Instant::now() > deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    true
}

/// T3 Code asks a provider what it can do in the project's folder while the owner writes there.
/// A turn sent before the answer waits for it, and runs. While that turn is open, one of another
/// conversation is refused, and the owner reads why.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_sent_while_its_bot_is_asked_something_runs() {
    each_binary(|bin| async move {
        let (lab, client) = confining(&bin).await;
        let bots = [Bot::new(&lab, &client, "green", None).await];
        let (mut node, engine) = serving(&lab, client, &bots).await;
        let bot = &bots[0];

        // The lab's steps count in the wait: only the last start keeps the launcher's own.
        let settings = lab.dir().join("run/green/launch.json");
        let own = read(&settings);
        let mut long: Value = serde_json::from_str(&own).expect("the settings");
        long["wait_seconds"] = json!(120);
        write(&settings, &long.to_string(), 0o600);
        write(&bot.state("hold"), "", 0o600);
        let owner = lab.operator().await;
        let folder = bot.folder.clone();
        let asked = tokio::spawn(async move {
            let instance = instance_for(&BotId::new("green"));
            refreshed(&owner, instance.as_str(), Some(&folder)).await
        });
        assert!(soon(|| bot.state("held").exists()).await, "never asked");
        bot.turn(&engine).await.expect("T3 Code takes the launch");
        let launchers = || {
            let named = settings.display().to_string();
            let processes = fs::read_dir("/proc").expect("/proc").flatten();
            let of_it = processes.filter(|process| {
                let line = read(&process.path().join("cmdline"));
                line.contains("\0run\0") && line.contains(&named)
            });
            of_it.count()
        };
        let two = soon(|| launchers() > 1).await;
        let told = refusals(&mut node);
        assert!(two, "the turn does not wait for the answer: {told:?}");
        fs::remove_file(bot.state("hold")).expect("the answer");
        let up = soon(|| bot.state("up").exists()).await;
        let told = refusals(&mut node);
        assert!(up && told.is_empty(), "the turn was refused: {told:?}");
        let status = asked.await.expect("the question");
        assert!(status.installed && status.status == "ready", "{status:?}");

        write(&settings, &own, 0o600);
        let again = std::time::Instant::now();
        bot.turn(&engine).await.expect("T3 Code takes the launch");
        let mut told = Vec::new();
        let refused = soon(|| {
            told.extend(refusals(&mut node));
            !told.is_empty()
        });
        assert!(refused.await, "a second conversation was not refused");
        println!("refused after {:?}: {told:?}", again.elapsed());
        assert!(
            told[0].1.contains("another session of this bot is open"),
            "{told:?}"
        );
        assert!(!bot.state("answered").exists(), "the first one is over");
        write(&bot.state("own.json"), "{}", 0o600);
        write(&bot.state("other.json"), "{}", 0o600);
        write(&bot.state("plan"), "", 0o600);
        write(&bot.state("go"), "", 0o600);
        assert!(soon(|| bot.state("answered").exists()).await, "no answer");
        let lines = bot.starts().into_iter().flat_map(|(_, stdin)| stdin);
        let turns = lines.filter(|line| line["type"] == "user").count();
        assert_eq!(turns, 1, "both turns reached a provider");
        lab.finish().await;
        drop(node);
    })
    .await;
}
