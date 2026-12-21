//! A FUSE filter over a bot's project folder. The bot gets its own git directory, and cannot
//! make the owner's git run a program.
//!
//! The bot sees the project through the mount. The owner's git, editor and tools keep using the
//! real folder. The mount serves two backing folders: the project, and the bot's git directory,
//! which the mount shows as the project's `.git` whatever the project holds there (a folder, a
//! file, a symlink or nothing). Everything the bot writes lands in one of the two unless the
//! [`policy`] refuses it, in which case the call fails (`EPERM`, or `EXDEV` where a tool should
//! copy instead) and nothing changes.
//!
//! # Guarantees
//!
//! Through the mount, the bot cannot:
//!
//! - read, list, open or change the project's own root `.git` by any route: the name `.git` in the
//!   mount's root is the bot's git directory, the root's listing shows that one only, and `.git`
//!   in any other letter case does not exist in the root (`ENOENT`), so a filesystem that ignores
//!   case cannot lead `.GIT` to the project's own;
//! - outside the bot's git directory, create, remove, rename, link or change an entry named `.git`
//!   (any ASCII letter case) at any depth, or anything inside one;
//! - outside the bot's git directory, change anything inside a folder git takes as a repository,
//!   the folder included, or add the entry that makes a folder one (see below);
//! - move a folder that holds, at any depth, a `.git` entry or a repository;
//! - move or link anything between the project and the bot's git directory (`EXDEV`);
//! - change, replace or remove a path the caller protected (the launcher passes its settings'
//!   `protect` entries, such as an engine's `t3.json`) or anything below it, or remove, move or
//!   replace a folder above one;
//! - create a FIFO or a device node anywhere, a set-user-ID file, or a set-group-ID file that is
//!   not a folder; every mode it sets loses the owner's umask, read once at start;
//! - change the mode of either root.
//!
//! Inside the bot's git directory everything else is allowed, `config` and `hooks/` included: it
//! is the bot's, and the owner's git never reads it. In the backing folder no folder of it is a
//! repository to git (see below), so no git on the host that finds it on disk runs what it names.
//! The mount shows `HEAD` there on purpose, so the mount point is a repository to any git that can
//! see it: the launcher keeps it out of the host's sight (see the last sections).
//!
//! Reads are refused only where a read would act or reach what is not the bot's: a FIFO, device
//! node or socket the owner left is not opened (`EINVAL`), `.git` spelled in another letter case
//! in the root does not exist (`ENOENT`), and a lookup past a cap fails (see Caps). A request the
//! filter does not implement fails (see the table below), so nothing reaches a backing folder
//! without the policy's answer.
//!
//! # The bot's git directory on disk
//!
//! Git takes a folder as a repository only when it holds an entry named exactly `HEAD`, with
//! `objects` and `refs` or with `commondir` (measured with git 2.56.1: a folder without `HEAD` is
//! "not a git repository", reftable format included, and so is one whose `HEAD` is spelled in
//! another letter case on a case-sensitive filesystem). The bot's git directory needs a `HEAD`
//! for the bot's git, and the host reaches it by paths the filter cannot see: a symlink the bot
//! makes in the work tree to the host path of its git directory (`docs -> ../botgit`), the
//! owner's shell in that folder, or a repository-shaped folder the bot makes inside it. So on
//! disk, at every depth of the bot's git directory, `HEAD` is stored as [`STORED_HEAD`]
//! (`.foldbots-HEAD`), and the mount shows it as `HEAD`. Through the mount the stored name itself
//! does not exist: it cannot be looked up, created, renamed to, linked to or listed. A `HEAD` on
//! disk there, which only the host can put, does not show through the mount. The start walks the
//! bot's git directory and refuses one that holds an entry named `HEAD` at any depth, naming its
//! path, or one past [`limits::WALK_ENTRIES`] entries or [`limits::PATH_DEPTH`] folders. No other
//! name changes, and nothing in the project. The filesystems the filter serves compare names exactly, so `head` or `Head` on disk
//! is no `HEAD` to git.
//!
//! This is the stored form: a launcher creates the folder empty, or copies a git directory into
//! it with each `HEAD` renamed. Reading it back, such as for an import tool, reverses that one
//! name, and still treats every byte as hostile (see the last section).
//!
//! # Repositories made of plain folders
//!
//! Git takes a folder as a repository when it holds `HEAD` together with `commondir`, or with
//! both `objects` and `refs`; no `.git` in sight. A host tool that runs git inside such a folder
//! reads its `config` and runs its hooks. So, outside the bot's git directory:
//!
//! - a new entry (create, mkdir, symlink, rename or link target) whose name is one of those four,
//!   in any ASCII letter case, is refused when the folder's other entries, looked up as git looks
//!   them up, would then make it a repository;
//! - inside an existing repository-shaped folder, at any depth, and on the folder itself, nothing
//!   changes. A name the daemon cannot look up counts as present, with one exception: a request
//!   that changes only the mode of a folder that cannot be searched judges it no repository, as
//!   git, which runs as the same user, sees no names there either. Its times, owner and group do
//!   not change while it holds names the daemon cannot see.
//! - a folder moves only when no folder below it has a repository's shape. The walk reads each
//!   folder's names from its listing, so a folder the owner left readable but not searchable
//!   still shows them.
//!
//! The exception lets the bot undo its own `chmod 000`. A mode change cannot make a repository:
//! names in a folder change only while the folder can be searched, which is when the daemon
//! sees them, so every name the bot added went through the rules above. A mode change can only
//! show again a repository the owner made and hid, which is then read-only like any other. A
//! folder the daemon first met while it could not read its flags counts as casefold until its
//! mode changes through the filter.
//!
//! The cost: no folder of the project can become a repository, so unpacking a bare-repository
//! fixture through the mount fails at its last entry, and a folder of the owner's that already is
//! one is read-only to the bot. Each change looks up git's names in every folder on its way: one
//! `openat2` and one `fstatat` per folder of depth, four more where a folder holds `HEAD`, and
//! four for the folder that receives a new name.
//!
//! # Node identity
//!
//! The daemon serves two folders whose inode numbers may collide, so a node id is not an inode
//! number. Ids come from a counter, 1 for the project root and 2 for the bot's git directory, and
//! are never given out twice, so an id the kernel holds can only name the file it was handed out
//! for. The daemon maps each file it handed out, as (backing folder, device, inode), to its id,
//! so hard links share one; when a file's last known name goes, the mapping goes with it, and an
//! inode the filesystem reuses later gets a fresh id. A node records where the kernel reached it
//! as links (a folder node and one name), so a path follows its folders when they move, and a
//! rename changes one link. Before every change, the daemon rebuilds the path from those links,
//! opens it afresh from the backing folder's root with `openat2` (`RESOLVE_BENEATH |
//! RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`), checks that the device and
//! inode it finds are the node's, and only then makes one `*at` call with one plain name and no
//! symlink following. Judging and acting happen in one request under one lock.
//!
//! `fuser` sends a node's id as the inode number the mount shows, so `st_ino` through the mount
//! is the node id, not the real one. Git's index records inode numbers, so the first `git status`
//! in a fresh mount reads every tracked file once to compare it, and writes the index; a
//! launcher can set `core.checkStat = minimal` in the bot's git directory to skip that. A listing
//! shows the node id for entries the kernel holds and `0xFFFFFFFF` for the rest, as libfuse does.
//!
//! A change to a node through a handle, or to a node no name leads to any more, is judged
//! against every path the node has, or against where it last was. Letter case cannot slip past:
//! the policy compares `.git`, git's names and protected paths ASCII-case-insensitively, and both
//! roots must be on a filesystem known to compare names exactly and not casefolded. XFS made with
//! `-n version=ci` ignores ASCII case for the whole filesystem without the casefold flag, so the
//! start also looks up one name of each root with its letter case swapped (an entry, or the
//! root's own name in its parent) and refuses a root where that is the same file; on XFS it
//! refuses a root with no name to try.
//!
//! Everything below a casefold folder inside either backing folder is read-only to the bot
//! (`EROFS`); reads work by any letter case. The casefold folder's own mode, owner, times, rename
//! and removal follow the ordinary rules. The node table compares names exactly, so a
//! change of names where lookups ignore case would leave it wrong: `rename("cf/A", "cf/b")` when
//! it knows `cf/a` keeps the old link, an unlink by another case keeps an inode mapped, a folder
//! ends with two links and no path. Such a folder also folds names such as `.g<ZERO WIDTH
//! JOINER>it` onto `.git` (measured on Linux 7.3). A folder whose flags the daemon cannot read
//! when it first meets it counts as casefold.
//!
//! # Kernel operations
//!
//! | Operation | Policy sees it | Notes |
//! |---|---|---|
//! | `lookup`, `getattr`, `readlink`, `read`, `opendir`, `readdir`, `statfs` | no | reads; `.git` in the root is the bot's git directory |
//! | `forget`, `batch_forget`, `flush`, `release`, `releasedir`, `fsync`, `fsyncdir` | no | change no content or name |
//! | `access` | yes | `W_OK` answers as the policy would for every path of the node |
//! | `open` | yes, when it asks to write or truncate | `O_CREAT`, `O_EXCL`, `O_NOFOLLOW`, `O_DIRECT` and the like are not passed on |
//! | `create` | yes | `Create` for a new file; an existing one is opened as `open` would, a folder answers `EISDIR` |
//! | `mknod`, `mkdir`, `symlink` | yes | `Create` with the new entry's kind |
//! | `unlink`, `rmdir` | yes | `Remove` |
//! | `rename` | yes | `Rename`; source and target alike, which covers `RENAME_EXCHANGE`; `RENAME_NOREPLACE` passes on, `RENAME_WHITEOUT` fails |
//! | `link` | yes | `Link`, against every path of the source |
//! | `setattr` | yes | `Change`; through the handle, the path, or a handle still open on an unlinked file |
//! | `write`, `fallocate` | at open | only a handle opened for writing can write |
//! | `setxattr`, `removexattr`, `getxattr`, `listxattr` | not implemented | fail (`EOPNOTSUPP` to the caller) |
//! | `tmpfile` (`O_TMPFILE`), `copy_file_range`, `ioctl`, `lseek`, `getlk`, `setlk`, `flock`, `poll`, `bmap`, `statx`, `syncfs` | not implemented | fail with `ENOSYS`, or the kernel falls back to the operations above |
//! | `readdirplus` | not asked for | the daemon does not offer it at init |
//! | `init`, `destroy`, `interrupt` | no | session bookkeeping in `fuser` |
//!
//! # Start checks
//!
//! The daemon refuses to start when the bot's git directory or the mount point is, holds or lies
//! inside the project or the project's own git directory, wherever that is: the folder `.git`
//! leads to (a folder, a symlink, or a file naming one with `gitdir:`, read relative to the
//! project as git reads it), and that folder's `commondir`. So a linked worktree's bot cannot be
//! given the main repository's `.git`. The mount point must also stay apart from the bot's git
//! directory. Folders are compared by canonical path and by device and inode of each folder and
//! the folders above it, so a bind mount showing one folder under another path is no way around.
//! A bind of a subfolder of one backing folder, passed as the other, is not detected (see what the
//! launcher must do). A `.git` or `commondir` that leads nowhere, one that is neither a folder nor
//! a regular file (a FIFO is not waited on), a `.git` file that does not start with `gitdir: `,
//! and either file past a few kilobytes refuse the start too.
//!
//! # Caps
//!
//! [`limits`] bounds what a bot can make the daemon hold or do under its one lock: open file and
//! folder handles and recorded nodes (`ENFILE` past them), the links recorded per file and the
//! bytes of their names (`EMLINK`), the bytes and folders of one path (`ENAMETOOLONG`), the
//! entries and depth read below a folder being moved (`EXDEV`, which `mv` answers by copying),
//! and how far a listing reads again to reach a position (`EINVAL`). Every cap is checked before
//! the request changes anything, so over a cap the one request fails and nothing else changes:
//! a create with `O_TRUNC` empties nothing it then fails on. The daemon raises its soft limit on
//! open files to the hard one and refuses to start below the handle caps plus
//! [`limits::SPARE_DESCRIPTORS`], so running out never keeps it from unmounting. Listings are
//! read from the real folder as the kernel asks for them, never copied whole.
//!
//! # Stopping
//!
//! On SIGTERM, SIGINT or SIGHUP the daemon refuses every request from then on (`ENOTCONN`),
//! unmounts lazily, and ends within [`limits::STOP_DEADLINE`] even while a process holds a file
//! or folder on the mount; its end aborts the connection, so every later request on what is held
//! fails. A stop signal that arrives while mounting ends it without the ready line.
//!
//! # What stays open
//!
//! The filter judges writes by where they land. Some of the owner's own configuration runs code
//! that lives in the work tree, where the bot writes by design, and the filter cannot close that:
//!
//! - Config the owner's config includes from the work tree (`include.path`, `includeIf`) is config
//!   the bot can write. A reviewer reproduced it: a bot-written `.gitconfig` that the owner's
//!   config includes, with `core.fsmonitor` set, ran on a plain `git status`.
//! - A program the owner's config names in the work tree (a hooks path such as husky's
//!   `core.hooksPath = .husky/_`, a filter or diff driver's script), and everything that program
//!   runs or reads from the work tree: a hook that runs `npm run lint` runs what `package.json`
//!   says.
//! - Drivers the owner's global config defines (filters, diff and merge drivers, LFS) that a
//!   bot-written `.gitattributes` or `.lfsconfig` switches on for any file.
//!
//! The launcher can protect the files config names directly (`--protect`), found with
//! `git config --show-origin --list --includes` in the project. It cannot find what a shell
//! string goes on to run. So a project whose owner config runs code from the work tree is
//! safe only if the owner's own git commands there run with those hooks and drivers off, or if
//! the launcher refuses the project. That choice belongs to the launcher. In the MVP, `launch`
//! does neither: it reads no git config, protects only its settings' `protect` paths, and names
//! this as its known gap ("Known gap: the owner's git runs what the bot wrote" in its docs).
//!
//! Also open:
//!
//! - Git's own checks: the filter relies on host git refusing a tree with a `.git` entry and on
//!   `.gitmodules` update commands being ignored.
//! - Links the owner made. The policy judges a change by the path the bot names and the daemon
//!   follows no link, but the kernel resolves symbolic links inside the mount: a symbolic link
//!   at a protected path, at a folder above one or below a protected folder leads the bot's
//!   write to its target, judged by the target's own path. A file with a second hard link (to a
//!   protected file, between the work tree and a `.git`, or into a repository-shaped folder) is
//!   judged only under the names the bot reached it by, so the bot can write it through another
//!   name. The bot cannot make such a link where it is protected; the launcher refuses a start
//!   where one is at, above or below a protected path (see what the launcher must do).
//! - A folder the kernel forgot before a child of it that has another live link: the child's path
//!   through that folder cannot be told, and changes to the child answer `ESTALE` until it is
//!   looked up again.
//! - Changes the host makes in the backing folders while the mount is serving are outside the
//!   threat model; a node they moved answers `ESTALE` rather than acting elsewhere.
//! - Mounts and other filesystems (btrfs subvolumes) inside either folder cannot be reached
//!   through the mount at all.
//! - The bot cannot commit inside a nested repository or a submodule checkout of the project,
//!   and tools that `git init` inside the project fail.
//! - The bot's git directory is the bot's: its `config` may name any program, its hooks are
//!   programs, and its refs and alternates may point anywhere. Only a git that runs in it runs
//!   them.
//! - Unverified: a listing the kernel resumes in the middle of a reply asks for a position that
//!   is not the next one, which reads again from the start up to [`limits::SEEK_ENTRIES`]; past
//!   that the listing fails (`EINVAL`). No test here makes the kernel resume that way.
//! - Unverified: a lookup the daemon recorded whose reply the kernel did not take (an interrupted
//!   request) may never be forgotten, so its node holds a place under [`limits::NODES`] until the
//!   mount ends.
//!
//! # What the launcher must do
//!
//! - Prepare the bot's git directory before the mount, in the stored form: `HEAD` (as
//!   [`STORED_HEAD`]), refs, an index copied from the owner's, and `objects/info/alternates`.
//!   Never hard-link a file of it to the project, or from the owner's `.git`.
//! - Show the sandbox a read-only view of the owner's `objects` directory alone, at a path of the
//!   launcher's own, and write that in-sandbox path into `alternates`. Neither backing folder is
//!   then in reach. The bot owns `alternates` afterwards, so its git reads whatever the sandbox
//!   lets it read.
//! - Set `core.checkStat = minimal` in the bot's git directory. The index copied from the owner's
//!   holds the host's inode and device numbers; through the mount a file shows the daemon's node
//!   id and the mount's device instead, new on every mount. Measured with git 2.56.1 on a
//!   20-file project: `git diff-files` through the mount names all 20 files as changed with the
//!   default, and none with `minimal`, which leaves inode, device, owner and ctime out.
//! - Keep both backing folders out of the sandbox's reach by any path. The daemon never follows a
//!   symlink, but in the bot's view the kernel does, and a path that reaches a backing folder
//!   directly skips the filter.
//! - Never pass a bind mount of a subfolder of one backing folder as the other: the start checks
//!   cannot tell it.
//! - Keep the mount point visible only inside the sandbox: mount it in the sandbox's own mount
//!   namespace, or bind it there and keep the host path where no work-tree symlink that a host
//!   tool follows can reach. Through the mount the bot's git directory has its `HEAD`.
//! - Keep the daemon's arguments, which name both backing folders, unreadable from the sandbox:
//!   run the sandbox in its own PID namespace. Any local user reads a command line, so pass them
//!   on the daemon's standard input instead ([`ARGS_ON_STDIN`]).
//! - Keep the bot's git directory at start within [`limits::WALK_ENTRIES`] entries and
//!   [`limits::PATH_DEPTH`] folders, or the start refuses it.
//! - Once the bot has had access, never run git with the bot's git directory as `GIT_DIR`, inside
//!   it, or reading its config, outside the sandbox, whatever its `HEAD` is called on disk.
//!   Measured with git 2.56.1: with `GIT_DIR` set to a folder that holds no `HEAD`, git reads its
//!   `config` and runs an alias or a pager it names.
//! - Protect every work-tree path the owner's git config names, found as above (`--protect`).
//!   `launch` does not in the MVP: its known gap.
//! - Refuse to start when a protected path, a folder above one or anything below a protected
//!   folder is a symbolic link, or a protected file that is not a folder has a second hard link.
//!
//! # What an import tool must assume
//!
//! A tool that later brings the bot's commits to the owner reads the bot's git directory in the
//! stored form (`HEAD` named [`STORED_HEAD`] at every depth), and must treat every byte of it as
//! hostile: config, hooks, symrefs in `HEAD` and under `refs/` (`ref: ../../..`),
//! packed refs, the index and its extensions, alternates, `commondir`, `gitdir` files, symlinks,
//! and objects. It must not run git with that directory as its repository or read its config. It
//! should copy the objects it needs by id into a repository of its own, under its own config and
//! with no hooks, check them there, and name the refs itself.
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
mod fuse;
pub mod limits;
mod listing;
mod mount;
mod ops;
pub mod policy;
mod table;

/// The daemon's one argument when it reads the others from its standard input, off its command
/// line, where any local user reads them: each followed by a NUL, the last one [`ARGS_END`]. It
/// reads its standard input to the end, then puts `/dev/null` in its place, so nothing it starts
/// gets it.
pub const ARGS_ON_STDIN: &str = "--args-on-stdin";

/// The last argument on standard input. A list without it was cut short, and the daemon refuses
/// to start rather than run with fewer `--protect` paths than its caller named.
pub const ARGS_END: &str = "--end";

pub use backing::STORED_HEAD;
pub use fuse::Fuse;
pub use mount::{FS_NAME, Settings, StartError, check, mount};
