//! Brings a bot's commits from its own git directory to its owner's repository (import), and
//! from there to one of the owner's remotes (publish). The bot's git directory is hostile input:
//! the bot writes every byte of it.
//!
//! [`Ferry`] implements the broker's git port; the broker decides, this crate carries out exactly
//! what it decided. [`ferry`] holds the same operations, blocking.
//!
//! # What the caller must hold
//!
//! - No folder on the way to the bot's git directory, nor the owner's repository, nor
//!   [`Settings::work`], nor the git program [`Settings::git`] names, is writable by a bot. The
//!   crate opens the bot's directory below one handle and trusts the path to it.
//! - [`Settings::path`] names folders no bot writes: git and what it starts are found there.
//! - [`Ferry::new`] is given the broker's deadline for a git call (`broker::Timing::git_deadline`,
//!   six minutes by default) and refuses one that leaves an import less than
//!   [`limits::CHECKS_MARGIN`] before [`Limits::owner_time`], and a [`Place::protected`] path that
//!   could match no path: one with a part that climbs (`..`), one that is absolute (`/` or `\`
//!   first), and one with no part once its `.` and empty parts are dropped (`.`, `./`, empty).
//! - [`Place::push_env`] is how the caller hands a push what the owner's setup needs, such as the
//!   variable that reaches an SSH agent or names a credential helper's socket. Nothing else of the
//!   caller's environment reaches git. The suite pushes only to a local bare repository: a push
//!   over SSH or HTTPS with what `push_env` hands it is unproven here.
//! - Git runs in a process group of its own (`process_group(0)`), not a session of its own: it
//!   keeps the caller's controlling terminal, and a transport program could read from it or be
//!   stopped by it. A caller with a terminal must run this crate with none: as a daemon, or in a
//!   session of its own.
//! - The bot may be running while its directory is read. Every file is read once, within its
//!   bound, into the quarantine or memory, and every check runs on that copy: a bot that writes
//!   meanwhile gets a refusal or a failure, never an unchecked object or ref.
//!
//! # Reading the bot's git directory
//!
//! Only as data ([`botdir`]): no git runs with it as its repository and nothing reads its config.
//! A branch's commit comes from its loose ref, following a symbolic ref only to another branch
//! of `refs/heads/` and at most [`limits::SYMREF_HOPS`] times, else from its line in
//! `packed-refs`, whose every line must parse. Every file is opened below one handle on the
//! folder (`openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV`, and
//! `RESOLVE_NO_MAGICLINKS`, which `RESOLVE_NO_SYMLINKS` already holds), and must be a regular file
//! within its bound. A pack's header is read first and its object count bounded before git sees
//! the pack. Only a full object id of the owner's hash is taken. Nothing else is read: not
//! `config`, hooks, `alternates`, `commondir`, `gitdir` files, the index or logs. Ref names are
//! never read from the folder: the broker's grammar makes them, and the tool names the ref it
//! writes.
//!
//! # The quarantine and which layer checks what
//!
//! Each import makes a fresh bare repository from an empty template, under its own config, and
//! takes the bot's objects into it ([`quarantine`]): each pack through `git unpack-objects` under
//! a memory bound, each loose object copied by name, so every object there is loose. The owner's
//! object folder is its one alternate, by this tool's choice, added only after the bound on the
//! bot's objects. Bounds ([`limits`]): packs, bytes, objects, an object's size (from headers,
//! before any content is read), git's address space, tree depth, delta depth, output and time.
//!
//! - `git fsck --strict --no-full` hashes and checks every loose object, and so every object the
//!   bot brought: a packed one was unpacked first. It would not look into a pack, and
//!   `index-pack --fsck-objects` does not read `fsck.<id>` settings, nor check a `.gitmodules`
//!   blob outside the pack (measured with git 2.43.0 and 2.56.1): that is why nothing is
//!   left packed. The hostile suite runs every `.git` and `.gitmodules` case both loose and
//!   packed.
//! - Measured with git 2.43.0, 2.44.0 and 2.56.1, `fsck --strict` refuses a tree entry named
//!   `.git` in every form git itself treats as `.git`: any letter case, trailing spaces or dots,
//!   the HFS+ ignorable code points git lists (`.g\u{200c}it`; not every invisible one: U+200B
//!   is not among them), NTFS short names (`git~1`) and streams (`.git::$INDEX_ALLOCATION`), and
//!   `\` as a separator (`x\.git`). That is fsck's refusal of `.git`; the report below reads the
//!   names it always reports in more forms than fsck does. It refuses a `.gitmodules`
//!   that is a symlink or whose URL or path reads as an option, whose `update` runs a command, or
//!   whose name climbs, also when the blob is the owner's. Four checks git-fsck(1) lists at the
//!   level `info` are raised to errors (`quarantine`'s `FSCK_ERRORS`): `.gitattributes`,
//!   `.gitignore` and `.mailmap` through a symlink, and a `.gitmodules` git cannot parse. The other
//!   `info` ones are about refs or a tag's form (`badTagName`, `missingTaggerEntry`) or a file mode
//!   git reads as the nearest valid one (`badFilemode`). No form was found that fsck misses, so
//!   this crate adds no name check of its own.
//! - `git rev-list --objects` from the branch's commit to the import's base: the owner's branches
//!   (`refs/heads/`) and the bot's own namespace (`refs/foldbots/<bot>/`), nothing else. Every
//!   object it needs is one the bot brought. An object of the owner's that only a stash, a tag, a
//!   remote-tracking ref, a note, another bot's namespace or nothing at all reaches, which the bot
//!   may name to learn of it or to carry it into a branch it can publish, is refused unless the
//!   bot brings it. The base goes to git on standard input, one line per ref, after the listing
//!   of the refs, bounded by [`Limits::output`] (16 MiB: about 400,000 refs with SHA-1 ids); an
//!   owner with more is refused as [`Error::OwnerBound`], which the broker logs as such.
//!   An owner on a detached `HEAD` with no branch has an empty base but for the bot's namespace:
//!   the bot must bring every object.
//! - A root commit is refused while the owner has a branch: a bot's history grows from the owner's.
//! - The namespaced ref is moved only forward unless the import is forced, and a branch whose ref
//!   would clash with another of the bot's (`a` and `a/b`) is refused.
//! - The owner's `git index-pack --strict`, with the same four checks raised, indexes what reaches
//!   its store.
//!
//! # The report
//!
//! Not a refusal: the changed paths of every commit the branch brings that none of the owner's
//! branches (`refs/heads/`) has, read from `git log --raw` as git streams it, merges against each
//! parent, with no replace ref. Each path is matched whole as it streams, part by part, never
//! from a cut copy. Its parts are read as the owner's platform may read them, more widely than git
//! itself (`fold`): `\` separates parts as `/` does; each part is decoded as UTF-8 (bytes that
//! are not are dropped), and each non-ASCII code point becomes the ASCII that Unicode's full case
//! folding, compatibility decomposition (NFKD) and the dropping of combining marks make of it or
//! of its uppercase (`ſ` is `s`, the Kelvin sign `k`, `ı` and `İ` `i`, `ﬁ` `fi`, `ß` `ss`,
//! fullwidth letters their ASCII ones), and is dropped when they make none (U+200C, U+FEFF);
//! then everything from its first `:` on is dropped, and it is taken in ASCII lower case without
//! trailing dots and spaces. The table comes from the Unicode Character Database 16.0
//! (`fold/table.py`). A `.` or empty part is skipped. A part that folds to nothing from bytes
//! that are not ASCII (`文档`, U+200C alone) is not skipped: it is its bytes up to any `:`, as they
//! are, which equal no folded name. A path is reported when such a part is
//! `.gitattributes`, `.gitmodules` or `.lfsconfig`, or could be an NTFS short name of one
//! (`gitatt~1`, `gi7d29~1`, `lfscon~1`, `~1234567`), at any depth; when its parts begin with the
//! parts of a path the caller names as protected, read the same way, each part also matched by
//! what could be its short name (`HUSKY~1`, `HU5E3A~2`, `TOOL~1.JSO`); when a part may climb
//! (`..`, also after a `\`); or when it is a new or changed symlink or a gitlink. A protected
//! path the caller names is read the same way, its `.` and empty parts dropped, so `文档` reports
//! `文档/a` and no other path; one that could match no path is refused (see above). Still out: a
//! platform whose folding differs from Unicode's tables, as one on a later Unicode version that
//! maps more code points to ASCII than 16.0 does; and, for a part matched by its bytes, every
//! other spelling a platform opens as the same name: another normal form (NFC against NFD),
//! another case of a letter that is not ASCII (`ж` for `Ж`), an added ignorable code point, a
//! trailing dot or space, or a short name. A caller that must protect such a name on such a
//! platform names each spelling.
//! What is shown of a path is bounded (its first and last 1024 bytes here, then
//! [`broker::git::reported_paths`]: its start and its last part), and the list ends with `…` past
//! [`broker::git::MAX_REPORTED_PATHS`]. The broker shows each path with `?` for each code point of
//! general categories Cc, Cf, Zl, Zp, Zs but for U+0020, each Default_Ignorable_Code_Point (as of
//! Unicode 16.0, from the same generator as the fold table), and U+2800. A re-import of the commit
//! the ref already holds reports the same way.
//!
//! # Import
//!
//! Every check that needs no pack runs before one is built: the time kept for the owner's side and
//! a caller still waiting, the namespaced ref where the checks read it, no lock on it, and the
//! owner's `core.sharedRepository`. A branch that cannot move costs no pack, however often the bot
//! asks. The new objects are then packed in the quarantine (none, and nothing reaches the owner's
//! store, when the owner holds them all), staged in a folder of the owner's object store and
//! indexed there, then moved into `objects/pack` by renames that never replace a file
//! (`RENAME_NOREPLACE`), the index last, each file with the mode git's own receive gives it under
//! the owner's `core.sharedRepository` (a value git refuses, or one this crate does not read, fails
//! the import before anything is written). A staging folder on another filesystem than
//! `objects/pack`, or on one that does not refuse a rename over a file (some network and FUSE
//! filesystems), fails the import before the pack is built: the staging folder it made in
//! `objects` to find out, with its lock, its list and two empty probe files, is removed, and
//! nothing reaches `objects/pack`. A move that meets another
//! import's file of the same pack waits a moment for that import's index, and the pack is then
//! present, charged to neither the second import nor a third. A move that fails takes back only the
//! files this import moved, none once an index of that name is in place; a whole pack of the same
//! name already there is left as it is, and nothing is charged. The next import removes what a dead
//! one left: the staging folder and the `.pack` and `.rev` it moved with no `.idx` beside them,
//! recognised by its lock and its list (see the `store` module). `refs/foldbots/<bot>/<branch>` is
//! set by compare-and-swap on its old value, never through a symbolic ref. The ref and its lock are
//! read again just before the receive, so a pack is not moved in for an update that can no longer
//! succeed; the pack's bytes go to the broker's [`broker::Charge`] once it is in the store,
//! whatever follows. A git that runs the update and does not end well, by an exit code or a
//! signal, is judged by the ref, read again: the import's commit there is success, the value the
//! import read is the update's failure (`Locked` while a lock stands), and anything else is
//! `Failed`. A race lost after the receive (`Failed`) leaves the pack: this crate does not
//! remove a pack from a live store, where another import or the owner's own git may already rely on
//! its objects; git's own `gc` and `prune` drop what no ref reaches, and the bytes were charged.
//! Once something was written, an import that fails, a deadline included, is `Failed`, never an
//! outcome that says nothing changed. The checks end [`Limits::owner_time`] before the deadline; an
//! import with less left, or whose caller left, ends before the owner's repository changes. A git
//! that writes there is asked to end (`SIGTERM`) at the deadline, so it removes its locks, and
//! killed [`limits::GRACE`] later. A git that cannot act on the ask in time, as one stuck in a call
//! the kernel does not return from, is killed holding its lock, and the lock file stays: the import
//! is then `Locked`, and so is every later import of that branch, before it writes anything, until
//! the owner removes `refs/foldbots/<bot>/<branch>.lock` under the git directory
//! (`reftable/tables.list.lock` in a reftable repository, which locks the whole repository and
//! may be a running git's) once no git runs there: the lock may be a live git's, so the owner
//! checks first, as `Locked`'s text says. Git names the same file when it meets the lock
//! (`Unable to create '…/work.lock': File exists`). This crate never removes a lock file. Nothing else of the owner's changes: not the work tree, the index,
//! `HEAD`, a branch or the config.
//!
//! # Publish
//!
//! The imported ref must still hold the commit the broker decided on, and the remote must be one
//! the owner's repository has by name with one URL a push goes to: a remote group
//! (`remotes.<name>`, which git 2.56 expands on push, git-push(1) "REMOTE GROUPS"), several push
//! URLs, or an empty one is no remote. The push names that commit and `refs/heads/<target>`,
//! with `+` only when forced, after `--`. Each `push.*` key git-config(1) lists, as it stands:
//!
//! - `push.followTags`: `--no-follow-tags`. `push.gpgSign`: `--no-signed`.
//!   `push.recurseSubmodules` and `submodule.recurse`: `--no-recurse-submodules`.
//!   `push.pushOption`: `-c push.pushOption=` (an empty value clears the list).
//!   `push.negotiate`: `-c push.negotiate=false`. The `pre-push` hook: `--no-verify`, besides the
//!   empty hooks folder.
//! - `push.default`, `push.autoSetupRemote`, `remote.<name>.push` and `branch.<name>.pushRemote`
//!   apply only when a push names no refspec or no remote; it names both (measured with git
//!   2.43.0 and 2.56.1).
//!   `push.useBitmaps` and `push.useForceIfIncludes` change how, not what, is pushed.
//! - `remote.<name>.mirror` makes git refuse a refspec: the publish fails, nothing is pushed.
//!
//! What the remote prints is returned for the owner's log, cut and with control characters
//! masked. A push stopped at its deadline may have reached the remote, so it is a failure, never a
//! refusal.
//!
//! # Running git
//!
//! Every git runs with a cleared environment: `PATH` from [`Settings`], `HOME` an empty folder,
//! `GIT_DIR` named, no system or global config (`GIT_CONFIG_NOSYSTEM`, `GIT_CONFIG_GLOBAL` set to
//! `/dev/null`: the owner's `~/.gitconfig` does not apply), no terminal prompt, no replace refs, no
//! optional locks; with hooks pointed at an empty folder, `core.fsmonitor` off, no automatic
//! maintenance, and `core.maxTreeDepth` set; in a process group of its own, killed whole at its
//! deadline and when it ends. A git older than [`ferry::OLDEST_GIT`] is not run
//! ([`broker::GitError::OldGit`]): the suite was run on 2.39.5, 2.42.4, 2.43.0, 2.44.0 and 2.56.1,
//! and before 2.43.0 git has no `core.maxTreeDepth` and ignores it in silence.
//!
//! # What remains open
//!
//! - Git still reads the owner's repository config, includes and all; the command line overrides
//!   hooks, `core.fsmonitor`, maintenance and the push keys above, not the rest. During a push,
//!   the transport and credential programs, `url.<base>.pushInsteadOf`, `core.sshCommand` and
//!   `remote.<name>.receivepack` apply as the owner set them, and so do `remote.<name>.vcs` (a
//!   `git-remote-<vcs>` helper), `remote.<name>.proxy` and a URL that names a helper transport
//!   (`<transport>::<address>`, gitremote-helpers(7)): each is the owner's choice of a program or
//!   a route for the push (git-config(1)).
//!   This crate reads no credential and logs none.
//! - A push also moves the owner's tracking ref `refs/remotes/<remote>/<target>` and its log.
//! - An owner whose config pushes or mirrors every ref (`remote.<name>.mirror`, or
//!   `remote.<name>.push = refs/*:refs/*`) publishes `refs/foldbots/*` with their own pushes.
//! - A process that leaves git's process group (`setsid`) and keeps its pipes open can hold a
//!   reader until it exits. The gits of an import start none; a push's transport program, the
//!   owner's, could.
//! - The memory bound is set on a running git, just after it starts (`prlimit`; a bound set
//!   before `exec` needs `unsafe`, which the workspace forbids). A git fed on stdin, as
//!   `unpack-objects` with the bot's packs, gets it before its first byte. One that reads the
//!   quarantine itself, as `fsck` and `cat-file`, runs unbound for the moment between `exec` and
//!   the call; by then each object's size has been bounded from its header.
//! - A staging folder stays in the owner's object store only if this process itself dies during
//!   an import, until the next import; its name starts `foldbots-incoming-`. A death between a
//!   move into `objects/pack` and its line in the folder's list leaves that one file unlisted, a
//!   `.pack` or `.rev` with no `.idx`, which git does not read; the owner removes it.
//! - The bot's own objects must be in its directory: an object the bot's git found only through
//!   its alternates, and the owner holds unreachable, is refused (see above).
//! - A bot's directory in the reftable format reads as having no branch.
//! - A `.gitmodules` URL `ssh://-oProxyCommand=…` or `ext::…` passes `fsck`; git refuses both
//!   when a submodule is cloned (`protocol.ext.allow`, its `ssh` checks), not here.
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
mod fold;
pub mod limits;
#[cfg(test)]
mod mounts;
mod owner;
mod port;
pub mod quarantine;
mod report;
mod run;
mod store;

pub use botdir::HashKind;
pub use error::Error;
pub use ferry::{Caller, Settings, namespaced_ref};
pub use limits::Limits;
pub use port::{Ferry, Place, Unfit};
