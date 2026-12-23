//! A bot on the owner's Claude Code login, a made-up one, on a real T3 Code server: T3 Code finds
//! a provider it can run, a turn with no login to give it starts nothing and the owner is told
//! why, and the next turn after the owner signed in runs.

use broker::BotId;
use t3_adapter::engine::instance_for;

use super::confined::{Bot, confining, private, refusals, serving, soon, write};
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_on_the_owners_login_runs_once_the_owner_is_signed_in() {
    each_binary(|bin| async move {
        let (lab, client) = confining(&bin).await;
        let folder = lab.dir().join("owners-claude");
        private(&folder);
        let file = folder.join(".credentials.json");
        let login = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-MADE-UP",
            "refreshToken": "sk-ant-ort01-MADE-UP"}});
        let sign_in = || write(&file, &login.to_string(), 0o600);
        sign_in();
        let mut green = Bot::new(&lab, &client, "green", None).await;
        green.login = Some(folder);
        let bots = [green];
        let (mut node, engine) = serving(&lab, client, &bots).await;
        let bot = &bots[0];

        // T3 Code asks a provider what it is outside the bot's project, which needs no login. What
        // it asks in the project starts the provider where a turn would run, so that start is held
        // to the login as a turn is. The provider stays one T3 Code can run.
        std::fs::remove_file(&file).expect("sign out");
        let owner = lab.operator().await;
        let instance = instance_for(&BotId::new(bot.id));
        let no_login = |told: &[(BotId, String)]| {
            let of_it = |(_, why): &(BotId, String)| why.contains("is not there: sign in");
            !told.is_empty() && told.iter().all(of_it)
        };
        let status = refreshed(&owner, instance.as_str(), None).await;
        assert!(status.installed && status.status == "ready", "{status:?}");
        let told = refusals(&mut node);
        assert!(told.is_empty(), "{told:?}");
        let status = refreshed(&owner, instance.as_str(), Some(&bot.folder)).await;
        assert!(status.installed && status.status == "ready", "{status:?}");
        let told = refusals(&mut node);
        assert!(no_login(&told), "{told:?}");

        bot.turn(&engine).await.expect("T3 Code takes the launch");
        let mut told = Vec::new();
        let refused = soon(|| {
            told.extend(refusals(&mut node));
            !told.is_empty()
        });
        assert!(refused.await, "a turn with no login was not refused");
        println!("with no login: {told:?}");
        assert!(no_login(&told), "{told:?}");
        assert!(!bot.state("up").exists(), "the turn reached a provider");

        sign_in();
        bot.turn(&engine).await.expect("T3 Code takes the launch");
        let up = soon(|| bot.state("up").exists()).await;
        assert!(up, "no turn after signing in: {:?}", refusals(&mut node));
        lab.finish().await;
        drop(node);
    })
    .await;
}
