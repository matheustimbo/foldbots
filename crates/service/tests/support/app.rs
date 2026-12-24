//! A lab node that takes bots from the app, and what its tests ask of it.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use node_protocol::Choice;
use serde_json::{Value, json};
use service::app::{Limit, Make, No};
use service::config::Config;
use service::folders::Unfit;
use service::records::{Publishes, State};
use service::{Node, StartError};

use super::*;

pub const LOGIN: &str = "claude-login-in-jail";

/// Longer than any step takes.
const ROOMY: Duration = Duration::from_secs(600);

/// `config`, with time for each step that a loaded computer does not run out of. A test of the time a
/// step has gives its own.
pub fn unhurried(mut config: Config) -> Config {
    if let Some(app) = &mut config.app {
        app.within = ROOMY;
    }
    config
}

/// The limit of a step whose time is not what the test is of.
pub fn roomy() -> Limit {
    Limit::within(ROOMY)
}

/// A lab whose configuration takes bots from the app. Its root is the owner's home.
pub struct App {
    pub lab: Lab,
    pub file: Value,
    /// The folder of the home that holds the node's records and those bots' places.
    pub own: &'static str,
}

impl App {
    /// With the file's bots `bots`, each on the lab's key.
    pub fn new(bots: &[&str]) -> App {
        App::with_own("fb", bots)
    }

    /// [`App::new`], with `own` for the folder of the node's records and places.
    pub fn with_own(own: &'static str, bots: &[&str]) -> App {
        let lab = Lab::new();
        private(&lab.root.join(own));
        let bots = bots.iter().map(|bot| lab.bot(bot)).collect();
        let mut file = lab.file(bots, "http://127.0.0.1:9");
        file["app"] = json!({
            "home": lab.root.join(own),
            "never": [lab.root.join("never")],
            "models": {"strongest": "one", "fastest": "two"},
            "bot": {"provider": "claude-code", "launch": {
                "home": lab.root,
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git",
                          "fusermount": "/usr/bin/true"},
            }},
        });
        App { lab, file, own }
    }

    /// The mould's bots on a made-up login of the owner's.
    pub fn on_login(mut self) -> App {
        let folder = self.lab.root.join(".claude");
        std::fs::create_dir_all(&folder).unwrap();
        let login = folder.join(".credentials.json");
        let text = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-MADE-UP",
                                            "refreshToken": "sk-ant-ort01-MADE-UP"}});
        std::fs::write(&login, text.to_string()).unwrap();
        std::fs::set_permissions(&login, PermissionsExt::from_mode(0o600)).unwrap();
        self.file["app"]["bot"]["model_credential"] = json!(LOGIN);
        self
    }

    /// The configuration, with [`unhurried`] steps.
    pub fn config(&self) -> Config {
        unhurried(self.lab.config(&self.file))
    }

    pub async fn try_start(&self, engine: &LabEngine) -> Result<Node<LabEngine>, StartError> {
        Node::start(self.config(), engine.clone()).await
    }

    pub async fn start(&self, engine: &LabEngine) -> Node<LabEngine> {
        self.try_start(engine).await.unwrap()
    }

    /// An ordinary folder of the owner's to work in.
    pub fn folder(&self, name: &str) -> PathBuf {
        let folder = self.lab.root.join("work").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    pub fn ask(&self, bot: &str) -> Make {
        self.ask_in(bot, &self.folder(bot))
    }

    pub fn ask_in(&self, bot: &str, folder: &Path) -> Make {
        Make {
            bot: bot.into(),
            generation: 1,
            folder: self.there(folder),
            publishes: Publishes::AsksToSend,
        }
    }

    /// `folder` of the home, as the app names it.
    pub fn there(&self, folder: &Path) -> Choice {
        let folder = folder.strip_prefix(&self.lab.root).unwrap_or(folder);
        Choice::Use {
            path: folder.to_str().unwrap().into(),
        }
    }

    pub fn ask_fresh(&self, bot: &str, name: &str) -> Make {
        Make {
            folder: Choice::Fresh { name: name.into() },
            ..self.ask_in(bot, Path::new("x"))
        }
    }

    pub fn record(&self, bot: &str) -> PathBuf {
        self.lab
            .root
            .join(self.own)
            .join(format!("node/bots/{bot}.json"))
    }

    pub fn places(&self, bot: &str) -> PathBuf {
        self.lab.root.join(self.own).join("bots").join(bot)
    }

    pub fn socket(&self, bot: &str) -> PathBuf {
        self.places(bot).join("g1/exit").join(node::SOCKET_NAME)
    }

    pub fn read(&self, bot: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.record(bot)).unwrap()).unwrap()
    }

    /// Writes `record` over the bot's, as no step would.
    pub fn write(&self, bot: &str, record: &str) {
        private(&self.lab.root.join(self.own).join("node"));
        private(&self.lab.root.join(self.own).join("node/bots"));
        std::fs::write(self.record(bot), record).unwrap();
        std::fs::set_permissions(self.record(bot), PermissionsExt::from_mode(0o600)).unwrap();
    }

    /// A kept record of `bot` in `folder`, with its places, as an earlier node left them.
    pub fn kept(&self, bot: &str, folder: &Path) {
        self.write(bot, &self.text(bot, folder, "asksToSend", &json!("kept")));
        private(&self.lab.root.join(self.own).join("bots"));
        for at in ["", "g1", "g1/private", "g1/state"] {
            private(&self.places(bot).join(at));
        }
    }

    pub fn text(&self, bot: &str, folder: &Path, publishes: &str, state: &Value) -> String {
        json!({"format": 1, "bot": bot, "state": state,
               "now": {"generation": 1, "folder": folder, "made": false, "publishes": publishes}})
        .to_string()
    }

    /// Nothing of `bot` is anywhere.
    pub fn gone(&self, bot: &str, engine: &LabEngine) {
        assert!(!self.record(bot).exists(), "{bot}'s record");
        assert!(!self.places(bot).exists(), "{bot}'s places");
        assert!(
            !self.lab.root.join("run").join(bot).exists(),
            "{bot}'s run folder"
        );
        assert!(
            !engine.registered().contains_key(bot),
            "{bot}'s registration"
        );
    }
}

/// Whether `bot` of the file answers with what its own project says.
pub async fn answers(app: &App, bot: &str) -> bool {
    let args = json!({"threadId": format!("t-p-{bot}")});
    let answer = tool(&app.lab.socket(bot), "thread_read", args).await;
    text(&answer).contains(&format!("secret of p-{bot}"))
}

/// Whether the bot from the app has an exit that answers, and reads nothing of the owner's.
pub async fn answers_with_nothing(app: &App, bot: &str) -> bool {
    let answer = tool(
        &app.socket(bot),
        "thread_read",
        json!({"threadId": "t-p-a"}),
    )
    .await;
    answer.status == 200 && !answer.body.contains("secret of")
}

pub fn why(node: &Node<LabEngine>, bot: &str) -> String {
    let listed = node.list();
    let listed = listed.iter().find(|l| l.bot == bot).expect("it is listed");
    let why = listed.runs.clone().expect_err("it does not run");
    why.to_string()
}

/// Why `answer` refuses a folder, when it does.
pub fn unfit<T: std::fmt::Debug>(answer: &Result<T, No>) -> &str {
    match answer {
        Err(No::Folder(Unfit { why, .. })) => why,
        _ => panic!("no refusal of a folder: {answer:?}"),
    }
}

pub fn state(node: &Node<LabEngine>, bot: &str) -> State {
    let listed = node.list();
    let listed = listed.iter().find(|l| l.bot == bot).expect("it is listed");
    listed.record.clone().expect("a record").state
}

pub fn refusal(node: &Node<LabEngine>, bot: &str) -> String {
    let found = node.refused().iter().find(|r| r.bot == bot);
    found.map(|r| r.reason.clone()).unwrap_or_default()
}
