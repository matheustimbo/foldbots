//! A bot goes to another folder while the two real services run over the stand-in T3 Code: it goes on in threads
//! of its own there, which hold no word of before, and what it had not answered goes with it once. The contract
//! suite has a bot asked over the real T3 Code whether it knows a word of before, in `contract/app.rs`.

use client_contract::{Command, FolderChoice, FolderPath, UseFolder};
use owner::making::{fresh, until_reachable};

use super::changing::{With, edit, id, pause, resume};
use super::*;

const SEND: &str = "message.dispatch";
const ARCHIVE: &str = "thread.archive";
const DONE: Duration = Duration::from_millis(700);

fn goes(bot: &str, folder: FolderChoice) -> Command {
    edit(bot, |edit| edit.folder = Some(folder))
}

fn site() -> FolderChoice {
    FolderChoice::Use(UseFolder {
        path: FolderPath("Projetos/site".into()),
    })
}

/// A thread of the bot, as T3 Code has it.
#[derive(Debug)]
struct Seen {
    folder: String,
    title: String,
    archived: bool,
    /// What the owner's messages say, in order.
    asked: Vec<String>,
}

impl With {
    /// The threads of the bot, in the order they were made.
    fn threads(&self, bot: &str) -> Vec<Seen> {
        let made = self.t3().done("thread.create");
        let state = self.t3().state();
        let own = made
            .iter()
            .filter(|made| made["modelSelection"]["instanceId"] == instance(bot).as_str());
        let word = |value: &Value| value.as_str().expect("a word").to_owned();
        own.map(|made| {
            let thread = &state.threads[&word(&made["threadId"])];
            let mut projects = state.projects.iter();
            let project = projects.find(|project| project["id"] == thread.about["projectId"]);
            let asked = thread.messages.iter().filter(|m| m["role"] == "user");
            Seen {
                folder: word(&project.expect("a project")["workspaceRoot"]),
                title: word(&thread.about["title"]),
                archived: !thread.about["archivedAt"].is_null(),
                asked: asked.map(|m| word(&m["text"])).collect(),
            }
        })
        .collect()
    }

    fn at(&self, folder: &str) -> String {
        self.two.lab.at(folder).to_str().expect("a path").to_owned()
    }

    async fn until_archived(&self, n: usize) {
        let archived = |state: &t3::State| {
            let of_kind = state.done.iter().filter(|c| c["type"] == ARCHIVE);
            of_kind.count() == n
        };
        self.t3().until(archived).await;
    }

    async fn stops(self) {
        assert_eq!(self.t3().state().clashes, Vec::<String>::new());
        self.end().await;
    }
}

/// The promise: it works in the other folder, and no word of before is in what T3 Code has there.
#[tokio::test]
async fn a_bot_goes_on_in_a_thread_of_its_own_in_the_other_folder() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.two.talks(&mut with.owner, &pipa, "a secret").await;
    std::fs::write(with.two.lab.at("home/FoldBots/convites/work"), "mine").expect("written");

    // Its words can be there before its turn is over, and a bot at work does not move.
    with.owner.until_it(&pipa, BotActivity::Done).await;
    with.asks(goes(&pipa, site())).await;
    with.until_archived(1).await;
    with.two.until_has(&[(&pipa, "kept")]).await;
    with.two.talks(&mut with.owner, &pipa, "hello").await;
    let threads = with.threads(&pipa);
    let [was, is] = &threads[..] else {
        panic!("not two threads: {threads:?}");
    };
    assert!(was.archived && !is.archived, "{threads:?}");
    assert_eq!(was.folder, with.at("home/FoldBots/convites"));
    assert_eq!(is.folder, with.at("home/Projetos/site"));
    assert_eq!(is.asked, ["hello"]);
    // The folder it left is as it was, and what was said is there to be read.
    let work = std::fs::read(with.two.lab.at("home/FoldBots/convites/work"));
    assert_eq!(work.expect("read"), b"mine");
    let read = [Said::whole("to a secret"), Said::whole("to hello")];
    with.owner.until_reads_just(&pipa, &read).await;

    // On to a third, after a start of the central service.
    with.server.kill().await;
    with.server = with.two.lab.server().await;
    with.owner = Owner::open(with.server.addr()).await;
    until_reachable(&mut with.owner).await;
    with.two.talks(&mut with.owner, &pipa, "still here?").await;
    assert_eq!(with.threads(&pipa).len(), 2);
    with.owner.until_it(&pipa, BotActivity::Done).await;
    with.asks(goes(&pipa, fresh("Outra"))).await;
    with.until_archived(2).await;
    with.two.talks(&mut with.owner, &pipa, "and here?").await;
    let threads = with.threads(&pipa);
    assert_eq!(threads.len(), 3);
    assert_eq!(threads[2].folder, with.at("home/FoldBots/outra"));
    assert_eq!(threads[2].asked, ["and here?"]);
    with.stops().await;
}

/// What T3 Code took and the bot did not answer goes on in the new folder in order, before what waited in the
/// central service. What a pause stopped before is over, and stays so.
#[tokio::test]
async fn what_it_had_not_answered_goes_with_it() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.at_work(&pipa).await;
    with.asks(pause(&pipa)).await;
    with.until_still().await;
    with.owner.write(&pipa, "four").await;
    // Nothing goes to a paused bot, wherever it is.
    with.asks(goes(&pipa, site())).await;
    tokio::time::sleep(DONE).await;
    assert_eq!(with.t3().done(SEND).len(), 3);
    with.asks(resume(&pipa)).await;
    let all = tokio::time::timeout(Duration::from_secs(60), with.t3().until_asked(6));
    all.await.expect("each goes there");
    tokio::time::sleep(DONE).await;
    let threads = with.threads(&pipa);
    assert_eq!(threads.len(), 2);
    assert!(threads[0].archived);
    assert_eq!(threads[1].asked, ["two", "three", "four"]);
    with.stops().await;
}

/// T3 Code took a message and the word of that is lost, so the central service hands it over again. It is the
/// same message by both ways, also when the program is killed between two of the steps.
#[tokio::test]
async fn a_message_on_its_way_is_there_once() {
    for killed in [false, true] {
        let mut with = With::pipa().await;
        let pipa = with.pipa.clone();
        with.t3().hold(SEND, true);
        with.owner.write(&pipa, "one").await;
        with.t3().until(|state| state.holds).await;
        if killed {
            with.t3().hold(ARCHIVE, false);
        }
        // Only one that is not at work goes, and the owner sees this one at work.
        with.asks(pause(&pipa)).await;
        with.asks(goes(&pipa, site())).await;
        with.asks(resume(&pipa)).await;
        if killed {
            with.t3().until(|state| state.holds).await;
            with.server.kill().await;
            with.server = with.two.lab.server().await;
            with.owner = Owner::open(with.server.addr()).await;
            until_reachable(&mut with.owner).await;
        }
        with.until_archived(1).await;
        with.owner.write(&pipa, "two").await;
        with.t3().until_asked(3).await;
        tokio::time::sleep(DONE).await;
        let threads = with.threads(&pipa);
        assert_eq!(threads.len(), 2, "{threads:?}");
        assert_eq!(threads[1].asked, ["one", "two"], "killed: {killed}");
        with.stops().await;
    }
}

/// In a channel it hears nothing that the others had said before it went, also of what waited there for it. What
/// waited in a channel that it left goes nowhere.
#[tokio::test]
async fn in_a_channel_what_the_others_said_stays_behind() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    let festa = with.makes("Festa", &[&pipa, "lia"]).await;
    let casa = with.makes("Casa", &[&pipa, "lia", "teo"]).await;
    with.says(&casa, "who is home?", &[&pipa]).await;
    with.t3().until_asked(1).await;
    with.answers("Pipa · Casa", 1, "I am");
    with.says(&festa, "what do we eat?", &["lia"]).await;
    with.t3().until_asked(2).await;
    with.answers("Lia · Festa", 1, "soup");
    owner::soon(async {
        while with.owner.client.page(&festa, None).await.messages.len() < 2 {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await;
    with.says(&festa, "bring some", &[&pipa]).await;
    assert!(with.t3().until_asked(3).await[2].contains("> soup"));
    with.says(&festa, "and bread", &[&pipa]).await;
    with.t3().until_asked(4).await;
    with.asks(pause(&pipa)).await;
    with.until_still().await;
    with.puts(&casa, &["lia", "teo"]).await;
    with.asks(goes(&pipa, site())).await;
    with.asks(resume(&pipa)).await;
    with.until_archived(2).await;
    tokio::time::sleep(DONE).await;
    let threads = with.threads(&pipa);
    let [left, was, is] = &threads[..] else {
        panic!("not three threads: {threads:?}");
    };
    assert!(was.archived && left.archived && !is.archived, "{threads:?}");
    assert_eq!(left.title, "Pipa · Casa");
    assert_eq!(is.title, "Pipa · Festa");
    assert_eq!(is.folder, with.at("home/Projetos/site"));
    let asked = &is.asked;
    assert_eq!(asked.len(), 2, "{asked:?}");
    for (asked, own) in asked.iter().zip(["bring some", "and bread"]) {
        assert!(
            asked.starts_with("This is the channel \"Festa\"."),
            "{asked}"
        );
        assert!(asked.ends_with(&format!("\n\n{own}")), "{asked}");
        assert!(!asked.contains("soup"), "{asked}");
        assert!(!asked.contains("What was said here"), "{asked}");
    }
    assert_eq!(with.owner.does(&pipa).await, BotActivity::Thinking);
    assert_eq!(id(&pipa).0, pipa);
    with.stops().await;
}
