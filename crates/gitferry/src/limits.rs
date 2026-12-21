//! The bounds on what a bot's git directory can make the tool read, hold or run. Every one is
//! checked before the work it bounds goes on, and a request past one is refused whole.

use std::time::Duration;

/// The most bytes of one loose ref file.
pub const REF_FILE: u64 = 256;
/// The most symbolic refs followed, inside `refs/heads/`, to reach a commit.
pub const SYMREF_HOPS: usize = 5;
/// The most bytes of `packed-refs`.
pub const PACKED_REFS: u64 = 4 * 1024 * 1024;
/// The most lines of `packed-refs`.
pub const PACKED_REF_LINES: usize = 100_000;
/// The most pack files taken from the bot's `objects/pack`.
pub const PACKS: usize = 64;
/// The most bytes copied from the bot's objects, packs and loose objects together.
pub const TOTAL_BYTES: u64 = 512 * 1024 * 1024;
/// The most objects, loose and packed, in the bot's git directory.
pub const OBJECTS: usize = 200_000;
/// The largest object, as git measures it: a blob's content, a delta's result.
pub const OBJECT_BYTES: u64 = 64 * 1024 * 1024;
/// The deepest tree git may walk in the quarantine (`core.maxTreeDepth`).
pub const TREE_DEPTH: u32 = 256;
/// The longest delta chain in the pack the owner's repository receives.
pub const DELTA_DEPTH: u32 = 50;
/// The most address space a git that reads the bot's bytes may take: a delta that claims a huge
/// result fails to allocate instead of taking the host's memory.
pub const MEMORY: u64 = 2 * 1024 * 1024 * 1024;
/// The longest an import may take, every git it runs included.
pub const IMPORT_TIME: Duration = Duration::from_secs(300);
/// The longest a push may take.
pub const PUSH_TIME: Duration = Duration::from_secs(120);
/// The most bytes of a git's output kept; the rest is read and dropped.
pub const OUTPUT: usize = 16 * 1024 * 1024;

/// The bounds one tool applies. [`Limits::DEFAULT`] holds the constants above; a test lab lowers
/// them to reach them quickly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub packs: usize,
    pub total_bytes: u64,
    pub objects: usize,
    pub object_bytes: u64,
    pub memory: u64,
    pub import_time: Duration,
    pub push_time: Duration,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        packs: PACKS,
        total_bytes: TOTAL_BYTES,
        objects: OBJECTS,
        object_bytes: OBJECT_BYTES,
        memory: MEMORY,
        import_time: IMPORT_TIME,
        push_time: PUSH_TIME,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
