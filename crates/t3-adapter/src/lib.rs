//! Client for the T3 Code orchestration API.
//!
//! Each T3 Code call is a type that implements [`rpc::Rpc`] or [`rpc::StreamRpc`]. A
//! [`T3Client`] sends any of them over one WebSocket. Answers are parsed once, here, into the
//! types of [`model`]. A shape the adapter does not know fails with [`T3Error::Decode`].

pub mod cli;
pub mod client;
pub mod command;
pub mod error;
pub mod ids;
pub mod model;
pub mod rpc;
pub mod secret;
mod transport;
mod wire;

pub use client::{Endpoint, Subscription, T3Client, environment};
pub use error::{Result, T3Error};
