//! The caps that keep a bot from exhausting the host through the daemon. Over a cap, the one
//! request fails and nothing else changes.

use std::time::Duration;

/// Open file handles per mount. A handle holds one descriptor of the daemon's. Over the cap, an
/// open fails with `ENFILE`.
pub const FILE_HANDLES: usize = 4096;

/// Open folder handles per mount, each one descriptor and one read buffer. Over the cap, an
/// opendir fails with `ENFILE`.
pub const DIR_HANDLES: usize = 1024;

/// Descriptors kept free beyond the handles: the few a request opens while it runs, and the
/// unmount helper's pipes, so the daemon can always unmount.
pub const SPARE_DESCRIPTORS: u64 = 256;

/// The paths the daemon records for one file: its hard links the kernel reached. Every change by
/// handle is judged against each, so the count bounds that work. Over the cap, the lookup or link
/// that would add one fails with `EMLINK`.
pub const LINKS_PER_NODE: usize = 64;

/// The nodes the daemon records: every file and folder the kernel holds, until the kernel
/// forgets it. The cap is 250,000 files and folders held at once, whatever the work tree's size.
/// Past it, a lookup or a create of a file the daemon holds no node for fails with `ENFILE`: a
/// tool that walks a larger tree (`git status`, `find`) sees "Too many open files in system" on
/// the entries past the cap until the kernel forgets others. Memory, estimated from the struct
/// sizes and not measured: a node with one short name takes about 250 bytes with its two map
/// entries, some 60 to 120 MB at the cap as the maps grow by doubling; with every node at
/// [`NODE_PATH_BYTES`], about 2 GiB.
pub const NODES: usize = 250_000;

/// The bytes of the names of one node's links. A link past it fails with `EMLINK`, as past
/// [`LINKS_PER_NODE`]. Once its last link went, a node keeps the one path it had there, for
/// changes through a handle still open, and that path is within [`PATH_BYTES`].
pub const NODE_PATH_BYTES: usize = 8192;

/// The bytes of one path the daemon records or judges, as the kernel's `PATH_MAX`. A longer
/// path fails with `ENAMETOOLONG`.
pub const PATH_BYTES: usize = 4096;

/// The folders on one path. Each judgment opens every folder on the way and looks up git's names
/// in it, under the daemon's one lock, so this bounds that walk. A deeper path fails with
/// `ENAMETOOLONG`; a folder being moved with entries deeper than this below it, with `EXDEV`.
pub const PATH_DEPTH: usize = 256;

/// The entries a listing reads again to reach a position that is not the next one (a `seekdir`),
/// under the daemon's one lock. A position farther than this fails with `EINVAL`; the start and
/// the next position are always served.
pub const SEEK_ENTRIES: u64 = 10_000;

/// The entries the daemon reads below a folder being moved, to look for a repository there. The
/// walk runs under the daemon's one lock. Past the bound the move fails with `EXDEV`, which `mv`
/// and most tools answer by copying, one judged entry at a time.
pub const WALK_ENTRIES: usize = 20_000;

/// How long the daemon serves after a stop signal before it ends, whoever holds the mount.
pub const STOP_DEADLINE: Duration = Duration::from_secs(3);
