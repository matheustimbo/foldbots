//! The node's socket, asked as the service of the app asks it: the service is a process of its own, with
//! a lab engine inside. That no bot reaches it is in the node suite.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use node_protocol::{
    Answer, BotAt, CONNECTIONS_MAX, Choice, No, Placed, Publishes, QUESTION_MAX, Question,
    SOCKET_NAME, State,
};
use rustix::process::Signal;
use serde_json::json;
use support::app::*;
use support::process::*;
use support::*;

/// This binary as the service of a lab, when a test started it so. `engine` in the file says what its
/// engine does wrong.
fn as_the_service() {
    let Some(path) = std::env::var_os(CONFIG) else {
        return;
    };
    let code = service::run(&PathBuf::from(path), |engine, _, _, _| async move {
        let disk = engine["disk"].as_str().map(PathBuf::from).unwrap();
        let engine = LabEngine {
            hang_register: engine["hangs"] == json!(true),
            ..LabEngine::on_disk(disk)
        };
        Ok((engine, Vec::new()))
    });
    std::process::exit(i32::from(code != ExitCode::SUCCESS));
}

fn socket(app: &App) -> PathBuf {
    app.lab.root.join("fb/node").join(SOCKET_NAME)
}

fn start(app: &mut App, name: &str) -> (Service, Receiver<String>) {
    app.file["engine"]["disk"] = json!(app.lab.root.join("engine.json"));
    app.lab.config(&app.file);
    let (service, lines) = Service::of(&app.lab, name);
    until(&lines, "ready");
    (service, lines)
}

struct Caller(BufReader<UnixStream>);

impl Caller {
    fn at(socket: &Path) -> Caller {
        let stream = UnixStream::connect(socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        Caller(BufReader::new(stream))
    }

    fn line(&mut self, line: &[u8]) -> String {
        self.0.get_mut().write_all(line).unwrap();
        self.0.get_mut().write_all(b"\n").unwrap();
        let mut answer = String::new();
        self.0.read_line(&mut answer).unwrap();
        answer
    }

    fn ask(&mut self, question: &Question) -> Answer {
        let answer = self.line(&serde_json::to_vec(question).unwrap());
        serde_json::from_str(&answer).unwrap()
    }

    /// Whether the node closed the connection.
    fn closed(&mut self) -> bool {
        match self.0.read(&mut [0; 1]) {
            Ok(read) => read == 0,
            Err(e) => e.kind() == ErrorKind::ConnectionReset,
        }
    }
}

fn at(bot: &str, generation: u32) -> BotAt {
    BotAt {
        bot: bot.into(),
        generation,
    }
}

fn make(bot: &str, folder: Choice) -> Question {
    Question::Make {
        at: at(bot, 1),
        folder,
        publishes: Publishes::AsksToSend,
    }
}

fn fresh(name: &str) -> Choice {
    Choice::Fresh { name: name.into() }
}

fn nothing() -> Question {
    Question::Forbid { places: Vec::new() }
}

#[test]
fn every_question_is_answered_and_safe_to_repeat() {
    const NAME: &str = "socket::every_question_is_answered_and_safe_to_repeat";
    as_the_service();
    let mut app = App::new(&["a"]);
    let (mut service, lines) = start(&mut app, NAME);
    let mut caller = Caller::at(&socket(&app));
    let mut twice = |question: Question, answer: Answer| {
        for time in ["once", "twice"] {
            assert_eq!(caller.ask(&question), answer, "{time}: {question:?}");
        }
    };
    let placed = |folder: &str| {
        Answer::Placed(Placed {
            folder: folder.into(),
            existed: false,
            git: false,
        })
    };
    twice(nothing(), Answer::Done);
    twice(make("c", fresh("Tan Ação")), placed("FoldBots/tan-acao"));
    twice(Question::Keep(at("c", 1)), Answer::Done);
    twice(Question::TakeBack(at("c", 1)), Answer::Done);
    let change = Question::Change {
        at: at("c", 1),
        folder: None,
        publishes: Some(Publishes::AsksAlways),
    };
    twice(change, placed("FoldBots/tan-acao"));
    twice(Question::TakeBack(at("c", 1)), Answer::Done);
    twice(Question::Stop(at("c", 1)), Answer::Done);
    twice(Question::TakeBack(at("c", 1)), Answer::Done);
    twice(Question::Stop(at("c", 1)), Answer::Done);
    twice(Question::Forget(at("c", 1)), Answer::Done);
    let nobody = |why| Answer::No { why };
    twice(Question::Stop(at("c", 1)), nobody(No::NoSuchBot));
    twice(Question::List, Answer::Bots { bots: Vec::new() });

    // What it says of each bot, those that do not run too.
    drop(caller);
    let mut caller = Caller::at(&socket(&app));
    for bot in ["d", "e"] {
        caller.ask(&make(bot, fresh(bot)));
        caller.ask(&Question::Keep(at(bot, 1)));
    }
    caller.ask(&Question::Stop(at("e", 1)));
    let listed = caller.line(br#"{"ask":"list"}"#);
    let listed: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let recorded = |bot: &str, state: &str| {
        json!({"generation": 1, "state": state, "folder": format!("FoldBots/{bot}"),
               "publishes": "asksToSend"})
    };
    let expected = json!({"answer": "bots", "bots": [
        {"bot": "d", "recorded": recorded("d", "kept")},
        {"bot": "e", "recorded": recorded("e", "leaving"),
         "stands": {"no": "inState", "state": "leaving"}},
    ]});
    assert_eq!(listed, expected);
    let mut wrong = |question: Question, why: No| {
        assert_eq!(caller.ask(&question), nobody(why), "{question:?}");
    };
    wrong(
        Question::Keep(at("d", 2)),
        No::OtherGeneration { generation: 1 },
    );
    wrong(
        Question::Forget(at("d", 1)),
        No::InState { state: State::Kept },
    );
    wrong(Question::Stop(at("a", 1)), No::InFile);
    wrong(make("d", fresh("other")), No::OtherSettings);
    wrong(make("X y", fresh("x")), No::NotUnderstood);
    let to = |generation| Question::Change {
        at: at("d", generation),
        folder: Some(fresh("other")),
        publishes: None,
    };
    wrong(to(1), No::OtherSettings);

    // To another folder, in the generation after.
    for time in ["once", "twice"] {
        assert_eq!(caller.ask(&to(2)), placed("FoldBots/other"), "{time}");
    }
    assert_eq!(caller.ask(&Question::Keep(at("d", 2))), Answer::Done);
    assert_eq!(caller.ask(&to(2)), placed("FoldBots/other"), "kept");

    service.signal(Signal::TERM);
    until(&lines, "stopped");
    assert!(service.0.wait().unwrap().success());
    assert!(!socket(&app).exists(), "the socket outlived the node");
}

/// Only this user enters its folder and connects to it.
#[test]
fn the_socket_is_this_users_alone_and_one_nodes() {
    const NAME: &str = "socket::the_socket_is_this_users_alone_and_one_nodes";
    as_the_service();
    let mut app = App::new(&["a"]);
    let (_service, _lines) = start(&mut app, NAME);
    let mode = |path: &Path| std::fs::metadata(path).unwrap().mode() & 0o777;
    assert_eq!(mode(&socket(&app)), 0o600);
    assert_eq!(mode(&app.lab.root.join("fb/node")), 0o700);
    // Another node on the same records does not start, and takes nothing from the first.
    app.kept("c", &app.folder("c"));
    let (mut second, lines) = Service::of(&app.lab, NAME);
    until(&lines, "in use by a running server");
    assert_eq!(second.0.wait().unwrap().code(), Some(1));
    assert_eq!(
        Caller::at(&socket(&app)).ask(&nothing()),
        Answer::Done,
        "the first still answers"
    );
}

/// What stands in the socket's place and is no socket is somebody's, and the node does not start.
#[test]
fn a_file_in_the_sockets_place_stops_the_start() {
    const NAME: &str = "socket::a_file_in_the_sockets_place_stops_the_start";
    as_the_service();
    let app = App::new(&["a"]);
    private(&app.lab.root.join("fb/node"));
    std::fs::write(socket(&app), "somebody's").unwrap();
    app.lab.config(&app.file);
    let (mut service, lines) = Service::of(&app.lab, NAME);
    until(&lines, "refusing to remove it");
    assert!(!service.0.wait().unwrap().success());
    assert_eq!(std::fs::read_to_string(socket(&app)).unwrap(), "somebody's");
}

#[test]
fn a_line_that_is_no_question_ends_no_more_than_its_caller() {
    const NAME: &str = "socket::a_line_that_is_no_question_ends_no_more_than_its_caller";
    as_the_service();
    let mut app = App::new(&["a"]);
    let (_service, _lines) = start(&mut app, NAME);
    let socket = socket(&app);
    let mut idle = Caller::at(&socket);
    let mut caller = Caller::at(&socket);
    let no = Answer::No {
        why: No::NotUnderstood,
    };
    for line in [
        &b""[..],
        b"list",
        b"\xff\xfe",
        br#"{"ask":"list","more":1}"#,
        br#"{"ask":"make","bot":"c","generation":1,"folder":{"kind":"use","path":"x"}}"#,
        br#"{"ask":"stop","bot":"c","generation":-1}"#,
    ] {
        let answer: Answer = serde_json::from_str(&caller.line(line)).unwrap();
        assert_eq!(answer, no, "{line:?}");
    }
    let long = vec![b'x'; QUESTION_MAX + 1];
    let _ = caller.0.get_mut().write_all(&long);
    assert!(caller.closed(), "a line with no end is read on");
    let mut slow = Caller::at(&socket);
    let begun = Instant::now();
    slow.0.get_mut().write_all(b"{").unwrap();
    assert!(slow.closed());
    let took = begun.elapsed();
    assert!(
        took > Duration::from_secs(4) && took < Duration::from_secs(20),
        "{took:?}"
    );
    // One that was idle all that time is still there, and no more than so many are.
    assert_eq!(idle.ask(&nothing()), Answer::Done);
    let mut full: Vec<Caller> = (1..CONNECTIONS_MAX).map(|_| Caller::at(&socket)).collect();
    for caller in &mut full {
        assert_eq!(caller.ask(&nothing()), Answer::Done);
    }
    assert!(Caller::at(&socket).closed());
    drop(full);
    assert!(soon(|| {
        let mut caller = Caller(BufReader::new(UnixStream::connect(&socket).unwrap()));
        let asked = caller.0.get_mut().write_all(b"{\"ask\":\"list\"}\n");
        let mut answer = String::new();
        asked.is_ok() && caller.0.read_line(&mut answer).is_ok_and(|read| read > 0)
    }));
}

/// The refusals whose sentences name places, on the terminal and not in the answer.
#[test]
fn no_answer_holds_a_real_path_or_a_sentence() {
    const NAME: &str = "socket::no_answer_holds_a_real_path_or_a_sentence";
    as_the_service();
    let mut app = App::new(&["a"]);
    // One nobody reads, one that does not start, one in a folder outside the home.
    app.write("bad", "no record");
    app.kept("lost", &app.folder("lost"));
    std::fs::remove_dir(app.places("lost").join("g1/private")).unwrap();
    app.write(
        "out",
        &app.text("out", Path::new("/usr/share"), "asksToSend", &json!("kept")),
    );
    private(&app.places("stray"));
    app.folder("never");
    app.file["app"]["never"] = json!([app.lab.root.join("work/never")]);
    let tools = app.folder("tools").join("git");
    std::fs::copy("/usr/bin/true", &tools).unwrap();
    app.file["app"]["bot"]["launch"]["tools"]["git"] = json!(tools);
    let (_service, lines) = start(&mut app, NAME);
    let mut caller = Caller::at(&socket(&app));
    let root = app.lab.root.to_str().unwrap().to_owned();
    let mut answers = Vec::new();
    let mut ask = |question: &Question| {
        let line = caller.line(&serde_json::to_vec(question).unwrap());
        answers.push(line.clone());
        serde_json::from_str::<Answer>(&line).unwrap()
    };
    ask(&nothing());
    ask(&Question::List);
    let using = |path: &str| Choice::Use { path: path.into() };
    let mut told = Vec::new();
    for (question, says) in [
        (make("c", using("work/never")), "forbids"),
        (make("c", using("work/tools")), "app.bot.launch.tools.git"),
        (make("c", using("a-project")), "bot a works in it"),
        (make("c", using("a-private")), "a's launcher folder"),
        (make("stray", fresh("x")), "no record says whose"),
        (make("lost", using("work/lost")), "private"),
        (Question::Keep(at("bad", 1)), "line 1"),
    ] {
        let no = ask(&question);
        assert!(matches!(no, Answer::No { .. }), "{question:?}: {no:?}");
        told.extend(until(&lines, says));
    }
    ask(&Question::Folders {
        path: Some("work/never".into()),
        after: None,
    });
    ask(&Question::Folders {
        path: Some("work".into()),
        after: None,
    });
    ask(&make("c", fresh("tan")));
    ask(&Question::Stop(at("c", 1)));
    assert!(
        told.iter().any(|line| line.contains(&root)),
        "the control: {told:#?}"
    );
    for answer in &answers {
        for secret in [root.as_str(), "/usr/share", "lab-key", " in it", "launch"] {
            assert!(!answer.contains(secret), "{secret:?} in {answer}");
        }
    }
    assert!(!told.iter().any(|line| line.contains("lab-key")));
}

/// A stop does not wait for a step that waits for the engine, and the next start takes back what was
/// being made.
#[test]
fn a_stop_during_a_step_is_obeyed_at_once() {
    const NAME: &str = "socket::a_stop_during_a_step_is_obeyed_at_once";
    as_the_service();
    let mut app = App::new(&[]);
    app.file["engine"] = json!({"hangs": true});
    let (mut service, lines) = start(&mut app, NAME);
    let mut caller = Caller::at(&socket(&app));
    assert_eq!(caller.ask(&nothing()), Answer::Done);
    let question = serde_json::to_vec(&make("c", fresh("tan"))).unwrap();
    caller.0.get_mut().write_all(&question).unwrap();
    caller.0.get_mut().write_all(b"\n").unwrap();
    let started = || app.lab.program("c").exists();
    assert!(within(Duration::from_secs(60), started), "the control");
    let begun = Instant::now();
    service.signal(Signal::TERM);
    until(&lines, "stopped");
    assert!(service.0.wait().unwrap().success());
    assert!(
        begun.elapsed() < Duration::from_secs(8),
        "{:?}",
        begun.elapsed()
    );
    assert!(!app.socket("c").exists() && !socket(&app).exists());
    app.file["engine"] = json!({});
    let (_service, _lines) = start(&mut app, NAME);
    let mut caller = Caller::at(&socket(&app));
    assert_eq!(caller.ask(&Question::TakeBack(at("c", 1))), Answer::Done);
    assert_eq!(
        caller.ask(&Question::List),
        Answer::Bots { bots: Vec::new() }
    );
    assert!(!app.lab.root.join("FoldBots/tan").exists());
}

/// A folder list is answered while the node waits for nothing of the disk it lists, and a mode others
/// may write is seen at the next question.
#[test]
fn folders_are_listed_as_they_are_at_each_question() {
    const NAME: &str = "socket::folders_are_listed_as_they_are_at_each_question";
    as_the_service();
    let mut app = App::new(&["a"]);
    let folder = app.folder("c");
    let (_service, _lines) = start(&mut app, NAME);
    let mut caller = Caller::at(&socket(&app));
    caller.ask(&nothing());
    let work = Question::Folders {
        path: Some("work".into()),
        after: None,
    };
    let mut names = || match caller.ask(&work) {
        Answer::Folders { folders, .. } => folders.len(),
        no => panic!("{no:?}"),
    };
    assert_eq!(names(), 1);
    std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o777)).unwrap();
    assert_eq!(names(), 0);
}
