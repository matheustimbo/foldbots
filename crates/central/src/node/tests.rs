//! Against a node the test plays on a real socket: what goes on it, in which order, and what each answer
//! comes to. The two real services meet in the tests of the crate that has the engine.

use super::*;
use client_contract::{FreshFolder, NewFolderName, UseFolder};
use node_protocol::{FolderProblem as Problem, Placed, Recorded, State as Word};
use serde_json::json;
use tokio::io::Lines;
use tokio::net::UnixListener;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

const LONG: Duration = Duration::from_secs(30);

/// One question, and where its answer goes. Dropped, the connection ends with no answer.
type Heard = (Question, mpsc::Sender<String>);

/// A node that hands the test each question.
struct Played {
    heard: mpsc::UnboundedReceiver<Heard>,
    runs: tokio::task::JoinHandle<()>,
}

impl Played {
    fn new(socket: &Path) -> Self {
        std::fs::remove_file(socket).ok();
        let listener = UnixListener::bind(socket).expect("bound");
        let (ask, heard) = mpsc::unbounded_channel();
        // The connections end with it, as at a kill.
        let runs = tokio::spawn(async move {
            let mut open = JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                open.spawn(converse(stream, ask.clone()));
            }
        });
        Self { heard, runs }
    }

    async fn hears(&mut self) -> Heard {
        let heard = timeout(LONG, self.heard.recv()).await;
        heard.expect("nothing is asked").expect("it runs")
    }

    /// Hears a question, answers so, and gives it.
    async fn answers(&mut self, answer: Answer) -> Question {
        let (question, to) = self.hears().await;
        let answer = serde_json::to_string(&answer).expect("an answer");
        to.send(answer).await.expect("somebody waits");
        question
    }

    async fn is_told(&mut self) {
        let asked = self.answers(Answer::Done).await;
        assert!(matches!(asked, Question::Forbid { .. }), "{asked:?}");
    }

    fn heard_nothing(&mut self) {
        let heard = self.heard.try_recv().map(|(question, _)| question);
        assert_eq!(heard.ok(), None);
    }

    async fn dies(self) {
        self.runs.abort();
        self.runs.await.ok();
    }
}

async fn converse(stream: UnixStream, ask: mpsc::UnboundedSender<Heard>) {
    let (read, mut write) = stream.into_split();
    let mut lines: Lines<_> = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let question = Question::read(line.as_bytes()).expect("a question the node knows");
        let (to, mut answer) = mpsc::channel(1);
        ask.send((question, to)).ok();
        let Some(answer) = answer.recv().await else {
            return;
        };
        write.write_all((answer + "\n").as_bytes()).await.ok();
    }
}

struct World {
    _lab: tempfile::TempDir,
    socket: PathBuf,
    node: Node,
}

fn world() -> World {
    let lab = tempfile::tempdir().expect("a folder");
    let socket = lab.path().join("bots.sock");
    let at = NodeAt {
        socket: socket.clone(),
        home: "/home/ana".into(),
        closed: vec!["/home/ana/.config/session".into(), "/srv/store".into()],
    };
    let node = Node::new(at, vec!["/srv/store".into(), "/srv/central.json".into()]);
    World {
        _lab: lab,
        socket,
        node,
    }
}

impl World {
    /// With a node that was told.
    async fn near() -> (Self, Played) {
        let world = world();
        let mut played = Played::new(&world.socket);
        played.is_told().await;
        world.until(true).await;
        (world, played)
    }

    async fn until(&self, is: bool) {
        let mut near = self.node.near();
        let came = timeout(LONG, near.wait_for(|near| *near == is)).await;
        came.expect("it stays").expect("watched");
    }

    fn told(&self) -> Vec<String> {
        lock(&self.node.link.told).iter().cloned().collect()
    }

    /// What `asked` comes to when the node answers so.
    async fn comes_to<'a, T>(
        &'a self,
        played: &mut Played,
        asked: Asked<'a, T>,
        answer: Answer,
    ) -> Result<T, Away> {
        tokio::join!(asked, played.answers(answer)).0
    }
}

fn at() -> BotAt {
    BotAt {
        bot: BotId("b".into()),
        generation: 1,
    }
}

fn in_the_node() -> node_protocol::BotAt {
    node_protocol::BotAt {
        bot: "b".into(),
        generation: 1,
    }
}

fn a_bot() -> Make {
    Make {
        at: at(),
        folder: FolderChoice::Use(UseFolder {
            path: FolderPath("Projetos/cartazes".into()),
        }),
        publishes: Publishes::AsksToSend,
    }
}

fn no(why: No) -> Answer {
    Answer::No { why }
}

fn stands(bot: &str, state: Option<Word>) -> node_protocol::Standing {
    node_protocol::Standing {
        bot: bot.into(),
        recorded: state.map(|state| Recorded {
            generation: 1,
            state,
            folder: Some("a/b".into()),
            publishes: node_protocol::Publishes::AsksToSend,
        }),
        stands: None,
    }
}

/// Rule 1: it is near once the node took the places, and nothing is asked before.
#[tokio::test]
async fn nothing_is_asked_before_the_node_took_what_is_forbidden() {
    let world = world();
    assert_eq!(world.node.make(a_bot()).await, Err(Away), "no socket");
    let mut played = Played::new(&world.socket);
    for refused in [No::TooLong, No::Unfinished, No::NoApp, No::NotUnderstood] {
        let asked = played.answers(no(refused.clone())).await;
        let places = [
            "/srv/store",
            "/srv/central.json",
            "/home/ana/.config/session",
        ];
        let places = places.map(str::to_owned).into();
        assert_eq!(asked, Question::Forbid { places });
        assert!(!*world.node.near().borrow(), "{refused:?}");
        assert_eq!(world.node.make(a_bot()).await, Err(Away));
        assert_eq!(world.node.list().await, Err(Away));
    }
    played.is_told().await;
    world.until(true).await;
    played.heard_nothing();
}

/// Rule 2: a node that comes back was told nothing. It is away until it was told again.
#[tokio::test]
async fn a_node_that_starts_again_is_away_until_it_is_told_again() {
    let (world, played) = World::near().await;
    let mut near = world.node.near();
    near.mark_unchanged();
    played.dies().await;
    world.until(false).await;
    let mut played = Played::new(&world.socket);
    let (asked, to) = played.hears().await;
    assert!(matches!(asked, Question::Forbid { .. }), "{asked:?}");
    assert_eq!(world.node.make(a_bot()).await, Err(Away));
    to.send(r#"{"answer":"done"}"#.into()).await.expect("waits");
    world.until(true).await;
    assert!(near.has_changed().expect("watched"));
}

/// Rule 3: also one whose end was not seen yet.
#[tokio::test]
async fn a_node_that_says_it_was_not_told_is_told_again() {
    let (world, mut played) = World::near().await;
    let asked = world.node.make(a_bot());
    let came = world.comes_to(&mut played, asked, no(No::ForbidFirst));
    assert_eq!(came.await, Err(Away));
    played.is_told().await;
    world.until(true).await;
}

/// Two questions can hear it of one node. The second word is of before it was told, and takes nobody away.
#[tokio::test]
async fn a_node_that_says_so_twice_is_told_again_once() {
    let (world, mut played) = World::near().await;
    let other = BotAt {
        bot: BotId("c".into()),
        ..at()
    };
    let (made, kept, ()) = tokio::join!(world.node.make(a_bot()), world.node.keep(other), async {
        let (_, first) = played.hears().await;
        let (_, second) = played.hears().await;
        let says = serde_json::to_string(&no(No::ForbidFirst)).expect("json");
        first.send(says.clone()).await.expect("waits");
        let (asked, told) = played.hears().await;
        assert!(matches!(asked, Question::Forbid { .. }), "{asked:?}");
        second.send(says).await.expect("waits");
        // Heard before the node took the places.
        tokio::time::sleep(Duration::from_millis(200)).await;
        told.send(r#"{"answer":"done"}"#.into())
            .await
            .expect("waits");
    });
    assert_eq!((made, kept), (Err(Away), Err(Away)));
    world.until(true).await;
    let more = timeout(Duration::from_millis(500), played.hears()).await;
    assert!(more.is_err(), "{:?}", more.map(|(asked, _)| asked));
    assert!(*world.node.near().borrow());
}

/// Rules 3, 4 and 7 at `make`: what each answer comes to, and whether the terminal hears the node's word.
#[tokio::test]
async fn what_each_refusal_to_make_a_bot_comes_to() {
    let folder = |problem, bot: Option<&str>| {
        let bot = bot.map(|bot| BotId(bot.into()));
        Ok(Err(NotMade::Folder { problem, bot }))
    };
    let cannot = || folder(FolderProblem::CannotWork, None);
    let is = |state| Ok(Err(NotMade::IsThere(state)));
    let refused = |problem, bot: Option<&str>| No::Folder {
        problem,
        bot: bot.map(str::to_owned),
    };
    let in_state = |state| No::InState { state };
    let (world, mut played) = World::near().await;
    for (says, comes_to, on_the_terminal) in [
        (No::TooLong, Err(Away), false),
        (No::Unfinished, Err(Away), false),
        (No::NotStarted, Err(Away), true),
        (No::NoApp, Err(Away), true),
        (No::InFile, cannot(), true),
        (No::Unreadable, cannot(), true),
        (No::NotOffered, cannot(), true),
        (No::NotUnderstood, cannot(), true),
        (No::NoSuchBot, cannot(), true),
        (No::CannotGoBack, cannot(), true),
        (in_state(Word::Held), is(State::Held), false),
        (in_state(Word::Kept), is(State::Kept), false),
        (in_state(Word::Changing), is(State::Changing), false),
        (in_state(Word::Leaving), is(State::Leaving), false),
        (in_state(Word::Forgetting), is(State::Leaving), false),
        (No::Full, Ok(Err(NotMade::Full)), false),
        (
            No::LoginMayNotPublish,
            Ok(Err(NotMade::LoginMayNotPublish)),
            false,
        ),
        (
            refused(Problem::TakenByBot, Some("c")),
            folder(FolderProblem::TakenByBot, Some("c")),
            false,
        ),
        (
            refused(Problem::Missing, None),
            folder(FolderProblem::Missing, None),
            false,
        ),
        (
            refused(Problem::Exists, None),
            folder(FolderProblem::Exists, None),
            false,
        ),
        (
            refused(Problem::TopFolder, None),
            folder(FolderProblem::TopFolder, None),
            false,
        ),
        (
            refused(Problem::NotAllowed, None),
            folder(FolderProblem::NotAllowed, None),
            false,
        ),
        (
            refused(Problem::OthersCanWrite, None),
            folder(FolderProblem::OthersCanWrite, None),
            false,
        ),
        (refused(Problem::CannotWork, None), cannot(), false),
    ] {
        lock(&world.node.link.told).clear();
        let asked = world.node.make(a_bot());
        let came = world.comes_to(&mut played, asked, no(says.clone())).await;
        assert_eq!(came, comes_to, "{says:?}");
        let line = format!("b make {}", word(&says));
        let lines = on_the_terminal.then_some(line);
        assert_eq!(world.told(), Vec::from_iter(lines), "{says:?}");
        played.heard_nothing();
    }
}

/// Rule 3: a step that was cut, or could not be undone at once, leaves the bot on its way out. The node goes on
/// with that when it is asked to, and until it is gone the bot cannot be made. That is no refusal of the bot.
#[tokio::test]
async fn a_bot_whose_first_try_is_still_being_undone_is_taken_back_and_asked_for_again() {
    let (world, mut played) = World::near().await;
    for undone in [Answer::Done, no(No::Unfinished)] {
        let undoing = no(No::InState {
            state: Word::Undoing,
        });
        let (came, ()) = tokio::join!(world.node.make(a_bot()), async {
            let asked = played.answers(undoing).await;
            assert!(matches!(asked, Question::Make { .. }), "{asked:?}");
            let next = played.answers(undone.clone()).await;
            assert_eq!(next, Question::TakeBack(in_the_node()));
        });
        assert_eq!(came, Err(Away), "{undone:?}");
        played.heard_nothing();
    }
}

/// One that did not start is made and undone each time, so it is not asked for in a hurry.
#[tokio::test]
async fn a_bot_that_did_not_start_is_asked_for_after_a_while() {
    let (world, mut played) = World::near().await;
    let begun = Instant::now();
    let asked = world.node.make(a_bot());
    let came = world.comes_to(&mut played, asked, no(No::NotStarted));
    assert_eq!(came.await, Err(Away));
    assert!(begun.elapsed() >= NOT_STARTED_EVERY);
}

/// Rule 4: the state of a bot that is there in another way is read, and never made up.
#[tokio::test]
async fn a_bot_that_is_there_in_another_way_is_looked_up() {
    let (world, mut played) = World::near().await;
    let other = No::OtherGeneration { generation: 2 };
    for says in [No::OtherSettings, other] {
        for (listed, comes_to) in [
            (
                Some(stands("b", Some(Word::Changing))),
                Ok(Err(NotMade::IsThere(State::Changing))),
            ),
            (
                Some(stands("b", Some(Word::Held))),
                Ok(Err(NotMade::IsThere(State::Held))),
            ),
            (Some(stands("b", None)), Err(Away)),
            (None, Err(Away)),
        ] {
            let bots = [stands("a", Some(Word::Kept))];
            let bots = bots.into_iter().chain(listed.clone()).collect();
            let asked = world.node.make(a_bot());
            let (came, ()) = tokio::join!(asked, async {
                played.answers(no(says.clone())).await;
                let next = played.answers(Answer::Bots { bots }).await;
                assert_eq!(next, Question::List);
            });
            assert_eq!(came, comes_to, "{says:?} {listed:?}");
        }
    }
}

/// Rules 5 and 6.
#[tokio::test]
async fn a_bot_nobody_can_read_is_told_and_not_listed() {
    let (world, mut played) = World::near().await;
    let bots = vec![
        stands("a", Some(Word::Forgetting)),
        stands("b", None),
        stands("c", Some(Word::Undoing)),
    ];
    let asked = world.node.list();
    let came = world.comes_to(&mut played, asked, Answer::Bots { bots });
    let of = |bot: &str, state| Standing {
        at: BotAt {
            bot: BotId(bot.into()),
            generation: 1,
        },
        state,
    };
    let there = vec![of("a", State::Leaving), of("c", State::Undoing)];
    assert_eq!(came.await, Ok(there));
    assert_eq!(world.told(), ["b list unreadable"]);
}

/// Rules 3 and 7 at the other steps.
#[tokio::test]
async fn what_each_refusal_of_a_step_comes_to() {
    let (world, mut played) = World::near().await;
    let is = |state| No::InState { state };
    for (says, comes_to) in [
        (Answer::Done, Ok(Ok(()))),
        (no(No::TooLong), Err(Away)),
        (no(No::Unfinished), Err(Away)),
        (no(No::NotStarted), Err(Away)),
        (no(No::NoApp), Err(Away)),
        (no(No::NoSuchBot), Ok(Err(Cannot))),
        (no(No::InFile), Ok(Err(Cannot))),
        (no(No::Unreadable), Ok(Err(Cannot))),
        (no(No::OtherGeneration { generation: 2 }), Ok(Err(Cannot))),
        (no(No::CannotGoBack), Ok(Err(Cannot))),
        (no(No::LoginMayNotPublish), Ok(Err(Cannot))),
        (no(is(Word::Forgetting)), Ok(Err(Cannot))),
        // An answer to another question.
        (Answer::Bots { bots: vec![] }, Err(Away)),
    ] {
        for (which, question) in [
            Question::Keep(in_the_node()),
            Question::TakeBack(in_the_node()),
            Question::Stop(in_the_node()),
            Question::Forget(in_the_node()),
        ]
        .into_iter()
        .enumerate()
        {
            let asked = match which {
                0 => world.node.keep(at()),
                1 => world.node.take_back(at()),
                2 => world.node.stop(at()),
                _ => world.node.forget(at()),
            };
            let (came, heard) = tokio::join!(asked, played.answers(says.clone()));
            assert_eq!(came, comes_to, "{says:?}");
            assert_eq!(heard, question);
        }
    }
}

/// Rules 3 and 7 at a change of what the bot may publish.
#[tokio::test]
async fn what_each_answer_to_a_change_comes_to() {
    let (world, mut played) = World::near().await;
    let placed = Answer::Placed(Placed {
        folder: "FoldBots/convites".into(),
        existed: false,
        git: false,
    });
    for (says, comes_to) in [
        (placed, Ok(Ok(()))),
        (
            no(No::LoginMayNotPublish),
            Ok(Err(NotChanged::LoginMayNotPublish)),
        ),
        (no(No::TooLong), Err(Away)),
        (no(No::Unfinished), Err(Away)),
        (no(No::NotStarted), Err(Away)),
        (no(No::NoApp), Err(Away)),
        (no(No::NoSuchBot), Ok(Err(NotChanged::Cannot))),
        (
            no(No::InState { state: Word::Held }),
            Ok(Err(NotChanged::Cannot)),
        ),
        (Answer::Done, Err(Away)),
    ] {
        let asked = world.node.change(at(), Publishes::AsksAlways);
        let (came, heard) = tokio::join!(asked, played.answers(says.clone()));
        assert_eq!(came, comes_to, "{says:?}");
        let question = Question::Change {
            at: in_the_node(),
            folder: None,
            publishes: Some(node_protocol::Publishes::AsksAlways),
        };
        assert_eq!(heard, question);
    }
}

/// A generation the node cannot have is asked of nobody, and least of all as another.
#[tokio::test]
async fn a_generation_that_does_not_fit_is_refused_and_not_cut() {
    let (world, mut played) = World::near().await;
    for generation in [0, 10_000, (1 << 32) + 1, u64::MAX] {
        let at = || BotAt { generation, ..at() };
        let make = Make {
            at: at(),
            ..a_bot()
        };
        let cannot = NotMade::Folder {
            problem: FolderProblem::CannotWork,
            bot: None,
        };
        assert_eq!(world.node.make(make).await, Ok(Err(cannot)));
        assert_eq!(world.node.keep(at()).await, Ok(Err(Cannot)));
        assert_eq!(world.node.take_back(at()).await, Ok(Err(Cannot)));
        assert_eq!(world.node.stop(at()).await, Ok(Err(Cannot)));
        assert_eq!(world.node.forget(at()).await, Ok(Err(Cannot)));
    }
    played.heard_nothing();
    assert_eq!(world.told(), ["b generation"]);
}

#[tokio::test]
async fn a_bot_is_made_where_the_owner_chose_and_its_folder_is_one_of_the_home() {
    let (world, mut played) = World::near().await;
    let placed = |folder: &str| {
        Answer::Placed(Placed {
            folder: folder.into(),
            existed: true,
            git: false,
        })
    };
    let asked = world.node.make(a_bot());
    let (came, heard) = tokio::join!(asked, played.answers(placed("Projetos/cartazes")));
    let folder = FolderPath("Projetos/cartazes".into());
    assert_eq!(came, Ok(Ok(Made { folder })));
    let whole = json!({
        "ask": "make", "bot": "b", "generation": 1, "publishes": "asksToSend",
        "folder": { "kind": "use", "path": "Projetos/cartazes" }
    });
    assert_eq!(serde_json::to_value(heard).expect("json"), whole);
    let fresh = Make {
        folder: FolderChoice::Fresh(FreshFolder {
            name: NewFolderName("Tan".into()),
        }),
        ..a_bot()
    };
    let (_, heard) = tokio::join!(
        world.node.make(fresh),
        played.answers(placed("FoldBots/tan"))
    );
    let folder = serde_json::to_value(heard).expect("json")["folder"].take();
    assert_eq!(folder, json!({ "kind": "fresh", "name": "Tan" }));
    // The real path, with and without its first `/`, and none.
    for real in ["/home/ana/Projetos", "home/ana/Projetos", "home/ana", ""] {
        let asked = world.node.make(a_bot());
        let came = world.comes_to(&mut played, asked, placed(real)).await;
        assert_eq!(came, Err(Away), "{real:?}");
    }
}

#[tokio::test]
async fn folders_come_as_the_contract_has_them() {
    let (world, mut played) = World::near().await;
    let folder = |name: &str, is| node_protocol::Folder {
        name: name.into(),
        is,
        git: name == "a",
    };
    let bot = || "b".to_owned();
    let folders = vec![
        folder("a", FolderIs::Free),
        folder("b", FolderIs::HoldsBot),
        folder("c", FolderIs::OpenOnly),
        folder("d", FolderIs::TakenByBot { bot: bot() }),
    ];
    let read = || ReadFolders {
        path: Some(FolderPath("Projetos".into())),
        after: Some(FolderName("Z".into())),
    };
    let more = true;
    let asked = world.node.folders(read());
    let (came, heard) = tokio::join!(asked, played.answers(Answer::Folders { folders, more }));
    let question = Question::Folders {
        path: Some("Projetos".into()),
        after: Some("Z".into()),
    };
    assert_eq!(heard, question);
    let came = came.expect("near").expect("a list");
    assert_eq!(
        serde_json::to_value(came).expect("json"),
        json!({ "more": true, "folders": [
            { "name": "a", "state": "free", "git": true },
            { "name": "b", "state": "holdsBot", "git": false },
            { "name": "c", "state": "openOnly", "git": false },
            { "name": "d", "state": "takenByBot", "git": false, "botId": "b" }
        ] })
    );
    let refused = No::Folder {
        problem: Problem::NotAllowed,
        bot: None,
    };
    for (says, comes_to) in [
        (refused, Ok(Err(FolderProblem::NotAllowed))),
        (No::NotUnderstood, Ok(Err(FolderProblem::CannotWork))),
        (No::NotStarted, Err(Away)),
        (No::NoApp, Err(Away)),
        (No::TooLong, Err(Away)),
    ] {
        let asked = world.node.folders(read());
        let came = world.comes_to(&mut played, asked, no(says.clone())).await;
        assert_eq!(came, comes_to, "{says:?}");
    }
}

/// A `make` whose asker gave up still goes before the `take back` of the bot. Another bot waits for
/// neither.
#[tokio::test]
async fn what_is_asked_of_one_bot_goes_in_its_order() {
    let (world, mut played) = World::near().await;
    let given_up = timeout(Duration::from_millis(200), world.node.make(a_bot()));
    let (given_up, (asked, to)) = tokio::join!(given_up, played.hears());
    assert!(given_up.is_err() && matches!(asked, Question::Make { .. }));
    let other = BotAt {
        bot: BotId("c".into()),
        ..at()
    };
    let asked = world.node.keep(other);
    let came = world.comes_to(&mut played, asked, Answer::Done).await;
    assert_eq!(came, Ok(Ok(())));
    let back = tokio::join!(world.node.take_back(at()), async {
        let early = timeout(Duration::from_millis(200), played.hears()).await;
        assert!(early.is_err(), "{:?}", early.map(|(asked, _)| asked));
        to.send(serde_json::to_string(&no(No::Full)).expect("json"))
            .await
            .expect("it is still read");
        let next = played.answers(Answer::Done).await;
        assert_eq!(next, Question::TakeBack(in_the_node()));
    });
    assert_eq!(back.0, Ok(Ok(())));
}

/// What is cut, or is no line of the node's, is no answer.
#[tokio::test]
async fn half_an_answer_is_none() {
    let (world, mut played) = World::near().await;
    for says in [None, Some("{"), Some(r#"{"answer":"later"}"#), Some("")] {
        let (came, ()) = tokio::join!(world.node.keep(at()), async {
            let (_, to) = played.hears().await;
            if let Some(says) = says {
                to.send(says.into()).await.expect("waits");
            }
        });
        assert_eq!(came, Err(Away), "{says:?}");
    }
}
