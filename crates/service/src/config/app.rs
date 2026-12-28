//! The `app` section: what a bot the owner's file does not name is made from, and the judging of
//! one such bot against every other bot and every path of the owner's.
//!
//! ```json
//! "app": {
//!   "home": "/home/owner/.foldbots",
//!   "never": ["/home/owner/miniconda3"],
//!   "not_searched": ["/home/owner/.cache/agents"],
//!   "models": { "strongest": "...", "fastest": "..." },
//!   "bot": { "provider": "claude-code", "launch": { "home": "...", "tools": {}, "...": "..." } }
//! }
//! ```
//!
//! - `home` holds the node's records and every such bot's own places ([`crate::records`]): a folder
//!   of this user's, mode `0700`, apart from every place of the file's bots, and not in
//!   `~/.local` or `~/.config`, where the jail lets no bot write.
//! - `never` names folders no such bot may work in, below or above. It only forbids.
//! - `not_searched` names folders that the look for where the home's hidden files lead does not go into,
//!   for they are too big. No program of the owner's may read settings there: what a link in one leads to
//!   is not known ([`crate::folders`]). A link into one closes it. Each is written as a path inside a hidden
//!   folder of the home. One that leads to settings, or through a place where a bot writes, is searched all
//!   the same, and the terminal says so.
//! - `models` says which model each word of the app is. The node checks that both are there and
//!   uses neither.
//! - `bot` is the mould: an entry of `bots` without what the node makes for each. That is its places
//!   and, in `launch.env`, the provider's `HOME`: the bot's own state folder. Its `launch.home` is the
//!   owner's home, where those bots' folders are ([`crate::folders`]). Its `launch.protect` always
//!   has [`PROTECTED`].
//!
//! With no wall ([`Wall::None`]) those bots have none either: the mould has nothing of the jail's, `HOME`
//! is the owner's own, and nothing is protected.
//!
//! A fault in the section refuses the whole file, as any other of the owner's does. A fault in what
//! the mould names (a tool, the login) refuses each bot made from it, alone. So does a fault in a
//! record its bot. Two things together stop the node: a path of the owner's, the mould's too, and a
//! record whose bot writes where that is. The node runs, reads as a secret or obeys each of them:
//!
//! - the launcher, the tools, the engine's program, and `run`, whose programs the engine starts;
//! - the configuration, the credential, the logins and the engine's session;
//! - the policy; the extra root, which says whom an exit gives the credential to; a `launch.home`,
//!   whose settings the launcher's git follows outside every jail; and the engine's own folder,
//!   with its secrets, its state and programs it runs.

use std::time::Duration;

use serde_json::json;

use super::*;
use crate::folders::{Looks, Plan, holds_programs, may_be_left_out};
use crate::steps::Steps;

/// What programs of the owner's run or obey in a project without being asked: no bot from the app writes
/// them.
pub const PROTECTED: [&str; 9] = [
    ".claude",
    ".mcp.json",
    ".vscode",
    ".idea",
    ".envrc",
    ".husky",
    ".githooks",
    ".gitattributes",
    ".lfsconfig",
];

/// What a launcher's settings hold that the node makes for each bot, besides [`SERVICE_OWNED`].
const MADE_FOR_EACH: [&str; 4] = ["project", "private", "state", "socket_dir"];

/// The highest generation a bot may have. With [`MAX_BOT_ID`] it bounds the path of its socket.
pub const MAX_GENERATION: u32 = node_protocol::GENERATION_MAX;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AppFile {
    home: PathBuf,
    #[serde(default)]
    never: Vec<PathBuf>,
    #[serde(default)]
    not_searched: Vec<PathBuf>,
    models: Models,
    pub(super) bot: Mould,
}

/// The model each word of the app stands for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    pub strongest: String,
    pub fastest: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mould {
    provider: String,
    #[serde(default)]
    pub(super) model_credential: Option<String>,
    #[serde(default)]
    pub(super) claude_config_dir: Option<PathBuf>,
    launch: Map<String, Value>,
}

/// The section, checked.
#[derive(Clone, Debug)]
pub struct App {
    pub home: OwnerPath,
    pub models: Models,
    /// Told after each thing the node does for a bot from the app.
    pub steps: Steps,
    /// When the node looks for where the hidden files of the owner's home lead.
    pub looks: Looks,
    /// How long a step may take that is asked for with no limit of its own.
    pub within: Duration,
    /// How long a bot may take to come up at a start of the node, or once it waited. As long as it takes:
    /// nothing else waits for it.
    pub up_within: Duration,
    /// The owner's home.
    owner: PathBuf,
    never: Vec<PathBuf>,
    /// The owner's folders no look for links goes into, as the file names them.
    not_searched: Vec<PathBuf>,
    mould: Mould,
    /// The node's.
    wall: Wall,
}

/// A bot from the app whose places are apart from every other bot's. They stay its own while its
/// record is there, whatever else is wrong with it.
#[derive(Clone, Debug)]
pub(crate) struct Claim {
    entry: BotFile,
    places: Vec<Place>,
}

impl Claim {
    /// The folder it works in.
    pub(crate) fn folder(&self) -> &Path {
        let project = self.places.iter().find(|p| p.role == Role::Project);
        project.map_or(Path::new("/"), |project| &project.path)
    }
}

/// A path of the owner's where a bot from the app writes.
pub(crate) struct InReach {
    /// Which path, and in which folder of the bot's.
    pub what: String,
    /// It is in the bot's own places, and not in the folder it works in.
    pub own: bool,
    /// It is `run`, whose programs the engine starts.
    pub run: bool,
    /// It is itself a credential.
    pub secret: bool,
    /// Every path of the owner's there that is or holds a credential, by its field: the bot may have
    /// read it. This one, or another.
    pub secrets: Vec<String>,
}

/// Whether a bot that has the path of `field` may have a credential from it.
fn holds_a_credential(field: &str, kind: OwnerKind) -> bool {
    match kind {
        // The configuration is closed to others, names where each credential is, and holds none.
        OwnerKind::Secret => field != "the configuration",
        // The engine's own folder has its secrets in it. `run` has only what the node writes there.
        OwnerKind::Folder => field != "run",
        OwnerKind::Program | OwnerKind::File | OwnerKind::Home => false,
    }
}

impl Mould {
    /// The home its bots' launcher settings name, whatever else is wrong with them.
    pub(super) fn home(&self) -> Option<&Path> {
        self.launch
            .get("home")
            .and_then(Value::as_str)
            .map(Path::new)
    }

    /// The entry of `bots` that `id` would have, working in `folder`, its own places in `own`.
    fn entry(&self, id: &str, folder: &Path, own: &Path, wall: Wall) -> BotFile {
        let mut launch = self.launch.clone();
        for (name, path) in [
            ("project", folder.to_owned()),
            ("private", own.join("private")),
            ("state", own.join("state")),
        ] {
            launch.insert(name.into(), path.to_string_lossy().into());
        }
        // Behind a wall, without one a provider takes the owner's own home, where the jail lets it write nothing.
        // An `env` that is no list is left for `owner_variables` to refuse.
        let env = launch
            .entry("env")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let (Value::Array(env), Wall::Jail) = (env, wall) {
            env.push(json!(["HOME", own.join("state").to_string_lossy()]));
        }
        BotFile {
            id: id.to_owned(),
            provider: self.provider.clone(),
            socket_dir: own.join("exit"),
            model_credential: self.model_credential.clone(),
            claude_config_dir: self.claude_config_dir.clone(),
            launch,
        }
    }
}

impl App {
    /// The section `file`, against `owner`'s places.
    pub(super) fn check(file: AppFile, owner: &Owner, wall: Wall) -> Result<App, ConfigError> {
        let fail = |what: String| ConfigError(format!("the app section: {what}"));
        let (home, mut mould) = (file.home, file.bot);
        if wall == Wall::Jail {
            let protect = mould
                .launch
                .entry("protect")
                .or_insert_with(|| Value::Array(Vec::new()));
            // One that is no list is left for the launcher's settings to refuse.
            if let Value::Array(protect) = protect {
                let missing = PROTECTED.map(Value::from);
                let missing = missing.into_iter().filter(|path| !protect.contains(path));
                protect.extend(missing.collect::<Vec<_>>());
            }
        }
        let named = MADE_FOR_EACH.iter().chain(&SERVICE_OWNED);
        if let Some(field) = named
            .into_iter()
            .find(|field| mould.launch.contains_key(**field))
        {
            return Err(fail(format!(
                "bot.launch names {field:?}, which the node makes for each bot"
            )));
        }
        let mut env = mould
            .launch
            .get("env")
            .and_then(Value::as_array)
            .into_iter();
        if env.any(|env| env.iter().any(|pair| pair[0] == "HOME")) {
            let what = "bot.launch.env names HOME, which the node makes for each bot";
            return Err(fail(what.into()));
        }
        let entry = mould.entry("bot", Path::new("/project"), Path::new("/own"), wall);
        let read = settings(&entry, wall).map_err(|why| fail(format!("bot: {why}")))?;
        for (word, model) in [
            ("strongest", &file.models.strongest),
            ("fastest", &file.models.fastest),
        ] {
            if model.is_empty() || model.chars().any(char::is_control) {
                return Err(fail(format!("models.{word} names no model")));
            }
        }
        if let Some(path) = file.never.iter().find(|path| !path.is_absolute()) {
            return Err(fail(format!(
                "never {} is not an absolute path",
                path.display()
            )));
        }
        let owners_home = read.launch.home.canonicalize();
        let owners_home = owners_home.unwrap_or_else(|_| read.launch.home.clone());
        // The owner may write the home by another name than it resolves to.
        let not_searched = file.not_searched.into_iter().map(|path| {
            let inside = path.strip_prefix(&read.launch.home);
            inside.map_or_else(|_| path.clone(), |inside| owners_home.join(inside))
        });
        let not_searched = not_searched.collect();
        // Not kept among the paths known to be the owner's: the bots' own places are in it.
        let places: Vec<&Place> = owner.places.iter().collect();
        let home = owner
            .judge("home", &home, OwnerKind::Folder, &places)
            .map_err(fail)?;
        private_folder("the app section: home", home.path())?;
        if let Some(closed) = [".local", ".config"]
            .iter()
            .map(|name| read.launch.home.join(name))
            .find(|closed| home.path().starts_with(closed))
        {
            return Err(fail(format!(
                "home {} is in {}, where the jail lets no bot write. Name a folder outside it, \
                 such as .foldbots in the owner's home",
                home.path().display(),
                closed.display()
            )));
        }
        let app = App {
            home,
            models: file.models,
            steps: Steps::default(),
            looks: Looks::default(),
            within: node_protocol::ANSWER_WITHIN,
            up_within: Duration::from_secs(3600),
            owner: owners_home,
            never: file.never,
            not_searched,
            mould,
            wall,
        };
        let longest = app
            .own(&"x".repeat(MAX_BOT_ID), MAX_GENERATION)
            .join("exit")
            .join(node::SOCKET_NAME);
        let over = longest
            .as_os_str()
            .len()
            .saturating_sub(node::MAX_SOCKET_PATH);
        if over > 0 {
            return Err(fail(format!(
                "home {} is {over} bytes too long: a bot's socket there would not fit the {} a \
                 socket's path may have",
                app.home.path().display(),
                node::MAX_SOCKET_PATH
            )));
        }
        Ok(app)
    }

    /// Whether the bots of this section may have the owner's Claude login: by the same words that
    /// count in [`Config::asks_for_login`].
    pub fn on_login(&self) -> bool {
        let mould = &self.mould;
        self.wall == Wall::Jail
            && (mould.model_credential.is_some() || mould.claude_config_dir.is_some())
    }

    /// The owner's paths the mould names, each by its field and where it leads. They pass or not with
    /// each bot made from it, so none is among the paths known to be the owner's before one did.
    fn named(&self) -> Vec<Known> {
        let tools = self.mould.launch.get("tools").and_then(Value::as_object);
        let tools = tools.into_iter().flatten().filter_map(|(name, path)| {
            let field = format!("app.bot.launch.tools.{name}");
            Some((field, PathBuf::from(path.as_str()?), OwnerKind::Program))
        });
        let mould = &self.mould;
        // Only here is it a program of the host's.
        let provider = mould.launch.get("provider").and_then(Value::as_str);
        let provider = provider.filter(|_| self.wall == Wall::None).map(|path| {
            let field = "app.bot.launch.provider".to_owned();
            (field, PathBuf::from(path), OwnerKind::Program)
        });
        let logins = login_folders_of(mould.claude_config_dir.as_ref(), mould.home());
        let login = logins.first().filter(|_| self.on_login()).map(|folder| {
            let field = "the Claude Code login of app.bot".to_owned();
            (field, folder.join(claude_login::FILE), OwnerKind::Secret)
        });
        let home = mould.home().map(|home| {
            (
                "app.bot.launch.home".to_owned(),
                home.to_owned(),
                OwnerKind::Home,
            )
        });
        tools
            .chain(provider)
            .chain(login)
            .chain(home)
            .filter_map(|(field, path, kind)| Some((field, leads_to(&path).ok()?, kind)))
            .collect()
    }

    /// The owner's home, as it resolves. A folder the socket names is below it.
    pub fn owners_home(&self) -> &Path {
        &self.owner
    }

    /// The folders no look for links goes into, as each resolves now, where the bots write in `bots`. And
    /// what there is to say of each other one that the file names: it is looked in.
    pub(crate) fn left_out(&self, bots: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
        let (mut left_out, mut others) = (Vec::new(), Vec::new());
        for path in &self.not_searched {
            match may_be_left_out(&self.owner, path, bots) {
                Ok(end) => left_out.push(end),
                Err(why) => others.push(format!(
                    "not_searched: {} {why}. It is searched all the same",
                    path.display()
                )),
            }
        }
        (left_out, others)
    }

    /// The folder of the socket the node is asked by, and of the bots' records.
    pub(crate) fn node(&self) -> PathBuf {
        self.home.path().join("node")
    }

    /// The socket the node is asked by.
    pub fn socket(&self) -> PathBuf {
        self.node().join(node_protocol::SOCKET_NAME)
    }

    /// `folder` as it is named from the owner's home on.
    pub(crate) fn relative(&self, folder: &str) -> Option<String> {
        let rest = Path::new(folder).strip_prefix(&self.owner).ok()?;
        rest.to_str()
            .filter(|rest| !rest.is_empty())
            .map(Into::into)
    }

    /// What the mould shows every bot made from it.
    fn read_only(&self) -> impl Iterator<Item = PathBuf> {
        let paths = self.mould.launch.get("read_only").and_then(Value::as_array);
        let paths = paths.into_iter().flatten().filter_map(Value::as_str);
        paths.map(PathBuf::from)
    }

    /// The folder of all of `bot`'s own places.
    pub(crate) fn places(&self, bot: &str) -> PathBuf {
        self.home.path().join("bots").join(bot)
    }

    /// The folder of `bot`'s own places in `generation`.
    pub(crate) fn own(&self, bot: &str, generation: u32) -> PathBuf {
        self.places(bot).join(format!("g{generation}"))
    }
}

/// `id` as a bot of the app's: one the file could name, in lower case.
pub(crate) fn check_app_id(id: &str) -> Result<(), String> {
    check_id(id).map_err(|e| e.0)?;
    match id.bytes().any(|b| b.is_ascii_uppercase()) {
        true => Err(format!("the bot id {id:?} is not in lower case")),
        false => Ok(()),
    }
}

impl Config {
    /// Whether the file names `bot`, in any letter case, refused or not.
    pub(crate) fn names(&self, bot: &str) -> bool {
        let mut places = self.owner.places.iter();
        places.any(|place| place.bot.eq_ignore_ascii_case(bot))
    }

    /// The places of `bot`, a bot of `app`'s that works in `folder`, if none touches a place of the
    /// file's bots or of `others`.
    pub(crate) fn claim(
        &self,
        app: &App,
        bot: &str,
        generation: u32,
        folder: &Path,
        others: &[&Claim],
    ) -> Result<Claim, String> {
        let info = mountinfo().map_err(|e| e.0)?;
        let own = app.own(bot, generation);
        let entry = app.mould.entry(bot, folder, &own, app.wall);
        // Nothing ever ran there, and with it as its own no other bot would have a place.
        if !apart(&info, app.home.path(), folder)? {
            return Err(format!(
                "its project {} is, holds or is inside the folder of the node's own records, {}",
                folder.display(),
                app.home.path().display()
            ));
        }
        // Its own links need no look: one on the way to a place refuses the bot in `place`.
        let (places, _) = declared(&entry).map_err(|e| e.0)?;
        let taken = others.iter().flat_map(|other| &other.places);
        for other in self.owner.places.iter().chain(taken) {
            for place in &places {
                apart_pair(&info, place, other).map_err(|e| e.0)?;
            }
        }
        out_of_reach(&info, &self.links, &places).map_err(|e| e.0)?;
        Ok(Claim { entry, places })
    }

    /// Whether `folder` is, holds or is inside `path`.
    pub(crate) fn touches(&self, path: &Path, folder: &Path) -> Result<bool, String> {
        let info = mountinfo().map_err(|e| e.0)?;
        let (_, end) = follow(path);
        apart(&info, &end, folder).map(|apart| !apart)
    }

    /// Which folders of the home a bot of `app`'s may have, besides those of `taken`, the bots from the
    /// app, and `told`, what the service that asks says is its own.
    pub(crate) fn plan(
        &self,
        app: &App,
        told: &[PathBuf],
        mut taken: Vec<(String, PathBuf)>,
    ) -> Plan {
        let mut never = vec![(
            "the folder of the node's own records".to_owned(),
            app.home.path().to_owned(),
        )];
        // Who writes in the folder of a file puts another in its place. A home is judged by itself.
        let not_the_home = |path: &Path| !app.owner.starts_with(path);
        let mut programs = Vec::new();
        for (field, path, kind) in self.owner.known().into_iter().chain(app.named()) {
            let holder = path.parent().filter(|holder| not_the_home(holder));
            match (kind, holder) {
                (OwnerKind::Folder, _) => never.push((field, path)),
                (OwnerKind::Home, _) | (_, None) => {}
                (kind, Some(holder)) => {
                    if kind == OwnerKind::Program {
                        programs.push(holder.to_owned());
                    }
                    never.push((format!("the folder of {field}"), holder.to_owned()));
                }
            }
        }
        for login in &self.login_folders {
            never.push(("the folder of a Claude Code login".into(), login.clone()));
        }
        for shown in app.read_only() {
            never.push(("what every bot from the app reads".into(), shown));
        }
        for path in &app.never {
            programs.push(follow(path).1);
            never.push(("a folder the app section forbids".into(), path.clone()));
        }
        for holder in programs.iter().filter_map(|path| holds_programs(path)) {
            if not_the_home(&holder) {
                never.push(("a set of programs of the owner's".into(), holder));
            }
        }
        for path in told {
            let what = "a folder of the service that asks for bots";
            never.push((what.into(), path.clone()));
        }
        for place in &self.owner.places {
            match place.role {
                Role::Project | Role::ReadOnly => {
                    taken.push((place.bot.clone(), place.path.clone()));
                }
                role => never.push((
                    format!("bot {}'s {}", place.bot, role.name()),
                    place.path.clone(),
                )),
            }
        }
        Plan {
            home: app.owner.clone(),
            never,
            taken,
        }
    }

    /// Where the bots write: all that is `app`'s own, the folders of its bots, `taken`, and of each bot of
    /// the file what its jail shows it to write, which is its project, its state folder and the git
    /// directory in the launcher's folder.
    pub(crate) fn written_by_bots(&self, app: &App, taken: Vec<PathBuf>) -> Vec<PathBuf> {
        let own = self.owner.places.iter().filter(|place| match place.role {
            Role::Project | Role::State | Role::Private => true,
            Role::Socket | Role::ReadOnly => false,
        });
        let own = own.map(|place| place.path.clone());
        let mut all = vec![app.home.path().to_owned()];
        all.extend(own.chain(taken));
        all
    }

    /// The first path of the owner's that is where `bot`, a bot of `app`'s, writes: in its own places,
    /// of whatever generation, or in `folder`, where it works.
    pub(crate) fn in_reach(
        &self,
        app: &App,
        bot: &str,
        folder: Option<&Path>,
    ) -> Result<Option<InReach>, String> {
        let info = mountinfo().map_err(|e| e.0)?;
        let own = app.places(bot);
        // A folder that leads nowhere holds nothing, and refuses its bot alone.
        let folder = folder.and_then(|folder| leads_to(folder).ok());
        let places = [(Some(own), true), (folder, false)];
        let mut first: Option<InReach> = None;
        let mut secrets = Vec::new();
        for (field, path, kind) in self.owner.known().into_iter().chain(app.named()) {
            for (place, own) in &places {
                let Some(place) = place else { continue };
                if not_at_or_below(&info, &path, place)? {
                    continue;
                }
                let named = format!("{field} {}", path.display());
                let secret = holds_a_credential(&field, kind);
                first.get_or_insert_with(|| InReach {
                    what: format!("{named} is in {}", place.display()),
                    own: *own,
                    run: field == "run",
                    secret: secret && kind == OwnerKind::Secret,
                    secrets: Vec::new(),
                });
                if secret {
                    secrets.push(named);
                }
                break;
            }
        }
        Ok(first.map(|first| InReach { secrets, ..first }))
    }

    /// The bot of `claim`, its places there now, judged by every rule for a bot of the file, and
    /// against every path known to be the owner's.
    pub(crate) fn judge(
        &self,
        app: &App,
        claim: &Claim,
        others: &[&Claim],
    ) -> Result<BotConfig, String> {
        let info = mountinfo().map_err(|e| e.0)?;
        let bot = place(&info, claim.entry.clone(), self.wall).map_err(|refusal| refusal.reason)?;
        let touches = |place: &Place, what: &str, path: &Path| {
            format!(
                "its {} {} is, holds or is inside {what} {}",
                place.role.name(),
                place.path.display(),
                path.display()
            )
        };
        for (field, path, kind) in self.owner.known() {
            for place in &claim.places {
                if !kept_from(&info, &path, kind, place)? {
                    return Err(touches(place, &format!("the owner's {field},"), &path));
                }
            }
        }
        for place in &claim.places {
            let shown = matches!(place.role, Role::Project | Role::ReadOnly);
            if shown && !apart(&info, app.home.path(), &place.path)? {
                let what = "the folder of the node's own records,";
                return Err(touches(place, what, app.home.path()));
            }
            for never in app.never.iter().filter(|_| place.role == Role::Project) {
                let at = leads_to(never).unwrap_or_else(|_| never.clone());
                if !apart(&info, &at, &place.path)? {
                    return Err(touches(place, "a folder the app section forbids,", never));
                }
            }
        }
        let all = others.iter().flat_map(|other| &other.places);
        let owner = Owner {
            places: self
                .owner
                .places
                .iter()
                .chain(all)
                .chain(&claim.places)
                .cloned()
                .collect(),
            known: Arc::default(),
        };
        let bot = shows_no_login(&info, &owner, &logins(&self.login_folders), bot)?;
        owners_of(&owner, bot)
    }
}
