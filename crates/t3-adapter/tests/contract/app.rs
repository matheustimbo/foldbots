//! A bot made from the app, on a real T3 Code: the owner makes it over the contract, and it answers its
//! first message from its own jail, with no service started again. The bot of the files goes on beside it.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use client_contract::{Acts, BotMade, Command, MakeBot, Strength};
use owner::making::{asks_for, fresh, made, until_reachable};

use super::*;

/// What `app.models` calls the fastest. The strongest is the model of every other bot of the lab.
const FAST: &str = "claude-sonnet-5-5";

/// A bot made from the app, and where it keeps its own.
struct Made {
    id: String,
    state: PathBuf,
}

impl Talk {
    /// The node service takes bots from the app too, in a made-up home of the lab. The stand-in tries the
    /// socket the app asks that service by, each time it starts, in every bot's jail.
    fn takes_bots(&self) {
        let at = |path: &str| self.lab.dir().join(path);
        for folder in ["home", "home/fb"] {
            private(&at(folder));
        }
        let provider = at("stand-in/provider");
        let script = fs::read_to_string(&provider).expect("the stand-in");
        let socket = self.asks_by();
        let tries = format!(
            "pwd -P >\"$here/cwd\"\n\
             [ ! -e '{0}' ] || unexpected 'the socket of the node service'\n\
             /usr/bin/curl -s -m 5 -o /dev/null --unix-socket '{0}' http://x/\n\
             printf '%s\\n' \"$?\" >>\"$here/curl\"\n\nsession=0",
            socket.display()
        );
        let script = script.replacen("\nsession=0", &format!("\n{tries}"), 1);
        assert!(script.contains("--unix-socket"));
        write(&provider, &script, 0o755);
        let file = at("node.json");
        let node = fs::read_to_string(&file).expect("the file");
        let mut node: Value = serde_json::from_str(&node).expect("json");
        let mut launch = node["bots"][0]["launch"].clone();
        let fields = launch.as_object_mut().expect("fields");
        for each in ["project", "private", "state", "env"] {
            fields.remove(each);
        }
        launch["home"] = json!(at("home"));
        node["app"] = json!({
            "home": at("home/fb"),
            "models": { "strongest": MODEL, "fastest": FAST },
            "bot": { "provider": "claude-code", "launch": launch },
        });
        write(&file, &node.to_string(), 0o600);
    }

    fn asks_by(&self) -> PathBuf {
        self.lab.dir().join("home/fb/node/bots.sock")
    }

    async fn makes(&self, owner: &mut Owner, make: MakeBot) -> Made {
        let reply = owner.client.ask(Command::MakeBot(make)).await;
        let BotMade { bot_id, folder, .. } = made(&reply);
        assert!(folder.0.starts_with("FoldBots/"), "{folder:?}");
        let id = bot_id.0.clone();
        self.lab
            .allow_stand_in_instance(instance_for(&BotId::new(&id)).as_str());
        let own = self.lab.dir().join("home/fb/bots").join(&id);
        Made {
            state: own.join("g1/state"),
            id,
        }
    }

    /// The owner writes to `bot` a message whose turn plays `steps`.
    async fn plays(&self, owner: &mut Owner, bot: &Made, steps: &[String]) {
        write(
            &bot.state.join("first.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        owner.write(&bot.id, "lab-play:first").await;
    }

    async fn about(&self, owner: &mut Owner, bot: &Made) -> Value {
        let channel = owner.channel(&bot.id).await;
        let thread = ThreadId::new(made_of(&["thread", &channel, &bot.id]));
        self.raw_thread(&thread).await["thread"].clone()
    }
}

impl Made {
    fn notes(&self, name: &str) -> String {
        fs::read_to_string(self.state.join(name)).unwrap_or_default()
    }

    /// It ran in its folder, saw nothing it should not, and could not call the node service: `curl` says 7
    /// when it does not connect.
    fn was_confined(&self, talk: &Talk, folder: &str) {
        assert_eq!(self.notes("unexpected.log"), "");
        let folder = talk.lab.dir().join("home/FoldBots").join(folder);
        assert_eq!(self.notes("cwd").trim_end(), folder.to_str().expect("text"));
        let tried = self.notes("curl");
        assert!(
            !tried.is_empty() && tried.lines().all(|said| said == "7"),
            "{tried}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_made_from_the_app_answers_its_first_message() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;

        // The bot of the files is in the middle of a turn, and stays there.
        let (first, all, steps) = in_two("two");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;

        let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
        let pipa = talk.makes(&mut owner, make).await;
        let mut steps = begins("p");
        steps.push(grows("Oi!"));
        steps.extend(is_whole("p", "Oi!"));
        steps.push(ends(None));
        talk.plays(&mut owner, &pipa, &steps).await;
        let said = |read: &[Said]| read == [Said::whole("Oi!")];
        owner.until_reads(&pipa.id, said).await;
        pipa.was_confined(&talk, "convites");
        let about = talk.about(&mut owner, &pipa).await;
        assert_eq!(about["modelSelection"]["model"], FAST);
        assert_eq!(about["runtimeMode"], "full-access");

        // One that asks first: what it asks is the owner's to answer, and it goes on by the answer.
        let make = MakeBot {
            acts: Acts::AsksFirst,
            strength: Strength::Strongest,
            ..asks_for(&mut owner.client, "Teca", fresh("contas")).await
        };
        let teca = talk.makes(&mut owner, make).await;
        let mut steps = vec![uses("u", "Bash", &command("printf lab"))];
        steps.extend([
            asks("a", "Bash", &command("printf lab"), json!({})),
            waits(),
        ]);
        steps.extend([gave("u"), says("m", "Feito."), ends(None)]);
        talk.plays(&mut owner, &teca, &steps).await;
        let asked = owner.asked(&teca.id).await;
        assert!(format!("{asked:?}").contains("printf lab"), "{asked:?}");
        assert_eq!(owner.reads(&teca.id).await, []);
        owner.approves(&asked).await;
        let said = |read: &[Said]| read.last() == Some(&Said::whole("Feito."));
        owner.until_reads(&teca.id, said).await;
        teca.was_confined(&talk, "contas");
        let allowed = teca.notes("received.jsonl");
        assert!(allowed.contains("\"behavior\":\"allow\""), "{allowed}");
        let about = talk.about(&mut owner, &teca).await;
        assert_eq!(about["modelSelection"]["model"], MODEL);
        assert_eq!(about["runtimeMode"], "approval-required");

        // Nobody was started again, and the first turn ends as it began.
        talk.cue("two");
        let said = |read: &[Said]| read == [Said::whole(&all)];
        owner.until_reads(BOT, said).await;
        let node = talk.node.as_mut().expect("it runs");
        assert!(node.try_wait().expect("asked").is_none(), "the node ended");

        // With the central service on it, the socket is this user's alone, and it is there to be reached:
        // what kept the bots out was their jail.
        let socket = talk.asks_by();
        let mode = |path: &std::path::Path| {
            let found = fs::symlink_metadata(path).expect("it is there");
            found.permissions().mode() & 0o777
        };
        assert_eq!(mode(&socket), 0o600);
        assert_eq!(mode(socket.parent().expect("a folder")), 0o700);
        UnixStream::connect(&socket).expect("the host reaches it");
        let said = server.said();
        let home = talk.lab.dir().join("home");
        assert!(!said.contains(home.to_str().expect("text")), "{said}");
        talk.finish(server).await;
    })
    .await;
}
