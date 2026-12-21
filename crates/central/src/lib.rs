//! The central service: it owns the durable state of one space, and serves the client contract
//! (`crates/client-contract`, version 2) to the owner's clients over a WebSocket. The system that
//! runs the bots stays behind a port ([`engine`]), so this crate names none.
//!
//! `foldbots-central` runs it over one configuration file ([`Config`]). [`lab`] is an engine with
//! no model, for tests and for trying a client.
//!
//! # It has no authentication yet
//!
//! The service binds to loopback and refuses any other address. **Nothing here may be bound to
//! another interface, or put behind a proxy or a tunnel, until clients authenticate.** Until then
//! every process of this machine that can reach the port can read the space and act as its owner.
//! A browser's page connects only from an origin of the configuration; that stops a web page, not
//! a program, which can send any `Origin` or none.
//!
//! # What it promises
//!
//! - **An acknowledged command is on the disk.** A command's effect, its events, the memory of its
//!   id, and what the bots must be told commit in one SQLite transaction. The events and the reply
//!   leave after the commit.
//! - **A command applies once.** The service remembers each client's command ids, with a digest of
//!   the command and how it was answered.
//! - **A `seq` is given once.** The counter lives in the store and moves in the same transaction as
//!   the event. Every connection gets the same events, from its `welcome` on.
//! - **After a crash** the service starts from the last commit. What was being written then ends as
//!   `messageFailed`, because no one is writing it now, and a bot that was thinking, working or
//!   writing is `paused` until its engine reports again.
//! - **The engine gets every message and answer of the owner at least once, in order, per bot.**
//!   They wait in the store until it takes them, under an id it can recognize a repeat by.
//! - **No client gets a frame its decoder refuses.** What an engine reports is checked against the
//!   contract's bounds first. A request that does not fit is denied whole, never cut.
//!
//! # How it works
//!
//! One thread owns the store and runs one job at a time ([`Step`]). Jobs wait in lanes: one for
//! each connection, one for each bot, one for the house. The thread takes one job of each lane in
//! turn. So a command at the front of its lane waits for at most one job of each other lane,
//! however many jobs those hold: that is the bound on what one client or bot can cost another.
//!
//! The store is SQLite through `rusqlite`, with the C library built in. This crate holds no
//! `unsafe`, and `rusqlite` is the least of it that could be found: a thin wrapper with a safe
//! interface over the most tested embedded database. `sqlx` binds the same C library under a pool
//! and a runtime this one thread has no use for, and the databases written in Rust that speak SQL
//! were not at a stable release. The file is locked while the service runs, so a second process
//! stops with an error. The schema has versions, and each step up commits whole.
//!
//! # What the contract leaves to the service
//!
//! | Question | Here |
//! |---|---|
//! | How a client connects | WebSocket, one contract frame in each text message. The client offers the subprotocols `foldbots` and `foldbots.key.<key>`; the service answers `foldbots` |
//! | Who a client is | Whoever holds its key: 22 to 128 characters of base64url that the client drew at random and keeps. The service stores the key's SHA-256, and gives the key a `clientId`. A bad key gets HTTP 400 |
//! | Which origins connect | Those of the configuration, compared whole. Another, or two at once, gets HTTP 403. A client that sends none is not a browser, and may connect |
//! | Versions served | From 2 up. A newer client is welcomed, and told the service speaks 2. A second `hello` is welcomed again |
//! | A command before `hello` | `helloFirst`, for good under that id |
//! | What is wrong with a command, when several things are | `helloFirst`, then `invalid` for a short id, then `idReused`, then what the command itself finds. For an answer to a request: `notFound`, `requestEnded`, `unknownCommand` for an answer it does not know, `notOffered`, `notShown`, then `invalid` when the replies do not fit the questions |
//! | How long a command id is remembered | 48 hours, up to 100,000 for one client; past that a new one is `busy` |
//! | A resent read | Read again, now |
//! | A resent command that was rejected | The same rejection |
//! | A post | Blank text is `invalid`. An attachment is `notFound`: nothing can be uploaded yet. It goes to every bot of the channel |
//! | A message a bot writes | Counts as unread, and shows on the home screen, once it ends, complete or failed. A text longer than a message holds goes on in the next one, up to 64; a longer one fails. One with no new piece for 10 minutes fails |
//! | A read marker | A move back, or to where it is, is accepted, and no event says so |
//! | A new name | A blank one is `invalid`. The same one is accepted, without an event |
//! | An approval token | 48 bytes: a random nonce, and an HMAC of it with the request's and the client's ids under the store's own key. The service keeps none, and each works until its request ends |
//! | The notice after time away | Made when the first client is welcomed after none was connected for 30 minutes and something happened. It counts the bots' messages, requests, and failures since, and replaces the one before. Dismissing another notice, or one dismissed already, is accepted as `alreadyApplied` |
//! | Version 1's `answerAuthorization` | `notFound`: no bot opens one |
//! | An event no client was there for | Never sent later. A client that connects reads the state. The store keeps the newest 10,000 for its own record |
//! | A reply the store could not record | `busy` |
//!
//! It closes a connection with one of these reasons, after the replies that were due:
//!
//! | Code | Reason | When |
//! |---|---|---|
//! | 1007 | `undecodableFrame` | A frame the contract refuses, a binary one, one past the contract's bound, or bytes that break the WebSocket protocol |
//! | 1008 | `unsupportedVersion` | The client's version is older than the oldest served |
//! | 1008 | `helloTimeout` | No `hello` within 10 seconds of the connection |
//! | 1013 | `slowReader` | The client reads slower than the service writes, past the bound. The frame may not reach it |
//! | 1001 | `goingAway` | The service is stopping |
//!
//! # Limits
//!
//! [`Limits`] and [`Timing`] hold every one, with its default. For one connection: 50 frames a
//! second, and the service reads a faster client no faster; 16 commands in flight, and one more is
//! `busy`; 4 MiB waiting to be written before its commands are `busy`, 8 MiB before it is closed.
//! For all together: 64 connections, 8 of them for one client, 64 more in their handshake, and
//! 64 MiB waiting to be written, past which the connection with the most is closed. For one bot:
//! 200 reports a second and 16 in flight, 4 messages being written, 8 requests open.
//!
//! A program of this machine can draw many keys and hold all 64 connections, and so keep new
//! clients out; those connected are still served. It can also fill the list of 1,000 known clients,
//! and a client the service never met then hears `busy` until the oldest are forgotten, 48 hours
//! later. Only authentication ends that. The service sends
//! no pings, so a client that vanished without a word is noticed when a write to it fails or too
//! much waits for it.
//!
//! # What it does not do yet
//!
//! - It has no adapter to a real engine and no link to the node service: [`engine`] is the port
//!   they will use.
//! - It does not split a channel into segments or switch between them, and it has no library and no
//!   notes.
//! - It has no tasks, no routines, no push notifications, and no list of the owner's devices.
//! - It does not authenticate clients, and it binds to loopback only.

mod admit;
mod clock;
mod commands;
mod config;
mod core;
mod courier;
pub mod engine;
pub mod lab;
mod limits;
mod outbox;
mod queue;
mod reports;
mod server;
mod space;
mod store;

pub use crate::core::Step;
pub use clock::Clock;
pub use commands::OLDEST_VERSION;
pub use config::{Config, ConfigError};
pub use courier::Reports;
pub use limits::{Limits, Timing};
pub use outbox::CloseReason;
pub use server::{Central, KEY_PREFIX, Options, PROTOCOL, ServeError, serve};
pub use space::{Seed, SeedChannel};
pub use store::{Store, StoreError};
