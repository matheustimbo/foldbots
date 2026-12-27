//! The owner's side of `foldbots-server`: the program as a child process with a cleared
//! environment, and a client of the contract, the central service's own test client, over it.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use client_contract::{
    Author, BotActivity, BotId, CONTRACT_VERSION, ChannelId, Command, Event, FailureReason, Hello,
    List, Message, MessageState, Reply, ServiceFrame, Text,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Child;

#[path = "../../../central/tests/support/client.rs"]
pub mod client;
#[path = "../../../central/tests/support/device.rs"]
pub mod device;
#[path = "../../../central/tests/support/held.rs"]
pub mod held;
#[path = "../../../central/tests/support/http.rs"]
pub mod http;
pub mod making;
pub mod requests;
pub mod tasks;

use client::{ACCEPTED, Client, envelope, post};

/// How long anything may take before a test calls it lost. The wait ends when the thing happens, so
/// no test that passes takes longer for it. Machines that run these are busy, and some of what is
/// waited for comes only after several of the program's own waits, of 10 s each.
pub const HANG: Duration = Duration::from_secs(300);

pub async fn soon<T>(what: impl std::future::Future<Output = T>) -> T {
    let ended = tokio::time::timeout(HANG, what).await;
    ended.unwrap_or_else(|_| panic!("nothing came for {HANG:?}"))
}

pub fn text<const N: usize>(s: &str) -> Text<N> {
    Text::new(s).expect("within its bound")
}

pub fn list<T, const N: usize>(items: Vec<T>) -> List<T, N> {
    List::new(items).expect("within its bound")
}

pub fn ch(id: &str) -> ChannelId {
    ChannelId(id.into())
}

/// Makes the central service's store, and lets the owner's device in, before a service runs over it.
pub fn let_in(store: &Path) {
    drop(central::Store::open(store, central::Clock::system()).expect("a store"));
    device::authorise(store, &["owner"]);
}

/// A running `foldbots-server`, and everything it said.
pub struct Server {
    child: Child,
    addr: Option<SocketAddr>,
    said: Arc<Mutex<String>>,
    readers: Vec<tokio::task::JoinHandle<()>>,
}

impl Server {
    /// Starts it over the central service's file, and waits until it listens or ends.
    pub async fn start(config: &Path) -> Self {
        Self::start_as(Path::new(env!("CARGO_BIN_EXE_foldbots-server")), config).await
    }

    /// The same, with the program at another place.
    pub async fn start_as(program: &Path, config: &Path) -> Self {
        let mut child = tokio::process::Command::new(program)
            .arg("--config")
            .arg(config)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("it starts");
        let said = Arc::new(Mutex::new(String::new()));
        let hear = |line: String| {
            let said = said.clone();
            move || said.lock().expect("not poisoned").push_str(&line)
        };
        let mut out = BufReader::new(child.stdout.take().expect("piped"));
        let mut line = String::new();
        soon(out.read_line(&mut line)).await.expect("read");
        hear(line.clone())();
        let addr = line
            .trim_end()
            .strip_prefix("listening on ws://")
            .map(|addr| addr.parse().expect("an address"));
        let mut err = child.stderr.take().expect("piped");
        let (heard, also) = (said.clone(), said.clone());
        let readers = vec![
            tokio::spawn(async move {
                let mut rest = String::new();
                out.read_to_string(&mut rest).await.ok();
                also.lock().expect("not poisoned").push_str(&rest);
            }),
            tokio::spawn(async move {
                let mut some = vec![0; 4096];
                while let Ok(read @ 1..) = err.read(&mut some).await {
                    let text = String::from_utf8_lossy(&some[..read]);
                    heard.lock().expect("not poisoned").push_str(&text);
                }
            }),
        ];
        Self {
            child,
            addr,
            said,
            readers,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
            .unwrap_or_else(|| panic!("it does not listen: {}", self.said()))
    }

    pub fn listens(&self) -> bool {
        self.addr.is_some()
    }

    /// What it said so far, on both outputs.
    pub fn said(&self) -> String {
        self.said.lock().expect("not poisoned").clone()
    }

    /// Waits until it says `what`.
    pub async fn says(&self, what: &str) {
        self.says_times(what, 1).await;
    }

    /// Waits until it says `what` so many times.
    pub async fn says_times(&self, what: &str, times: usize) {
        soon(async {
            while self.said().matches(what).count() < times {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
    }

    pub fn pid(&self) -> u32 {
        self.child.id().expect("it runs")
    }

    /// Kills it where it is, and gives back what it said.
    pub async fn kill(mut self) -> String {
        self.child.start_kill().ok();
        self.ended().await
    }

    /// Stops it as a service manager does.
    pub async fn stop(mut self) -> String {
        let pid = rustix::process::Pid::from_raw(self.pid() as i32).expect("a pid");
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).expect("told");
        self.ended().await
    }

    pub async fn ended(&mut self) -> String {
        soon(self.child.wait()).await.expect("ended");
        for reader in self.readers.drain(..) {
            soon(reader).await.expect("read");
        }
        self.said()
    }
}

/// A message of a bot as its owner reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub text: String,
    pub state: MessageState,
    pub failure: Option<FailureReason>,
}

impl Said {
    pub fn whole(text: &str) -> Self {
        Self {
            text: text.into(),
            state: MessageState::Complete,
            failure: None,
        }
    }

    pub fn growing(text: &str) -> Self {
        Self {
            text: text.into(),
            state: MessageState::Writing,
            failure: None,
        }
    }

    pub fn cut(text: &str, why: FailureReason) -> Self {
        Self {
            text: text.into(),
            state: MessageState::Failed,
            failure: Some(why),
        }
    }
}

/// The owner, on one connection.
pub struct Owner {
    pub client: Client,
}

impl Owner {
    pub async fn open(addr: SocketAddr) -> Self {
        let client = soon(async {
            loop {
                if let Some(client) = Self::greeted(addr).await {
                    return client;
                }
            }
        })
        .await;
        Self { client }
    }

    /// A connection that was welcomed and read the state. `None` when its `hello` took the service's
    /// 10 s, as on a busy machine: a client connects again then. A welcome alone does not say that it
    /// was in time, since the service sends the replies due before it closes.
    async fn greeted(addr: SocketAddr) -> Option<Client> {
        let mut client = Client::connect(addr, "owner").await;
        for command in [
            Command::Hello(Hello {
                contract_version: CONTRACT_VERSION,
            }),
            Command::ReadState,
        ] {
            let asked = envelope(command);
            let text = serde_json::to_string(&asked).expect("json");
            // The service may have closed it already, and says why below.
            client.try_send(text).await.ok();
            loop {
                match client.next().await {
                    Ok(ServiceFrame::Reply(r)) if r.command_id == asked.command_id => {
                        let good = matches!(r.reply, Reply::Welcome(_) | Reply::StateRead(_));
                        assert!(good, "not welcomed: {:?}", r.reply);
                        break;
                    }
                    Ok(_) => {}
                    Err(Some((1008, why))) if why == "helloTimeout" => return None,
                    Err(closed) => panic!("closed before the reply: {closed:?}"),
                }
            }
        }
        Some(client)
    }

    pub async fn channel(&mut self, bot: &str) -> String {
        let id = BotId(bot.into());
        let state = self.client.state().await;
        let channel = state.channels.iter().find(|c| c.bot_ids.contains(&id));
        channel.expect("the bot has a channel").channel_id.0.clone()
    }

    pub async fn write(&mut self, bot: &str, words: &str) {
        let channel = self.channel(bot).await;
        let reply = self.client.ask(post(&channel, words)).await;
        assert_eq!(reply, ACCEPTED);
    }

    /// The id of what the owner wrote so.
    pub async fn wrote(&mut self, bot: &str, words: &str) -> String {
        let channel = self.channel(bot).await;
        let page = self.client.page(&channel, None).await;
        let of_the_owner = |m: &&Message| !matches!(m.author, Author::Bot(_));
        let mut wrote = page.messages.iter().filter(of_the_owner);
        let message = wrote.find(|m| m.text.as_str() == words);
        message.expect("the message").message_id.0.clone()
    }

    pub async fn does(&mut self, bot: &str) -> BotActivity {
        let state = self.client.state().await;
        let bot = state.bots.iter().find(|b| b.bot_id.0 == bot);
        bot.expect("a bot").activity.clone()
    }

    /// What the bot wrote, oldest first.
    pub async fn reads(&mut self, bot: &str) -> Vec<Said> {
        let channel = self.channel(bot).await;
        let page = self.client.page(&channel, None).await;
        let of_the_bot = page
            .messages
            .iter()
            .filter(|m| matches!(m.author, Author::Bot(_)));
        of_the_bot
            .map(|m| Said {
                text: m.text.as_str().to_owned(),
                state: m.state.clone(),
                failure: m.failure.clone(),
            })
            .collect()
    }

    /// Waits until the bot does this.
    pub async fn until_it(&mut self, bot: &str, does: BotActivity) {
        let mut last = None;
        let within = tokio::time::Instant::now() + HANG;
        while last.as_ref() != Some(&does) {
            let late = tokio::time::Instant::now() > within;
            assert!(!late, "{bot} is {last:?} and never {does:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
            last = Some(self.does(bot).await);
        }
    }

    /// Waits until what the bot wrote is as `like` says.
    pub async fn until_reads(&mut self, bot: &str, like: impl Fn(&[Said]) -> bool) -> Vec<Said> {
        let within = tokio::time::Instant::now() + HANG;
        loop {
            let read = self.reads(bot).await;
            if like(&read) {
                return read;
            }
            let late = tokio::time::Instant::now() > within;
            assert!(!late, "the owner still reads {read:#?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub async fn until_reads_just(&mut self, bot: &str, said: &[Said]) {
        self.until_reads(bot, |read| read == said).await;
    }

    /// Everything the bot was said to do on this connection, in order.
    pub fn did(&self, bot: &str) -> Vec<BotActivity> {
        let event = |frame: &ServiceFrame| match frame {
            ServiceFrame::Event(e) => match &e.event {
                Event::BotActivityChanged(c) if c.bot_id.0 == bot => Some(c.activity.clone()),
                _ => None,
            },
            _ => None,
        };
        self.client.frames.iter().filter_map(event).collect()
    }
}

/// The text the owner has whole, without the messages that were cut.
pub fn whole(read: &[Said]) -> String {
    let whole = |said: &&Said| said.state == MessageState::Complete;
    read.iter()
        .filter(whole)
        .map(|said| said.text.as_str())
        .collect()
}
