//! Brings a bot's commits from its own git directory to its owner's repository (import), and
//! from there to one of the owner's remotes (publish). The bot's git directory is hostile input:
//! the bot writes every byte of it.
//!
//! [`Ferry`] implements the broker's git port; the broker decides, this crate carries out exactly
//! what it decided. [`ferry`] holds the same four operations, blocking.
//!
//! # Reading the bot's git directory
//!
//! Only as data ([`botdir`]): no git runs with it as its repository and nothing reads its config.
//! A branch's commit comes from its loose ref, following a symbolic ref only to another branch
//! of `refs/heads/` and at most [`limits::SYMREF_HOPS`] times, else from its line in
//! `packed-refs`, whose every line must parse. Every file is opened below one handle on the
//! folder, with no symlink followed at any component, and must be a regular file within its
//! bound. Only a full object id of the owner's hash is taken. Nothing else is read: not
//! `config`, hooks, `alternates`, `commondir`, `gitdir` files, the index or logs. Ref names are
//! never read from the folder: the broker's grammar makes them, and the tool names the ref it
//! writes.
//!
//! # The quarantine
//!
//! Each import makes a fresh bare repository from an empty template, under its own config, and
//! takes the bot's objects into it (see [`quarantine`]): each pack through `git index-pack
//! --stdin --fsck-objects` under a memory bound, each loose object copied by name and later
//! hashed by `git fsck --strict`. The owner's object folder is its one alternate, by this tool's
//! choice. Bounds ([`limits`]): packs, bytes, objects, an object's size (from headers, before any
//! content is read), git's address space, tree depth, delta depth, and time.
//!
//! # Checks before anything reaches the owner
//!
//! - `git fsck --strict` on the quarantine's objects. Measured with git 2.56.1, it refuses a tree
//!   entry named `.git` in every form git itself treats as `.git`: any letter case, trailing
//!   spaces or dots, HFS+ ignorable code points (`.g\u{200c}it`), NTFS short names (`git~1`)
//!   and streams (`.git::$INDEX_ALLOCATION`), and `\` as a separator (`x\.git`). It refuses a
//!   `.gitmodules` (in those forms too) that is a symlink or whose URL or path reads as an
//!   option, whose `update` runs a command, or whose name climbs, also when the blob is the
//!   owner's. The hostile suite proves each; no form was found that it misses, so this crate adds
//!   no name check of its own.
//! - The branch names a commit, and every object reachable from it and from no ref of the
//!   owner's exists: each parent chain ends in history the owner has.
//! - The namespaced ref is moved only forward unless the import is forced.
//! - A report, not a refusal: the changed paths that are, or are below, a path the caller names
//!   as protected (what the owner's git config names as programs).
//!
//! # Import
//!
//! The new objects are packed in the quarantine and indexed again by the owner's `git
//! index-pack --strict`, then `refs/foldbots/<bot>/<branch>` is set by compare-and-swap on its old
//! value, never through a symbolic ref. Nothing else of the owner's changes: not the work tree,
//! the index, `HEAD`, a branch or the config.
//!
//! # Publish
//!
//! The imported ref must still hold the commit the broker decided on, and the remote must be one
//! the owner's repository has by name. The push names that commit and `refs/heads/<target>`, with
//! `+` only when forced. What the remote prints is returned for the owner's log, cut and with
//! control characters masked.
//!
//! # Running git
//!
//! Every git runs with a cleared environment: `PATH` from [`Settings`], `HOME` an empty folder,
//! `GIT_DIR` named, no system or global config, no terminal prompt, no replace refs; with hooks
//! pointed at an empty folder, `core.fsmonitor` off and no automatic maintenance; in a process
//! group of its own, killed whole at its deadline and when it ends. A git older than
//! [`ferry::OLDEST_GIT`], the version these checks were measured on, is not run: an older one
//! may ignore a setting such as `core.maxTreeDepth` in silence.
//!
//! # What remains open
//!
//! - Git still reads the owner's own config when it runs in the owner's repository, includes
//!   and all; the command line overrides hooks, `core.fsmonitor` and maintenance, not the rest.
//!   During a push, the transport and credential programs the owner's config names run, as the
//!   owner set them; this crate reads no credential and logs none.
//! - A push also moves the owner's tracking ref `refs/remotes/<remote>/<target>` and its log.
//! - A process that leaves git's process group (`setsid`) and keeps its pipes open can hold a
//!   reader until it exits. The gits of an import start none; a push's transport program, the
//!   owner's, could.
//! - The memory bound is set on a running git, just after it starts (`prlimit`; a bound set
//!   before `exec` needs `unsafe`, which the workspace forbids). A git fed on stdin, as
//!   `index-pack` with the bot's packs, gets it before its first byte. One that reads the
//!   quarantine itself, as `fsck` and `cat-file`, runs unbound for the moment between `exec` and
//!   the call; by then each object's size has been bounded from its header.
//! - A bot's directory in the reftable format reads as having no branch.
//! - A `.gitmodules` URL `ssh://-oProxyCommand=…` or `ext::…` passes `fsck`; git refuses both
//!   when a submodule is cloned (`protocol.ext.allow`, its `ssh` checks), not here.
//! - Objects the owner holds but no ref of the owner's reaches count as history the owner has.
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

pub mod botdir;
mod error;
pub mod ferry;
pub mod limits;
mod owner;
mod port;
pub mod quarantine;
mod run;

pub use botdir::HashKind;
pub use error::Error;
pub use ferry::{Settings, namespaced_ref};
pub use limits::Limits;
pub use port::{Ferry, Place};
