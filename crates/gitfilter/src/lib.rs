//! A FUSE filter over a bot's project folder. Documentation follows with the filesystem.
#![cfg_attr(
    not(test),
    deny(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]

mod backing;
mod fs;
mod mount;
pub mod policy;

pub use fs::GitFilter;
pub use mount::{FS_NAME, Settings, StartError, check, mount};
