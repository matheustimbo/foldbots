//! The jail's own hostile probe and its lab, unchanged, so the launcher faces the same targets.

#![allow(dead_code)]

// An inline module with a path, so the lab's own submodules resolve below its folder.
#[path = "../../../jail/tests/probe"]
mod jail {
    pub mod lab;
    pub mod mutations;
    pub mod probe;
    pub mod targets;
    pub mod tty;
}

pub use jail::{lab, mutations, probe, targets, tty};
