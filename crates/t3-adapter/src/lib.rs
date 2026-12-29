//! Client for the T3 Code orchestration API.
//!
//! Each T3 Code call is a type that implements [`rpc::Rpc`] or [`rpc::StreamRpc`]. A
//! [`T3Client`] sends any of them over one WebSocket. Answers are parsed once, here, into the
//! types of [`model`]. A shape the adapter does not know fails with [`T3Error::Decode`].
//!
//! # Credentials and logs
//!
//! The adapter never prints a session token, a WebSocket ticket, or a signed path: their types
//! have a redacted `Debug`, and no [`T3Error`] carries a value T3 Code sent in an answer it could
//! not decode. The libraries under it are another matter. At `trace` level the `tungstenite`
//! log target logs the WebSocket handshake request, whose query holds the single-use ticket, and
//! every frame, including the signed upload and download paths T3 Code answers. A host that
//! turns on `trace` for every target writes those to its log. Keep `tungstenite` and
//! `tokio_tungstenite` at `debug` or quieter. reqwest logs only the host at `debug`, since the
//! adapter leaves its verbose connection logging off.

pub mod central;
pub mod cli;
pub mod client;
pub mod command;
pub mod engine;
pub mod error;
mod gate;
pub mod ids;
pub mod model;
pub mod node;
pub mod requests;
pub mod rpc;
pub mod secret;
mod shown;
mod transport;
pub mod turn;
mod wire;

pub use client::{Endpoint, Subscription, T3Client, environment};
pub use engine::T3Engine;
pub use error::{Result, T3Error};
