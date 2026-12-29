//! The broker: the one trusted component that decides what a bot may ask the engine to do.
//!
//! A bot's provider runs in a sandbox whose only way out is its exit's socket. The exit hands
//! every `/mcp` request to a [`node::ToolsEndpoint`] with the [`node::BotId`] of the socket it
//! arrived on. [`Broker`] is that endpoint. It speaks a small subset of MCP, checks each tool call
//! against the node's policy file, and only then asks the [`Engine`], which holds a session with
//! power over every project. An error here is a full compromise, so the crate stays small and
//! knows no engine's types.
//!
//! # What it guarantees
//!
//! - **Identity is the exit's.** The gate takes the bot from the argument the exit passes. No
//!   field, header or session id of a request names or changes it.
//! - **No valid policy, no call.** The policy is a local file with a format and a revision,
//!   read by [`Broker::open`] and again on each [`Broker::reload`]. A file that cannot be read,
//!   does not parse exactly, has another format, has a revision older than one already loaded,
//!   or changed and kept the revision already loaded leaves the broker with no policy, and every
//!   tool call is refused until a reload succeeds. Reloads run one at a time, each reading the
//!   file when its turn comes, so overlapping reloads install the newest file and never undo a
//!   later failure. A bot the policy does not name is refused every tool call. `initialize`,
//!   `ping`, `tools/list` and the two notifications answer any bot, with or without a policy:
//!   they show only the wire and the tool list, the same for every bot.
//! - **Per bot: projects, operations, budget.** A bot sees only the projects its policy names
//!   with a non-empty access list.
//!   `read` lets it list and read a project's threads; `launch` lets it start threads there. A
//!   bot that reads no project is refused every listing and read before the engine is asked, so
//!   it cannot spend the engine's time at all.
//! - **Reads are checked against the engine's state.** A thread's project comes from the engine,
//!   not from the bot, and is checked after the engine answers, against the policy as it is
//!   then. A listing asks the engine for a project only while the bot reads it, and shows what
//!   it got only for the projects the bot still reads once every answer is in; a listing left
//!   with none it may read is refused. A thread outside the bot's reach and a thread that does
//!   not exist get the same answer, byte for byte, after the same single lookup,
//!   [`Engine::locate`]; the content of neither is fetched.
//! - **An unfiltered listing is best effort per project.** It shows the threads of every
//!   readable project the engine could list, up to [`gate::MAX_LISTED`], and leaves out the
//!   ones it failed on or had no time left for, so one project the engine does not have cannot
//!   break every listing. The bot is not told which were left out; the log records the answer
//!   as [`Verdict::Partial`]. It is refused only when that leaves nothing to show. A listing of
//!   one named project the engine fails on is refused.
//! - **Delegated work runs as the bot.** A launch carries the bot's identity to
//!   [`Engine::launch`] and names no provider, workspace, runtime mode or path: the tool schema
//!   has no such field, and a call with any field it does not name is refused.
//! - **The launch budget holds under a race.** A launch is checked and its budget spent under
//!   one lock, before the first await. Six launches at once with one left give one. A launch
//!   the engine fails or does not confirm in time, or one whose bot hangs up first, keeps its
//!   budget spent, since it may have happened. A reload does not refill budgets.
//! - **An authorization is single-use.** [`Broker::authorize`] lets one bot launch once, in one
//!   project, with an exact title and prompt, until it expires, also where the policy gives no
//!   `launch` and outside the budget. Another bot, another project or other values are refused
//!   and leave it pending. Used, it is gone. A reload whose policy takes away the bot's access
//!   to the project voids it for good, as does a reload that fails.
//! - **A bot's commits reach the owner only by its rule or a grant.** `git_import` and
//!   `git_publish` go to the [`Git`] port, never to the engine. The broker first asks the port
//!   which commit the request is about, then decides under the policy as it is then: an
//!   authorization the bot passes must name exactly this bot, project, commit, target and force
//!   flag, and is spent; without one, the bot's git rule ([`GitMode`]) lets the request through
//!   or answers that it waits for the owner, recording a [`PendingRequest`] that
//!   [`Broker::pending`] lists and [`Broker::authorize_git`] answers. Only then does the port
//!   carry out that action with that commit. Nothing forced goes through without a grant. A bot
//!   names a branch, a remote by name and a target branch, each in this crate's own grammar;
//!   never a ref, a URL, or a path.
//! - **One bot cannot take the engine from the others.** A bot may have
//!   [`MAX_ENGINE_CALLS_PER_BOT`] engine or git calls running at once; a call over that is
//!   refused at once, before it spends budget or an authorization. A call holds its [`Slot`] until the
//!   engine's work for it has ended, also when the broker dropped the call first, so the bound
//!   counts what the engine is doing. Four lets a model's parallel tool calls through, where its
//!   exit allows 32 connections.
//! - **Every call is bounded.** Each engine call has [`Timing::call_deadline`], each git call
//!   [`Timing::git_deadline`]. A tool call
//!   answered as an event stream sends a keep-alive every [`Timing::keep_alive`], so a bot that
//!   hung up is noticed at the next write and its call is dropped. Listings, reads, titles and
//!   message texts are cut to the bounds in [`gate`]; prompts, titles and ids in arguments are
//!   bounded by the tool schemas in [`tools`].
//! - **One refusal each.** A refused tool call, whatever the reason, gets one result with
//!   `isError` and the text `refused`, framed as JSON or as an event stream by what the client
//!   accepts and nothing else. A message the wire does not serve gets [`wire::REFUSED`] with
//!   400. `GET` and `DELETE` get 405, as the MCP spec asks. On an event stream, a refusal that
//!   came after a wait follows the keep-alive comment lines sent while it waited, one per
//!   [`Timing::keep_alive`], and the event itself is the same. Their count tells the bot about
//!   how long it waited, which its own clock tells it too: a refusal decided after an engine
//!   call, such as a deadline, reads apart from one decided at once only by that time, in either
//!   framing.
//! - **The log is shape only.** [`Broker::decisions`] holds, per call, the bot, what it asked
//!   for and the verdict with its reason. A tool call is logged even when it is dropped at an
//!   await; one dropped before it first ran changed nothing and leaves no line. Per bot, the log
//!   keeps the newest [`LAUNCHES_KEPT_PER_BOT`] launches that were allowed or may have happened,
//!   and apart from them the newest [`DECISIONS_KEPT_PER_BOT`] other decisions, so a bot's calls
//!   push out only its own entries, and its reads, refusals and pings never push out a launch.
//!   Never an argument, a message, or a credential, and no name the bot chose but one kind: a
//!   git call's [`Detail`], for the owner, holds the paths the bot's commits change that the
//!   owner should see, and what a remote said. Each is bounded ([`git::MAX_REPORTED_CHARS`],
//!   [`git::MAX_REMOTE_SAID`]) and shows every control, separator, bidirectional or invisible
//!   character as `?`, but one: what a remote said keeps its line breaks (`\n`), on purpose, so
//!   the owner reads it as the remote wrote it. A path cut to its bound shows its start and its
//!   last part.
//!
//! # What it does not guarantee
//!
//! - **The engine is trusted** to report a thread's project truly and to run a launch as the bot
//!   it names. The broker checks the bot, not the engine.
//! - **Thread listings are trusted** to hold only threads of the project asked for.
//! - **Text a bot reads is not cleaned.** A thread can carry instructions. What a bot can do with
//!   them stays within its own policy.
//! - **A revocation does not stop a call already past the gate.** A read and a listing check the
//!   policy again when the engine answers; a launch already sent is not recalled.
//! - **The engine's own timing is not hidden.** A forbidden thread and a missing one cost the
//!   engine the same one lookup, but the engine may take longer to find a thread than to miss
//!   one. This crate does not measure that difference for any engine.
//! - **An authorization's lifetime runs on a monotonic clock**, which stops while the host
//!   sleeps: a grant outlives its time by as long as the host was suspended. Neither the standard
//!   library nor tokio offers a clock that counts suspend.
//! - **Nothing is persisted.** Policy revisions seen, budgets, authorizations and decisions live
//!   in memory and are gone when the broker drops. A restart refills budgets and forgets pending
//!   authorizations and the highest revision seen.
//! - **Identity is per bot, not per thread.** The broker knows which bot called, not from which of
//!   its threads.
//! - **A launch is not reconciled.** When the engine fails or times out, or the bot hangs up
//!   before the engine answers, the launch is logged as [`Verdict::Unknown`]; finding whether the
//!   thread exists is the caller's job.
//! - **Model calls are not judged here.** A model call can name the model API's server-side tools,
//!   which reach the network on the host's credential. Closing that needs the exit to read each
//!   model call's body and ask a policy check, which this crate does not offer yet.
//! - **No `Origin` check.** The MCP spec asks a server to check `Origin` against DNS rebinding.
//!   The exit does not pass `Origin` on, and its socket is reached by no browser.
//! - **No session, no resumption.** No `Mcp-Session-Id` is issued, `Last-Event-ID` is ignored,
//!   and `initialize` is not required before other calls.
//! - **A repeated key in a JSON map reads as its last value**: a bot or a project named twice in
//!   the policy file, and any key in a call's `params` or `arguments`. The value read is the one
//!   checked and used. A repeated field of the policy file's own structure (`format`, `revision`,
//!   `bots`, `launch_budget`, `projects`) makes the file invalid, and a repeated top-level field of
//!   a JSON-RPC message is refused.
//!
//! # What the caller must do
//!
//! - Open one broker per node, hand a clone to each exit, and call [`Broker::reload`] when the
//!   policy file changes. Check the result of [`Broker::open`] and of each reload.
//! - Keep the policy file out of every sandbox, writable only by the node's user, as a regular
//!   file and not a symlink. Give every change a new revision, a restored backup too.
//! - Give an [`Engine`] whose launches run inside the launching bot's confinement.
//! - Hand an [`AuthorizationId`] only to the bot it was made for.
//! - Give a [`Git`] port whose work for a bot runs only on that bot's own git directory and
//!   namespace, and keeps what a remote says out of the bot's sight.

pub mod engine;
pub mod gate;
pub mod git;
mod grant;
pub mod log;
mod pending;
pub mod policy;
pub mod tools;
pub mod wire;

pub use engine::{
    Engine, EngineError, EngineVersion, InvalidId, Launch, MAX_ID_LEN, Message, ProjectId,
    ProviderStart, Provision, Role, Sight, Slot, ThreadEntry, ThreadId, ThreadView,
    ToolServerChannel, Workplace,
};
pub use gate::{
    AuthorizeError, Broker, DEFAULT_GIT_DEADLINE, InvalidTiming, MAX_ENGINE_CALLS_PER_BOT,
    MAX_WAIT, MIN_WAIT, Timing,
};
pub use git::{
    BranchName, Charge, CommitId, Git, GitAction, GitError, Import, Imported, InvalidName,
    Namespace, NoGit, Publish, Published, RemoteName,
};
pub use grant::{AuthorizationId, MAX_PENDING_AUTHORIZATIONS};
pub use log::{
    Asked, DECISIONS_KEPT_PER_BOT, Decision, Detail, LAUNCHES_KEPT_PER_BOT, Operation, Reason,
    Verdict,
};
/// The identity an exit gives its bot, which the engine port names too.
pub use node::BotId;
pub use pending::{MAX_PENDING_PER_BOT, PendingRequest};
pub use policy::{GitMode, MAX_POLICY_FILE, POLICY_FORMAT, Policy, PolicyError, Revisions};
