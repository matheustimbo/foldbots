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

/// The entries the daemon reads below a folder being moved, to look for a repository there. The
/// walk runs under the daemon's one lock. Past the bound the move fails with `EXDEV`, which `mv`
/// and most tools answer by copying, one judged entry at a time.
pub const WALK_ENTRIES: usize = 20_000;

/// How long the daemon serves after a stop signal before it ends, whoever holds the mount.
pub const STOP_DEADLINE: Duration = Duration::from_secs(3);
