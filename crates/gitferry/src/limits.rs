//! The bounds on what a bot's git directory can make the tool read, hold or run. A request past
//! one is refused whole.
//!
//! Checked before the work they bound: the files of the bot's directory (a ref file,
//! `packed-refs`, the entries of a folder, packs and their bytes, loose objects and their bytes),
//! the object count each pack's header claims, and the size the header of each of the bot's loose
//! objects claims, read by `cat-file --batch-check` before any content is.
//!
//! Not checked before the work, only held by the bound on memory and the deadline: a packed
//! object, which `unpack-objects` inflates, and what a delta resolves to while it builds it,
//! before any size is read; and a loose object whose header claims less than its content
//! inflates to. Git reads either until it fails under [`MEMORY`] or
//! [`Limits::import_time`] ends it. The bound on tree depth is git's own (`core.maxTreeDepth`), checked as git walks.

use std::time::Duration;

/// The most bytes of one loose ref file.
pub const REF_FILE: u64 = 256;
/// The most symbolic refs followed, inside `refs/heads/`, to reach a commit.
pub const SYMREF_HOPS: usize = 5;
/// The most bytes of `packed-refs`, which bounds its lines too: a line the tool takes is at least
/// 42 bytes, so 4 MiB hold fewer than 100,000.
pub const PACKED_REFS: u64 = 4 * 1024 * 1024;
/// The most entries of a folder of the bot's objects read beyond the ones the tool takes, such as
/// a pack's `.idx`, `.rev` or `.keep`, or a temporary file.
pub const OTHER_ENTRIES: usize = 4096;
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
/// The part of an import's time kept for the owner's repository: an import that has less left
/// when its checks end stops before it writes there.
pub const OWNER_TIME: Duration = Duration::from_secs(30);
/// The least time an import's checks must have before the owner's window: a port is not built
/// for a broker whose deadline for a git call is shorter than [`Limits::owner_time`] and this.
pub const CHECKS_MARGIN: Duration = Duration::from_secs(30);
/// The longest a push may take.
pub const PUSH_TIME: Duration = Duration::from_secs(120);
/// How long a git that writes to the owner's repository or a remote has to end once asked, before
/// it is killed.
pub const GRACE: Duration = Duration::from_secs(2);
/// The most bytes of a git's output this tool reads whole. More is a refusal, never a cut.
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
    pub output: usize,
    pub import_time: Duration,
    pub owner_time: Duration,
    pub push_time: Duration,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        packs: PACKS,
        total_bytes: TOTAL_BYTES,
        objects: OBJECTS,
        object_bytes: OBJECT_BYTES,
        memory: MEMORY,
        output: OUTPUT,
        import_time: IMPORT_TIME,
        owner_time: OWNER_TIME,
        push_time: PUSH_TIME,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
