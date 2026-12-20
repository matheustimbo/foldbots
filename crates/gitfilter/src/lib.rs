//! A FUSE filter over a bot's project folder that refuses the writes that would make the host's
//! git run a program.
//!
//! The bot sees the project through the mount. The owner's git, editor and tools keep using the
//! real folder. Everything the bot writes through the mount lands in the real folder unless the
//! [`policy`] refuses it, in which case the call fails with `EPERM` and nothing changes.
//!
//! # Guarantees
//!
//! Through the mount, the bot cannot:
//!
//! - create, remove, rename, link, or change the mode, owner, times, size or content of an entry
//!   named `.git` (any ASCII letter case) at any depth, so it can neither plant a repository the
//!   host will run git in nor turn an existing one into a file that points elsewhere;
//! - change anything inside a `.git` except the entries history work needs (table below), so
//!   `config`, `hooks/`, `commondir`, `config.worktree`, `worktrees/`, `modules/` and every file
//!   git might read a program name from stay as the owner left them;
//! - put a symlink, socket, FIFO or device inside a `.git`, or a FIFO or device anywhere;
//! - move or link anything across the edge of a `.git`, or move a folder that holds a `.git`;
//! - change, replace or remove a path the caller protected (the launcher passes `t3.json`), or
//!   remove, move or replace a folder above one;
//! - create a set-user-ID file, or a set-group-ID file that is not a folder.
//!
//! Reads are never refused. A request the filter does not implement fails (see the table below),
//! so nothing reaches the real folder without the policy's answer.
//!
//! # Why the path the policy judges is the path the change lands on
//!
//! Every node the kernel holds was handed out by the daemon in a reply, and the daemon records
//! the project path it handed the node out at; a node's id is the real file's inode number, so
//! the daemon can check any node against the disk. A mutating request names a node, or a folder
//! node and one name the daemon accepts only as a single plain component (no `/`, `.`, `..` or
//! NUL), so the path it judges is the recorded folder path joined with that name. Before acting,
//! the daemon opens that folder afresh from a handle on the project root with `openat2`
//! (`RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`), checks that
//! its device and inode are the node's, and then makes the `*at` call with that one name and no
//! symlink following, so no symlink, `..`, other mount or stale entry can carry the change
//! anywhere else. Judging and acting happen in one request under one lock, and the daemon updates
//! its record of paths only after the change succeeded, so no other request through the mount can
//! move a path between the answer and the call. Letter case cannot slip past either: the policy
//! compares `.git` ASCII-case-insensitively, a project on a casefold folder is refused at start,
//! and inside a casefold folder a name with any non-ASCII byte is refused, because the kernel folds
//! names such as `.g<ZERO WIDTH JOINER>it` and `.git<SOFT HYPHEN>` onto `.git`.
//!
//! A change to a node by handle (write, truncate, mode, owner, times) is judged against every path
//! the node was reached by. Hard links into or out of a `.git` are refused, so the bot cannot give
//! one file a path on each side.
//!
//! # Kernel operations
//!
//! | Operation | Policy sees it | Notes |
//! |---|---|---|
//! | `lookup`, `getattr`, `readlink`, `read`, `readdir`, `opendir`, `statfs` | no | reads |
//! | `forget`, `batch_forget`, `flush`, `release`, `releasedir`, `fsync`, `fsyncdir` | no | change no content or name |
//! | `access` | yes | `W_OK` answers as the policy would |
//! | `open` | yes, when it asks to write or truncate | `O_CREAT`, `O_EXCL`, `O_NOFOLLOW` and the like are not passed on |
//! | `create`, `mknod`, `mkdir`, `symlink` | yes | `Create` with the new entry's kind |
//! | `unlink`, `rmdir` | yes | `Remove` |
//! | `rename` | yes | `Rename`; the rule treats source and target alike, which covers `RENAME_EXCHANGE`; `RENAME_NOREPLACE` passes on, `RENAME_WHITEOUT` fails |
//! | `link` | yes | `Link`, against every known path of the source |
//! | `setattr` | yes | `Change`; set-user-ID refused, set-group-ID refused on files |
//! | `write`, `fallocate` | at open | only a handle opened for writing can write |
//! | `setxattr`, `removexattr`, `getxattr`, `listxattr` | not implemented | fail (`EOPNOTSUPP` to the caller) |
//! | `tmpfile` (`O_TMPFILE`), `copy_file_range`, `ioctl`, `lseek`, `getlk`, `setlk`, `flock`, `poll`, `bmap`, `statx`, `syncfs` | not implemented | fail with `ENOSYS`, or the kernel falls back to the operations above |
//! | `readdirplus` | not asked for | the daemon does not offer it at init |
//! | `init`, `destroy`, `interrupt` | no | session bookkeeping in `fuser` |
//!
//! # What history work may change inside `.git`
//!
//! A path inside a `.git` is allowed only when nothing after that `.git` is another `.git`, and it
//! is below one of the folders or is one of the files listed here (each file also with `.lock`).
//! Allowed paths may only hold files and folders.
//!
//! | Entry | Why it is safe to let the bot write it |
//! |---|---|
//! | `objects/` | content-addressed data; host git refuses to check out a tree with a `.git` entry (`invalid path`) |
//! | `objects/info/alternates` | names other object stores to read objects from; data only, no program |
//! | `refs/`, `packed-refs`, `HEAD`, `ORIG_HEAD`, `FETCH_HEAD`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `REBASE_HEAD`, `AUTO_MERGE` | object ids or symbolic refs naming other refs; git never runs them |
//! | `logs/` | reflog lines; symlinks inside `.git` are refused, so they cannot be pointed at owner files |
//! | `reftable/` | the newer ref store, same content as `refs/` |
//! | `index`, `sharedindex.*`, `index.stash.*`, `next-index-*` | the staging area and its split and temporary parts; its extensions (untracked cache, fsmonitor token, sparse folders) are data, and the programs they relate to come from `config` |
//! | `info/` | `exclude` holds ignore patterns; `attributes` can only name drivers the owner's config defines, as a committed `.gitattributes` can |
//! | `rebase-merge/`, `rebase-apply/`, `sequencer/` | state of a rebase, am, cherry-pick or revert the bot runs; see below for the `exec` lines |
//! | `rr-cache/` | recorded conflict resolutions; data |
//! | `MERGE_MSG`, `MERGE_MODE`, `MERGE_RR`, `MERGE_AUTOSTASH`, `COMMIT_EDITMSG`, `TAG_EDITMSG`, `SQUASH_MSG`, `description` | messages and merge state; data |
//! | `shallow` | object ids of the shallow boundary |
//! | `gc.pid`, `gc.log` | written by `git gc --auto` while it runs |
//!
//! Everything else inside a `.git` stays as the owner left it. Notably `config` and
//! `config.worktree` name programs; `hooks/` are programs; `commondir`, `gitdir`, `worktrees/` and
//! `modules/` point git at other repositories whose config would then apply.
//!
//! # What stays open
//!
//! - Owner config that names a path inside the project (a hooks path such as husky's
//!   `core.hooksPath = .husky/_`, a filter or diff driver that runs a script from the work tree):
//!   the bot can edit that script, and the owner's next git command runs it.
//! - An unfinished rebase or sequence: the bot can add `exec` lines to `rebase-merge/` or
//!   `sequencer/`, and they run when the owner types `git rebase --continue`.
//! - A bare repository the bot creates as plain folders (`HEAD`, `objects/`, `refs/`, `config`) is
//!   allowed, because none of its names is `.git`; it matters only if a host tool runs git with
//!   its working folder inside it.
//! - Git's own checks: the filter relies on host git refusing a tree with a `.git` entry and on
//!   `.gitmodules` update commands being ignored.
//! - The bot cannot commit inside an existing submodule checkout or linked worktree (their `.git`
//!   file points into `.git/modules/` or `.git/worktrees/`, which stay protected), and tools that
//!   `git init` inside the project fail.
//! - Hard links the owner made between the work tree and a `.git` before the mount, and object
//!   files hard-linked from another repository by a local clone: the bot can write those through
//!   their work-tree or `objects/` path.
//! - Changes the host makes in the real folder while the mount is serving are outside the threat
//!   model; a node they moved answers `ESTALE` rather than acting elsewhere.
//! - Mounts and other filesystems (btrfs subvolumes) inside the project cannot be reached through
//!   the mount at all.
//! - The unmount is lazy: when the daemon ends, the mount leaves the host's namespace at once, but
//!   a sandbox that still holds a file or folder open keeps those handles, and every request on
//!   them fails because the daemon is gone.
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
