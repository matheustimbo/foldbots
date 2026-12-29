//! The listener, and the task of each connection: its one HTTP request, and then its WebSocket.

use crate::Clock;
use crate::bots::Bots;
use crate::called::Called;
use crate::computer::{Computer, OutOfReach};
use crate::control;
use crate::core::{
    Around, Conn, Core, Job, Lane, News, OnStep, Shared, Step, not_now, reply_frame,
};
use crate::courier::{Reports, carry};
use crate::devices::Asks;
use crate::engine::Engine;
use crate::entry::{self, Refused};
use crate::errands;
use crate::files;
use crate::http::{self, Answer, Heard, Route, Stage};
use crate::limits::{Bucket, Limits, Timing};
use crate::origin::Address;
use crate::outbox::{Ending, Next, Outbox, PONGS_MAX};
use crate::pace::{Pace, Paced};
use crate::places::{Place, Places};
use crate::roll::Authorised;
use crate::space::digest;
use crate::store::{Store, StoreError};
use crate::updater::Updater;
use crate::web::Web;
use client_contract::bounds::{FRAME_BYTES_MAX, UPLOAD_BYTES_MAX};
use client_contract::{
    Ability, BotId, CLIENT_KEY_PREFIX, ClientId, CloseReason, Command, CommandEnvelope,
    EntryRefusal, FileMissing, FileRequest, PairAnswer, PairRequest, SUBPROTOCOL, SessionRequest,
    is_blank,
};
use futures_util::future::FusedFuture;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{FutureExt, SinkExt, StreamExt};
use hyper::body::Incoming;
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use private_socket::SocketError;
use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until, timeout, timeout_at};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::server::create_response_with_body;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Bytes, Error, Message, error::ProtocolError};

/// The most bytes the service reads on from a client it refused, or answered over HTTP, before it hangs
/// up. That one has said nothing yet but its first commands, or the body of what it asked.
const REFUSED_READS: usize = 16 << 10;

/// How a service runs.
pub struct Options {
    /// A loopback address. Port 0 takes a free one.
    pub listen: SocketAddr,
    /// The web app the service serves. Its page is the only one that may connect.
    pub web: Option<Web>,
    /// The address other devices call the service by, with Tailscale's proxy before it. Without one only
    /// this computer's own names are answered.
    pub address: Option<Address>,
    /// The bots the space is to have, and the only ones the engine hears of. `None` leaves the space
    /// as it is, and serves every bot it has.
    pub bots: Option<Bots>,
    /// The computer the bots work on, for the owner to make one from the app.
    pub computer: Arc<dyn Computer>,
    /// What brings a newer version when a device asks for it. Without one no client hears of version 6 of the
    /// contract, and of nothing it added.
    pub updater: Option<Box<dyn Updater>>,
    /// The engine says of each turn when it begins, which steps the bot gives in it, and how it ends. **This alone
    /// turns tasks on**: without it the service keeps none, and no client hears of version 7 of the contract.
    pub tasks: bool,
    /// The service keeps routines, and begins their runs. **This alone turns routines on**, with [`Self::tasks`], as
    /// each run is a task: without both it takes none, begins none, and no client hears of version 8 of the contract.
    pub routines: bool,
    pub limits: Limits,
    pub timing: Timing,
    /// Called on the core's thread at each step of each unit of work, for tests of crashes.
    pub on_step: Option<Box<dyn Fn(Step) + Send>>,
}

impl Options {
    pub fn new(listen: SocketAddr) -> Self {
        Self {
            listen,
            web: None,
            address: None,
            bots: None,
            computer: Arc::new(OutOfReach),
            updater: None,
            tasks: false,
            routines: false,
            limits: Limits::default(),
            timing: Timing::default(),
            on_step: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("{0} is not a loopback address, and the service listens for this computer alone")]
    NotLoopback(SocketAddr),
    #[error("cannot listen on {0}: {1}")]
    Listen(SocketAddr, io::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("cannot open the control socket: {0}{advice}", advice = control::advice(.0))]
    Control(#[from] SocketError),
    #[error("cannot start the core's thread: {0}")]
    Thread(io::Error),
}

/// A running service.
pub struct Central {
    addr: SocketAddr,
    reports: Reports,
    shared: Arc<Shared>,
    stop: watch::Sender<bool>,
    listening: tokio::task::JoinHandle<()>,
    /// The tasks that hand things to the engine, and those that ask the computer. They end by `stop`.
    beside: [tokio::task::JoinHandle<()>; 2],
    around: JoinSet<()>,
    core: std::thread::JoinHandle<()>,
    core_ended: oneshot::Receiver<()>,
    /// What tells the engine of the bots and hands it their deliveries ended.
    carrying_ended: oneshot::Receiver<()>,
}

/// Starts the service over an open store that holds a space, with the engine `engine` makes from
/// the handle its bots report through.
pub async fn serve<E: Engine>(
    store: Store,
    options: Options,
    engine: impl FnOnce(Reports) -> E,
) -> Result<Central, ServeError> {
    let socket = control::Socket::bind(&store.folder)?;
    serve_on(socket, store, options, engine).await
}

/// The parts of contract version 5 that work with this computer. The service does its part of these alone,
/// and each takes the first. Channels and spaces are the service's own, and come with the bots that the owner
/// can put in them.
fn abilities(computer: &dyn Computer) -> Vec<Ability> {
    let can = computer.abilities();
    if !can.contains(&Ability::MakeBots) {
        return vec![];
    }
    let does = [
        Ability::MakeBots,
        Ability::ExistingFolders,
        Ability::EditBots,
        Ability::PauseBots,
        Ability::RemoveBots,
        Ability::AsksFirst,
        Ability::ChangeFolder,
    ];
    let works = does.into_iter().filter(|ability| can.contains(ability));
    works.chain([Ability::Channels, Ability::Spaces]).collect()
}

/// Tells the engine, and gives the bot when it is a new one, whose deliveries begin after this.
fn tell<E: Engine>(engine: &E, news: News) -> Option<BotId> {
    match news {
        News::Joins(bot) => {
            let id = bot.bot.clone();
            engine.runs(bot);
            return Some(id);
        }
        News::Runs(bot) => engine.runs(bot),
        News::Pauses(bot, paused) => engine.pauses(bot, paused),
        News::Leaves(bot) => engine.leaves(bot),
        // The core keeps this one.
        News::Moves(..) => {}
    }
    None
}

/// As [`serve`], with the control socket already had: a program takes it before it opens the store.
pub(crate) async fn serve_on<E: Engine>(
    socket: control::Socket,
    store: Store,
    options: Options,
    engine: impl FnOnce(Reports) -> E,
) -> Result<Central, ServeError> {
    let Options {
        listen,
        web,
        address,
        bots,
        computer,
        updater,
        tasks,
        routines,
        limits,
        timing,
        on_step,
    } = options;
    if !listen.ip().is_loopback() {
        return Err(ServeError::NotLoopback(listen));
    }
    let clock = store.clock.clone();
    let has_updater = updater.is_some();
    let (errands, asked) = mpsc::unbounded_channel();
    let (news, mut heard) = mpsc::unbounded_channel();
    let core = Core::start(
        store,
        bots.as_ref(),
        (abilities(&*computer), updater, tasks, routines),
        address,
        (limits, timing),
        Around { errands, news },
        on_step as Option<OnStep>,
    )?;
    let shared = core.shared.clone();
    let failed = |e| ServeError::Listen(listen, e);
    let listener = bind(listen, &shared.limits).map_err(failed)?;
    let addr = listener.local_addr().map_err(failed)?;
    let page = web.is_some();

    let (alive, core_ended) = oneshot::channel();
    let core = std::thread::Builder::new()
        .name("central-core".into())
        .spawn(move || {
            let _alive: oneshot::Sender<()> = alive;
            core.run();
        })
        .map_err(ServeError::Thread)?;

    let reports = Reports::new(shared.clone());
    let engine = Arc::new(engine(reports.clone()));
    // Of those the core found in the store as it started, before anything is delivered to them.
    while let Ok((news, _)) = heard.try_recv() {
        tell(&*engine, news);
    }
    let mut around = JoinSet::new();
    let mut carrying = JoinSet::new();
    for (bot, _) in reports.bots() {
        carrying.spawn(carry(shared.clone(), engine.clone(), bot));
    }
    around.spawn(files::fetch(shared.clone(), engine.clone()));
    let (stop, stopped) = watch::channel(false);
    let (carried, mut stops) = (shared.clone(), stopped.clone());
    let (carries, carrying_ended) = oneshot::channel();
    let carrying = tokio::spawn(async move {
        let _carries: oneshot::Sender<()> = carries;
        loop {
            tokio::select! {
                Some((news, waits)) = heard.recv() => {
                    let joined = tell(&*engine, news);
                    if let Some(waits) = waits {
                        waits.send(()).ok();
                    }
                    if let Some(bot) = joined {
                        carrying.spawn(carry(carried.clone(), engine.clone(), bot));
                    }
                }
                Some(_) = carrying.join_next() => {}
                _ = stops.wait_for(|stop| *stop) => break,
            }
        }
        carrying.shutdown().await;
    });
    let asking = tokio::spawn(errands::run(
        shared.clone(),
        computer,
        asked,
        stopped.clone(),
    ));
    around.spawn(control::serve(
        socket,
        control::Site { addr, page },
        shared.clone(),
    ));
    let ticking = shared.clone();
    around.spawn(async move {
        loop {
            sleep(ticking.timing.tick).await;
            if ticking.queue.push(Lane::House, Job::Tick).is_err() {
                return;
            }
        }
    });
    if has_updater {
        let hearing = shared.clone();
        around.spawn(async move {
            loop {
                sleep(hearing.timing.updater_heard).await;
                let is_due = hearing.updating.load(Ordering::Relaxed);
                if is_due && hearing.queue.push(Lane::House, Job::Updater(None)).is_err() {
                    return;
                }
            }
        });
    }
    let door = Arc::new(Door {
        connections: Arc::new(Semaphore::new(shared.limits.connections)),
        refusals: Arc::new(Semaphore::new(shared.limits.refusals)),
        entries: Semaphore::new(shared.limits.entries),
        uploads: Arc::new(Semaphore::new(shared.limits.uploads)),
        downloads: Arc::new(Semaphore::new(shared.limits.downloads)),
        by_client: Mutex::new(HashMap::new()),
        next_id: AtomicU64::new(0),
        shared: shared.clone(),
        web,
        clock,
        stopped,
    });
    let listening = tokio::spawn(accept(listener, door));
    Ok(Central {
        addr,
        reports,
        shared,
        stop,
        listening,
        beside: [carrying, asking],
        around,
        core,
        core_ended,
        carrying_ended,
    })
}

impl Central {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The handle the engine was made with.
    pub fn reports(&self) -> Reports {
        self.reports.clone()
    }

    /// How many connections were welcomed and have not ended.
    pub fn connected(&self) -> usize {
        self.shared.welcomed.load(Ordering::Relaxed)
    }

    /// Bytes waiting to be written to all connections.
    pub fn waiting(&self) -> usize {
        self.shared.waiting.bytes()
    }

    /// How many lanes wait for the core, and how many jobs they hold.
    pub fn queued(&self) -> (usize, usize) {
        self.shared.queue.size()
    }

    /// Resolves when the core's thread ended on its own, or what hands things to the engine did. Only a bug
    /// makes them do so, here or in the engine, and no bot gets anything after it.
    pub async fn failed(&mut self) {
        tokio::select! {
            _ = &mut self.core_ended => {}
            _ = &mut self.carrying_ended => {}
        }
    }

    /// Closes every connection, and then the store. The core finishes the job it is at and the
    /// reports already queued; the commands still queued are dropped, so a full queue does not
    /// hold the stop up, and their clients send them again to the next run.
    pub async fn stop(mut self) {
        self.hear_updater().await;
        self.stop.send_replace(true);
        (&mut self.listening).await.ok();
        for beside in &mut self.beside {
            beside.await.ok();
        }
        self.around.shutdown().await;
        self.shared.queue.close();
        tokio::task::spawn_blocking(move || self.core.join().ok())
            .await
            .ok();
    }

    /// Hears the updater once more while an update is under way: it may be what stops the service, and then the
    /// clients are told that the version changes before their connections end.
    async fn hear_updater(&self) {
        if !self.shared.updating.load(Ordering::Relaxed) {
            return;
        }
        let (heard, is_heard) = oneshot::channel();
        if self
            .shared
            .queue
            .push(Lane::House, Job::Updater(Some(heard)))
            .is_ok()
        {
            // A stop does not wait for a core that is held up.
            tokio::time::timeout(self.shared.timing.updater_heard, is_heard)
                .await
                .ok();
        }
    }
}

/// What every connection comes through.
struct Door {
    connections: Arc<Semaphore>,
    /// Connections opened only to say that there is no place for them.
    refusals: Arc<Semaphore>,
    /// Requests of devices to be let in, or to have their credential renewed, that wait for the core.
    entries: Semaphore,
    /// Files on their way to devices.
    downloads: Arc<Semaphore>,
    uploads: Arc<Semaphore>,
    /// Open connections of each device.
    by_client: Mutex<HashMap<ClientId, usize>>,
    next_id: AtomicU64,
    shared: Arc<Shared>,
    web: Option<Web>,
    clock: Clock,
    stopped: watch::Receiver<bool>,
}

/// One device's place among the open connections, given back when it drops.
pub(crate) struct Seat {
    door: Arc<Door>,
    /// The device that proved itself at the upgrade.
    pub device: Authorised,
    _permit: OwnedSemaphorePermit,
}

/// Whom the door upgrades.
enum Pass {
    Admitted(Seat),
    /// Upgraded, then closed as one connection too many: a browser shows its page nothing of a
    /// refused upgrade. The permit bounds how many are at it.
    TooMany(OwnedSemaphorePermit),
}

impl Door {
    /// Answers the one request of a connection. One that opens the WebSocket leaves its pass in `pass`. One
    /// that waits for the core says in `stage` first that it came whole.
    async fn answer(
        self: &Arc<Self>,
        request: Request<Incoming>,
        place: &Place,
        pass: &Mutex<Option<Pass>>,
        stage: &watch::Sender<Stage>,
    ) -> Response<Answer> {
        let (head, body) = request.into_parts();
        let called = Called::judge(&head.headers, self.shared.address.as_ref());
        // Over a network the rest of a request may be long on its way, and so may a file. A browser asks for
        // a file with its cookie and no `Origin`, so here the cookie is enough. It opens nothing by that.
        if let Ok(called @ Called::Outside(_)) = called {
            let known = |carried: Vec<_>| self.shared.roll.known(&carried);
            let headers = &head.headers;
            if let Some(device) = known(entry::cookies(headers, called))
                .or_else(|| known(entry::carried(headers, called)))
            {
                place.keep(device);
            }
        }
        let answer = match called {
            Err(refused) => Err(refused),
            Ok(called) => match http::route(&head, self.web.as_ref()) {
                Route::File(file) => Ok(http::file(file, &head.headers).await),
                Route::Socket => {
                    let mut pass = pass.lock().unwrap_or_else(PoisonError::into_inner);
                    self.upgrade(&Request::from_parts(head.clone(), ()), called, &mut pass)
                }
                Route::Pair => self.pair(&head.headers, called, body, stage).await,
                Route::Session => self.session(&head.headers, called, body, stage).await,
                Route::Upload => self.upload(&head.headers, called, body, stage).await,
                Route::Shown => self.shown(&head.headers, called, body, stage).await,
                Route::NotAllowed(allowed) => Ok(http::not_allowed(allowed)),
                Route::Unknown => Err((StatusCode::NOT_FOUND, "there is nothing here")),
            },
        };
        let mut answer = answer.unwrap_or_else(|(status, why)| http::refusal(status, why));
        let needs = self.web.as_ref().map(Web::needs).unwrap_or_default();
        http::guard(&mut answer, called.ok(), needs);
        answer
    }

    /// Lets a device in that has the code of a link. Only a right code reaches the core.
    async fn pair(
        &self,
        headers: &HeaderMap,
        called: Called<'_>,
        body: Incoming,
        stage: &watch::Sender<Stage>,
    ) -> Result<Response<Answer>, Refused> {
        let is_page = self.page(headers, called)?;
        let limits = &self.shared.limits;
        let text = entry::read(body, limits.entry_body).await?;
        stage.send_replace(Stage::Arrived);
        let asked = PairRequest::from_text(&text).ok();
        let Some(asked) = asked.filter(|asked| !is_blank(&asked.name)) else {
            return Ok(entry::refuse(EntryRefusal::Invalid));
        };
        let asks = Asks {
            code: digest(asked.code.0.as_bytes()),
            key: digest(asked.key.0.as_bytes()),
            name: asked.name,
            way: called.way(),
        };
        let now = self.clock.moment();
        if let Err(why) = self.shared.roll.admits(&asks.code, &asks.key, now, limits) {
            return Ok(entry::refuse(why));
        }
        let paired = match self.ask(|answer| Job::Pair(Box::new(asks), answer)).await {
            None => return Ok(entry::busy()),
            Some(Err(why)) => return Ok(entry::refuse(why)),
            Some(Ok(paired)) => paired,
        };
        // A page never sees its token: it gets a cookie no script can read.
        let (client_id, token) = (paired.client, paired.token);
        let answer = |token| PairAnswer { client_id, token };
        if !is_page {
            return Ok(http::json(StatusCode::OK, &answer(Some(token))));
        }
        let mut answer = http::json(StatusCode::OK, &answer(None));
        entry::set_cookie(&mut answer, called, &token.0, limits.cookie_life);
        Ok(answer)
    }

    /// Says whether a device is authorised, and renews its credential.
    async fn session(
        &self,
        headers: &HeaderMap,
        called: Called<'_>,
        body: Incoming,
        stage: &watch::Sender<Stage>,
    ) -> Result<Response<Answer>, Refused> {
        let is_page = self.page(headers, called)?;
        let limits = &self.shared.limits;
        let text = entry::read(body, limits.entry_body).await?;
        stage.send_replace(Stage::Arrived);
        let Ok(SessionRequest { key }) = SessionRequest::from_text(&text) else {
            return Ok(entry::refuse(EntryRefusal::Invalid));
        };
        let key = digest(key.0.as_bytes());
        let carried = entry::carried(headers, called);
        let known = || self.shared.roll.best(&carried, &key, called);
        let device = match known() {
            Ok((device, _)) => device,
            // Another tab of its browser got a new credential since this one left. "Never authorised" would
            // have the page stop. Asked again, the browser brings the new one.
            Err(EntryRefusal::NotPaired)
                if (self.shared.roll).was_replaced(&carried, &key, called, self.clock.steady()) =>
            {
                return Ok(entry::busy());
            }
            Err(why) => return Ok(entry::refuse(why)),
        };
        if self.ask(|answer| Job::Seen(device, answer)).await.is_none() {
            return Ok(entry::busy());
        }
        // Judged again: much may have come before its turn.
        match known() {
            Ok((_, found)) => {
                let mut answer = http::done();
                if is_page {
                    found.renew(&mut answer, called, limits.cookie_life);
                }
                Ok(answer)
            }
            // It was known when it came, so it was replaced while it waited, however long that was. It is
            // not to go back over the new one.
            Err(EntryRefusal::NotPaired) => Ok(entry::busy()),
            Err(why) => Ok(entry::refuse(why)),
        }
    }

    /// Takes a picture for a message that the owner is about to send. Its body is far longer than the others', and a
    /// phone may be long at it. So who carries no credential of a device is refused before it is read, takes none of the
    /// places for one, and has no more time for it than for any request.
    async fn upload(
        &self,
        headers: &HeaderMap,
        called: Called<'_>,
        body: Incoming,
        stage: &watch::Sender<Stage>,
    ) -> Result<Response<Answer>, Refused> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        #[derive(serde::Deserialize)]
        struct Upload {
            key: client_contract::ClientKey,
            bytes: String,
        }
        self.page(headers, called)?;
        let carried = entry::carried(headers, called);
        if !self.shared.roll.may_know(&carried, self.clock.steady()) {
            return Ok(entry::refuse(EntryRefusal::NotPaired));
        }
        let Ok(place) = self.uploads.clone().try_acquire_owned() else {
            return Ok(entry::busy());
        };
        // From here on it has the time of an answer, and not of a request.
        stage.send_replace(Stage::Arrived);
        let most = UPLOAD_BYTES_MAX.div_ceil(3) * 4 + self.shared.limits.entry_body;
        let body = entry::read(body, most).await?;
        let Ok(upload) = serde_json::from_str::<Upload>(&body) else {
            return Ok(entry::refuse(EntryRefusal::Invalid));
        };
        drop(body);
        let key = digest(upload.key.0.as_bytes());
        let known = || self.shared.roll.best(&carried, &key, called);
        let refuse = |why: EntryRefusal| {
            let now = self.clock.steady();
            let replaced = || (self.shared.roll).was_replaced(&carried, &key, called, now);
            if why == EntryRefusal::NotPaired && replaced() {
                entry::busy()
            } else {
                entry::refuse(why)
            }
        };
        let device = match known() {
            Ok((device, _)) => device,
            Err(why) => return Ok(refuse(why)),
        };
        let Ok(bytes) = STANDARD.decode(upload.bytes) else {
            return Ok(entry::refuse(EntryRefusal::Invalid));
        };
        let large = (StatusCode::PAYLOAD_TOO_LARGE, "the picture is too large");
        if bytes.len() > UPLOAD_BYTES_MAX {
            return Err(large);
        }
        let picture = crate::picture::read(&bytes).map_err(|why| match why {
            FileMissing::TooLarge => large,
            _ => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "this is no picture that the service takes",
            ),
        })?;
        let kept = self
            .ask(|answer| Job::Upload(place, device, picture, bytes, answer))
            .await;
        // Judged again: the device may have been removed before its turn.
        if let Err(why) = known() {
            return Ok(refuse(why));
        }
        match kept {
            Some(Some(reference)) => Ok(http::json(StatusCode::OK, &reference)),
            Some(None) => Err((
                StatusCode::INSUFFICIENT_STORAGE,
                "there is no room for one more picture",
            )),
            None => Ok(entry::busy()),
        }
    }

    /// Gives an authorised device a file that stands in a message. The credential is judged as for `/session`, and
    /// not renewed. Its id is in the body, so that no address leads to it.
    async fn shown(
        &self,
        headers: &HeaderMap,
        called: Called<'_>,
        body: Incoming,
        stage: &watch::Sender<Stage>,
    ) -> Result<Response<Answer>, Refused> {
        self.page(headers, called)?;
        let text = entry::read(body, self.shared.limits.entry_body).await?;
        stage.send_replace(Stage::Arrived);
        let Ok(FileRequest { key, file_id }) = FileRequest::from_text(&text) else {
            return Ok(entry::refuse(EntryRefusal::Invalid));
        };
        let key = digest(key.0.as_bytes());
        let carried = entry::carried(headers, called);
        if let Err(why) = self.shared.roll.best(&carried, &key, called) {
            let was = |why: &EntryRefusal| *why == EntryRefusal::NotPaired;
            let now = self.clock.steady();
            let replaced = || (self.shared.roll).was_replaced(&carried, &key, called, now);
            return Ok(if was(&why) && replaced() {
                entry::busy()
            } else {
                entry::refuse(why)
            });
        }
        let Ok(place) = self.downloads.clone().try_acquire_owned() else {
            return Ok(entry::busy());
        };
        match self.ask(|answer| Job::FileBytes(file_id, answer)).await {
            None => Ok(entry::busy()),
            Some(None) => Err((StatusCode::NOT_FOUND, "there is no such file")),
            // Judged again: the device may have been removed before its turn.
            Some(Some(bytes)) => match self.shared.roll.best(&carried, &key, called) {
                Ok(_) => Ok(http::shown(bytes, place)),
                Err(why) => Ok(entry::refuse(why)),
            },
        }
    }

    /// Asks the core for a device. None when too many wait for it, and when it could not answer or is
    /// stopping. The place is taken here and no sooner: whoever has neither a right code nor a credential
    /// takes none, and one that sends its request slowly has its place among the handshakes alone.
    async fn ask<T>(&self, job: impl FnOnce(oneshot::Sender<T>) -> Job) -> Option<T> {
        let _place = self.entries.try_acquire().ok()?;
        let (answer, answered) = oneshot::channel();
        self.shared.queue.push(Lane::Entry, job(answer)).ok()?;
        answered.await.ok()
    }

    /// Whether a page sent the request, which only one that may connect does.
    fn page(&self, headers: &HeaderMap, called: Called<'_>) -> Result<bool, Refused> {
        let mut origins = headers.get_all(header::ORIGIN).iter();
        let Some(origin) = origins.next() else {
            return Ok(false);
        };
        // A page has the origin of whoever served it: the name and the port the browser called.
        // One that calls the service by those same two came from the service.
        let own = self.web.is_some() && called.is_origin(origin.as_bytes());
        if !own || origins.next().is_some() {
            return Err((StatusCode::FORBIDDEN, "this origin may not connect"));
        }
        Ok(true)
    }

    /// Judges an upgrade request that called the service by a name of its own. **This is the door**: a
    /// client gets no further without the credential of a device, and that device is who it is. The order
    /// is the design's, and all of it comes before any place is taken or counted. So a strange page, and
    /// then whoever has no credential, learns nothing of who is connected, and uses nothing up.
    fn upgrade(
        self: &Arc<Self>,
        request: &Request<()>,
        called: Called<'_>,
        pass: &mut Option<Pass>,
    ) -> Result<Response<Answer>, Refused> {
        let not_one = (StatusCode::UPGRADE_REQUIRED, "a WebSocket is opened here");
        let mut upgraded =
            create_response_with_body(request, Answer::empty).map_err(|_| not_one)?;
        let headers = request.headers();
        self.page(headers, called)?;
        let offered = || {
            headers
                .get_all(header::SEC_WEBSOCKET_PROTOCOL)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(','))
                .map(str::trim)
        };
        // The second half of the credential. One that is missing fits none.
        let key = offered().find_map(|protocol| protocol.strip_prefix(CLIENT_KEY_PREFIX));
        let key = digest(key.unwrap_or_default().as_bytes());
        let carried = entry::carried(headers, called);
        let device = match self.shared.roll.best(&carried, &key, called) {
            Ok((device, _)) => device,
            Err(why) => return Ok(entry::refuse(why)),
        };
        if !offered().any(|protocol| protocol == SUBPROTOCOL) {
            return Err((StatusCode::BAD_REQUEST, "offer the subprotocol foldbots"));
        }
        *pass = Some(match self.seat(device) {
            Some(seat) => Pass::Admitted(seat),
            None => {
                let full = (StatusCode::SERVICE_UNAVAILABLE, "too many connections");
                let permit = self.refusals.clone().try_acquire_owned();
                Pass::TooMany(permit.map_err(|_| full)?)
            }
        });
        let spoken = HeaderValue::from_static(SUBPROTOCOL);
        let headers = upgraded.headers_mut();
        headers.insert(header::SEC_WEBSOCKET_PROTOCOL, spoken);
        Ok(upgraded)
    }

    /// A place for one more connection of this device, when there is one.
    fn seat(self: &Arc<Self>, device: Authorised) -> Option<Seat> {
        let permit = self.connections.clone().try_acquire_owned().ok()?;
        let mut by_client = self
            .by_client
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let open = by_client.entry(device.client.clone()).or_default();
        if *open >= self.shared.limits.connections_per_client {
            return None;
        }
        *open += 1;
        drop(by_client);
        Some(Seat {
            door: self.clone(),
            device,
            _permit: permit,
        })
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let by_client = &self.door.by_client;
        let mut by_client = by_client.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(open) = by_client.get_mut(&self.device.client) {
            *open -= 1;
            if *open == 0 {
                by_client.remove(&self.device.client);
            }
        }
    }
}

/// Listens at `addr`. Every connection takes its send buffer from the listener: left alone, the
/// kernel grows each to megabytes (`tcp_wmem`), and those would wait for a client that does not
/// read without the service seeing them.
fn bind(addr: SocketAddr, limits: &Limits) -> io::Result<TcpListener> {
    let socket = if addr.is_ipv4() {
        TcpSocket::new_v4()
    } else {
        TcpSocket::new_v6()
    }?;
    socket.set_reuseaddr(true)?;
    socket.set_send_buffer_size(limits.kernel_bytes)?;
    // Without it Linux takes more only once a third of the buffer is free, so the service would
    // see a slow client take bytes in few and large steps. Other systems do without: the buffer
    // still bounds what they hold, and the steps are theirs.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    socket2::SockRef::from(&socket).set_tcp_notsent_lowat(limits.unsent_bytes)?;
    socket.bind(addr)?;
    socket.listen(1_024)
}

/// Lifts the bound on what is not sent yet, so that the buffer alone bounds what the kernel takes. The
/// service is leaving, and only what the kernel has can still arrive.
fn let_kernel_take_all(stream: &TcpStream) {
    // Refused only for a socket that is broken.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    socket2::SockRef::from(stream)
        .set_tcp_notsent_lowat(u32::MAX)
        .ok();
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let _ = stream;
}

async fn accept(listener: TcpListener, door: Arc<Door>) {
    let places = Places::new(
        door.shared.limits.handshakes,
        door.shared.limits.handshakes_kept,
        door.shared.limits.handshakes_kept_per_device,
    );
    let mut came = 0;
    let mut stopped = door.stopped.clone();
    let mut open = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            _ = stopped.wait_for(|stop| *stop) => break,
            Some(_) = open.join_next() => continue,
            accepted = listener.accept() => accepted,
        };
        match accepted {
            Ok((stream, _)) => {
                came += 1;
                if let Some(place) = places.take(came).await {
                    open.spawn(connection(stream, door.clone(), place));
                }
            }
            // Out of file descriptors, say: the next one may fare better.
            Err(_) => sleep(Duration::from_millis(50)).await,
        }
    }
    while open.join_next().await.is_some() {}
}

type Socket = WebSocketStream<Paced<TcpStream>>;

/// Hears the one request of a connection and answers it over HTTP. Gives back the WebSocket and its
/// pass when the request opened one. `place` is the connection's until then.
async fn asked(
    stream: TcpStream,
    door: &Arc<Door>,
    pace: &Arc<Pace>,
    place: Place,
) -> Option<(Socket, Pass)> {
    let shared = &door.shared;
    let mut stopped = door.stopped.clone();
    let (stage, heard) = watch::channel(Stage::Silent);
    let stream = Paced::new(
        stream,
        pace.clone(),
        door.stopped.clone(),
        let_kernel_take_all,
    );
    let pass = Mutex::new(None);
    let answer = service_fn(async |request: Request<Incoming>| {
        let answer = door.answer(request, &place, &pass, &stage).await;
        let is_refusal = answer.status().is_client_error() || answer.status().is_server_error();
        stage.send_replace(if is_refusal {
            Stage::Refused
        } else {
            Stage::Given
        });
        Ok::<_, Infallible>(answer)
    });
    let stream = Heard {
        stream,
        stage: stage.clone(),
    };
    let mut serving = http1::Builder::new()
        .keep_alive(false)
        // A client may end its side once it asked, and still read.
        .half_close(true)
        .header_read_timeout(None)
        .max_buf_size(shared.limits.request_head)
        .serve_connection(TokioIo::new(stream), answer);
    let served = tokio::select! {
        biased;
        // First, so that a request that is there already is still answered by one that must go.
        served = &mut serving => Some(served),
        () = place.makes_way(&shared.roll) => None,
        () = too_slow(heard, pace, &shared.timing) => None,
        _ = stopped.wait_for(|stop| *stop) => return None,
    };
    let (stream, early) = {
        let parts = serving.into_parts();
        (parts.io.into_inner().stream, parts.read_buf)
    };
    let pass = pass.into_inner().unwrap_or_else(PoisonError::into_inner);
    if let (Some(Ok(())), Some(pass)) = (&served, pass) {
        drop(place);
        let config = WebSocketConfig::default()
            .read_buffer_size(16 << 10)
            .write_buffer_size(0)
            // The library keeps its pongs here too, whether or not the client reads them.
            .max_write_buffer_size(FRAME_BYTES_MAX + 2 * PONGS_MAX)
            .max_message_size(Some(FRAME_BYTES_MAX))
            .max_frame_size(Some(FRAME_BYTES_MAX));
        // What the client sent behind its request is the start of its first frames.
        let early = early.to_vec();
        let socket =
            WebSocketStream::from_partially_read(stream, early, Role::Server, Some(config)).await;
        return Some((socket, pass));
    }
    let mut stream = stream.into_inner();
    let is_unreadable = |e: &hyper::Error| e.is_parse() || e.is_parse_too_large();
    let delivered = match served {
        Some(Ok(())) => true,
        // Few bytes, on a socket that got none before: the kernel takes them at once.
        Some(Err(e)) if is_unreadable(&e) => {
            let answer = http::unreadable(e.is_parse_too_large());
            stream.try_write(&answer).is_ok()
        }
        _ => false,
    };
    if delivered {
        // The kernel holds the last of it. A file may be on its way for a while yet.
        let given = *stage.borrow() == Stage::Given;
        let timing = &shared.timing;
        tokio::select! {
            () = let_go(&mut stream, REFUSED_READS) => {}
            () = place.makes_way(&shared.roll) => {}
            () = sleep(if given { timing.close_within } else { timing.close_hurried }) => {}
            _ = stopped.wait_for(|stop| *stop) => {}
        }
    }
    if !*stopped.borrow() {
        hang_up(stream);
    }
    None
}

/// Resolves when a connection took too long over its request, the service over the answer, or its client
/// over taking that.
async fn too_slow(mut heard: watch::Receiver<Stage>, pace: &Pace, timing: &Timing) {
    let asks = heard.wait_for(|stage| *stage != Stage::Silent);
    if timeout(timing.asks_within, asks).await.is_err() {
        return;
    }
    let arrives = heard.wait_for(|stage| stage.has_arrived());
    if timeout(timing.request_within, arrives).await.is_err() {
        return;
    }
    let answered = heard.wait_for(|stage| stage.is_answered());
    if timeout(timing.answered_within, answered).await.is_err() {
        return;
    }
    stalled(pace, timing.takes_within).await;
}

async fn connection(stream: TcpStream, door: Arc<Door>, place: Place) {
    let mut stopped = door.stopped.clone();
    // A refused write is an error the write itself reports.
    stream.set_nodelay(true).ok();
    let pace = Arc::new(Pace::default());
    let Some((mut socket, pass)) = asked(stream, &door, &pace, place).await else {
        return;
    };
    let deadline = Instant::now() + door.shared.limits.hello_within;
    let seat = match pass {
        Pass::Admitted(seat) => seat,
        Pass::TooMany(_permit) => {
            let hurried = door.shared.timing.close_hurried;
            let tell = async {
                let why = Ending::Closed(CloseReason::TooManyConnections);
                timeout(hurried, socket.send(close_frame(&why))).await.ok();
                let mut stream = socket.into_inner().into_inner();
                timeout(hurried, let_go(&mut stream, REFUSED_READS))
                    .await
                    .ok();
                hang_up(stream);
            };
            // A client that was refused holds no stop up.
            tokio::select! {
                () = tell => {}
                _ = stopped.wait_for(|stop| *stop) => {}
            }
            return;
        }
    };

    let shared = &door.shared;
    let conn = Arc::new(Conn {
        id: door.next_id.fetch_add(1, Ordering::Relaxed),
        out: shared
            .waiting
            .outbox(shared.limits.bytes_per_connection, pace.clone()),
        seat,
        in_flight: AtomicUsize::new(0),
        greeted: AtomicBool::new(false),
    });
    let (mut sink, mut frames) = socket.split();
    let end = |why: Ending| {
        let job = Job::End(conn.clone(), why.clone());
        // A closed queue means the service is stopping, and the connection with it.
        if shared.queue.push(Lane::Conn(conn.id), job).is_err() {
            conn.out.end(why);
        }
    };
    let timing = &shared.timing;
    let (wrote, mut time_is_up) = {
        let mut writing = pin!(write(&mut sink, &conn.out).fuse());
        let why = tokio::select! {
            why = read(&mut frames, &conn, &door, &pace, deadline) => why,
            _ = stopped.wait_for(|stop| *stop) => Ending::Closed(CloseReason::GoingAway),
            // The core or the outbox ended it: the first reason holds.
            why = conn.out.ended() => why,
            // Its credential is good no more. The core cuts those it welcomed itself, before it tells
            // anyone. This is for one that did not say `hello` yet.
            why = shared.roll.until_ends(&conn.seat.device) => {
                conn.out.cut(Ending::Closed(why.clone()));
                Ending::Closed(why)
            }
            () = &mut writing => Ending::Gone,
        };
        // No one is there to answer. Otherwise the commands before what ended the connection are
        // still answered, unless the service stops.
        if why == Ending::Gone {
            conn.out.cut(Ending::Gone);
        }
        end(why);
        let why = loop {
            tokio::select! {
                why = conn.out.ended() => break why,
                () = &mut writing, if !writing.is_terminated() => {}
                _ = stopped.wait_for(|stop| *stop) => {
                    conn.out.end(Ending::Closed(CloseReason::GoingAway));
                }
            }
        };
        // However long the core took to answer those, the client's time starts now. The core let go of
        // this connection by here, so its device may be removed and no one else cuts it.
        let conn = &conn;
        let is_out = async move {
            let why = shared.roll.until_ends(&conn.seat.device).await;
            conn.out.cut(Ending::Closed(why));
        };
        let mut time_is_up = Box::pin(time_is_up(why.is_patient(), timing, stopped, is_out));
        if !writing.is_terminated() {
            tokio::select! {
                () = &mut writing => {}
                () = stalled(&pace, timing.takes_within) => {}
                () = &mut time_is_up => {}
            }
        }
        (writing.is_terminated(), time_is_up)
    };
    let Ok(socket) = sink.reunite(frames) else {
        return;
    };
    let mut stream = socket.into_inner().into_inner();
    if wrote {
        // The kernel holds the last of it, and the client ends its side once it read the close
        // frame.
        tokio::select! {
            () = let_go(&mut stream, shared.limits.read_after_close) => {}
            () = &mut time_is_up => {}
        }
    }
    // The process leaves, and what the kernel has can go on without it: there is no next connection
    // to add to it.
    if !*door.stopped.borrow() {
        hang_up(stream);
    }
}

/// Resolves when a client whose connection ends had the time it may take, or soon after the
/// service began to stop or its device `is_out`.
async fn time_is_up(
    patient: bool,
    timing: &Timing,
    mut stopped: watch::Receiver<bool>,
    is_out: impl Future<Output = ()>,
) {
    if patient {
        tokio::select! {
            () = sleep(timing.close_within) => return,
            _ = stopped.wait_for(|stop| *stop) => {}
            () = is_out => {}
        }
    }
    sleep(timing.close_hurried).await;
}

/// Resolves once the client took nothing for as long as `stall`.
async fn stalled(pace: &Pace, stall: Duration) {
    let mut since = Instant::now();
    loop {
        sleep_until(since + stall).await;
        let took = pace.took();
        if took <= since {
            return;
        }
        since = took;
    }
}

/// Waits until the client took everything and ended its side. Reads and throws away what it still
/// sends: closing a socket with bytes unread resets it, and the client could then lose the close
/// frame and its reason. One that sends more than `most` bytes loses it.
async fn let_go(stream: &mut TcpStream, most: usize) {
    stream.shutdown().await.ok();
    let mut dropped = [0; 16 << 10];
    let mut read = 0;
    while read < most {
        match stream.read(&mut dropped).await {
            Ok(n) if n > 0 => read += n,
            // It may have ended its side before it read all, and still be reading. On Linux the socket
            // has a peer until the last byte reached it, or the connection broke. The crate's docs say
            // what follows where that is not so.
            _ => {
                while stream.peer_addr().is_ok() {
                    sleep(Duration::from_millis(20)).await;
                }
                return;
            }
        }
    }
}

/// Closes a socket, and has the kernel let go of what the client did not take. Left alone, the
/// kernel goes on trying to deliver it for minutes, on a socket no one counts any more. A client
/// that took everything and ended its side notices nothing.
fn hang_up(stream: TcpStream) {
    // Refused only for a socket that is broken, and that one holds nothing.
    stream.set_zero_linger().ok();
}

/// Reads commands and queues them, until the connection ends. Says why it did. When no byte moved
/// to or from the client for long, it is asked whether it is there, once, and then given up.
async fn read(
    frames: &mut SplitStream<Socket>,
    conn: &Arc<Conn>,
    door: &Door,
    pace: &Pace,
    deadline: Instant,
) -> Ending {
    let shared = &door.shared;
    let Timing {
        ping_after,
        give_up_after,
        ..
    } = shared.timing;
    let mut bucket = Bucket::new(shared.limits.frames_per_second);
    let mut said_hello = false;
    // Since when nothing moved, as far as this task knows, and when it sent a ping since.
    let mut quiet = (Instant::now(), None);
    loop {
        let next = if conn.greeted.load(Ordering::Relaxed) {
            let (since, pinged) = quiet;
            // The time to answer starts with the ping, however late that was.
            let until = pinged.map_or(since + ping_after, |at: Instant| at + give_up_after);
            match timeout_at(until, frames.next()).await {
                Ok(next) => next,
                // A part of a frame, either way: the client is there, and the line is slow.
                Err(_) if pace.moved() > since => {
                    quiet = (pace.moved(), None);
                    continue;
                }
                Err(_) if pinged.is_some() => return Ending::Closed(CloseReason::Silent),
                Err(_) => {
                    conn.out.ping();
                    quiet.1 = Some(Instant::now());
                    continue;
                }
            }
        } else {
            match timeout_at(deadline, frames.next()).await {
                Ok(next) => next,
                Err(_) if conn.greeted.load(Ordering::Relaxed) => continue,
                Err(_) => return Ending::Closed(CloseReason::HelloTimeout),
            }
        };
        let (text, size) = match next {
            Some(Ok(Message::Text(text))) => {
                let size = text.len();
                (Some(text), size)
            }
            Some(Ok(Message::Ping(ping))) => {
                conn.out.pong(ping.len());
                (None, 0)
            }
            Some(Ok(Message::Pong(_))) => (None, 0),
            Some(Ok(Message::Binary(_) | Message::Frame(_))) => {
                return Ending::Closed(CloseReason::UndecodableFrame);
            }
            Some(Ok(Message::Close(_))) | None => return Ending::Gone,
            Some(Err(e)) => return broken(&e),
        };
        if let Some(text) = text {
            let Ok(envelope) = CommandEnvelope::from_text(&text) else {
                return Ending::Closed(CloseReason::UndecodableFrame);
            };
            drop(text);
            let first_hello = !said_hello && matches!(envelope.command, Command::Hello(_));
            said_hello |= first_hello;
            queue(conn, door, envelope, first_hello);
        }
        sleep(bucket.take(1.0 + size as f64 / 65_536.0)).await;
        quiet = (Instant::now(), None);
    }
}

/// Queues a command, or says that it cannot be taken now, when as many as may be are in flight. A connection's first
/// `hello` always has room: without it the connection is good for nothing.
fn queue(conn: &Arc<Conn>, door: &Door, envelope: CommandEnvelope, first_hello: bool) {
    let shared = &door.shared;
    let taken = conn.in_flight.fetch_add(1, Ordering::Relaxed);
    if taken >= shared.limits.commands_in_flight && !first_hello {
        conn.in_flight.fetch_sub(1, Ordering::Relaxed);
        let reply = not_now(&envelope.command);
        let reply = reply_frame(&door.clock, &envelope.command_id, reply);
        return conn.out.push(reply);
    }
    let job = Job::Command(conn.clone(), Box::new(envelope));
    // Refused only when the service is stopping: the client sends it again to the next one.
    shared.queue.push(Lane::Conn(conn.id), job).ok();
}

/// What a read error means. One the peer's frames caused is a frame no one can decode; any
/// other means the connection broke.
fn broken(error: &Error) -> Ending {
    match error {
        Error::Protocol(ProtocolError::ResetWithoutClosingHandshake) => Ending::Gone,
        Error::Capacity(_) | Error::Utf8(_) | Error::Protocol(_) => {
            Ending::Closed(CloseReason::UndecodableFrame)
        }
        _ => Ending::Gone,
    }
}

fn close_frame(ending: &Ending) -> Message {
    let (code, reason) = ending.frame();
    Message::Close(Some(CloseFrame {
        code: code.into(),
        reason: reason.into(),
    }))
}

/// Writes what waits for the connection, then its close frame.
async fn write(sink: &mut SplitSink<Socket, Message>, out: &Outbox) {
    // What was being written when the connection was cut: the library may still hold it.
    let mut held = 0;
    loop {
        let (cost, message) = match out.next().await {
            Next::Frame(frame) => (frame.len(), Some(Message::Text(frame))),
            Next::Pong(cost) => (cost, None),
            Next::Ping(cost) => (cost, Some(Message::Ping(Bytes::new()))),
            Next::Close(why) => {
                // The client may be gone, or not reading: it learns the reason if it can.
                sink.send(close_frame(&why)).await.ok();
                out.written(held);
                return;
            }
        };
        let write = async {
            match message {
                Some(message) => sink.send(message).await,
                None => sink.flush().await,
            }
        };
        let sent = tokio::select! {
            sent = write => sent.is_ok(),
            () = out.is_cut() => {
                held += cost;
                continue;
            }
        };
        out.written(cost);
        if !sent {
            return;
        }
    }
}
