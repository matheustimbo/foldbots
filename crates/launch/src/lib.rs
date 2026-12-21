//! Starts a bot's provider in the jail, over the `.git` filter's view of its project.
//!
//! `foldbots-launch run SETTINGS [--] ARGS...` reads a bot's settings ([`settings::Settings`],
//! a JSON file the caller writes), then:
//!
//! 1. takes a lock on `<private>/lock` and refuses to start while any mount namespace of the
//!    machine still has a mount at `<private>/mnt`;
//! 2. removes the named MCP servers from `--mcp-config` in `ARGS`;
//! 3. reads the owner's repository with `git rev-parse` and `git config -z --show-origin
//!    --includes --list` (and each include file), and writes the paths to protect, with why, to
//!    `<private>/protected.json`;
//! 4. makes the bot's git directory at `<private>/git` if it is missing, and the mount point;
//! 5. starts its own inner half in a new user, mount and PID namespace (an outer bubblewrap
//!    that holds `CAP_SYS_ADMIN` only there), which starts the filter, waits for its ready line
//!    and for the mount in its own `mountinfo`, drops every capability and runs the jail over
//!    the mount;
//! 6. when the provider ends, or on SIGTERM, SIGINT or SIGHUP, stops the jail and the filter,
//!    and confirms that no process of the machine keeps a mount at the mount point.
//!
//! It exits with the provider's status, with 128 plus the signal's number when stopped by one,
//! and with 125 when it could not start. `foldbots-launch plan SETTINGS` prints the protected
//! paths as JSON and changes nothing.
//!
//! # Guarantees
//!
//! Each is shown by `mise run launch` (`tests/e2e`), with a control that reaches the target
//! outside the launcher, and a mutation of the rule that makes the test fail (recorded in the
//! work's evidence).
//!
//! - The jail's own targets hold through the launcher: its hostile probe reaches 0 of its 34
//!   outside targets, and each allowed one (`jail_probe_through_the_launcher`).
//! - From inside, the provider reaches none of: the real project's `.git` (the path shows the
//!   bot's), the bot's git directory or the launcher's folder on disk, the owner's objects for
//!   writing, and the mount where the host would see it (`launcher_targets`).
//! - Of every process, the provider sees two: the jail's entry, whose command line it reads
//!   (the socket's path, the port, the provider's path and the provider's arguments) and whose
//!   environment it cannot read, and itself. No bubblewrap, no inner half, no filter and no
//!   launcher: the settings' path, the filter's arguments, the mount point, the owner's objects
//!   folder and the launcher's environment are in no `/proc/*/cmdline` or `/proc/*/environ` it
//!   can read (`what_the_provider_reads_of_any_process`).
//! - The provider's standard input and output are the launcher's; the jail's system call filter
//!   goes to bubblewrap on a descriptor of its own (`stdio_passes_through`).
//! - No descriptor the launcher's caller left open reaches anything the launcher starts, and the
//!   provider holds none above 2: the lock, the filter's FUSE descriptor and the launcher's
//!   folders stay with the launcher and the filter (`descriptors_stop_at_the_launcher`).
//! - The mount is visible only in the launcher's namespace. While it runs, the host's
//!   `mountinfo` has no mount there, the folder is empty and git finds no repository in it
//!   (`launcher_targets`).
//! - Every gitfilter route, a crafted index and a link to the bot's git directory, tried by the
//!   provider inside, change nothing git takes as a repository, and the host's git then runs
//!   nothing in the project, in folders up to three deep, or through links (`route_*`,
//!   `crafted_index`, `bot_git_reached_through_a_symlink`).
//! - Inside, the owner's history reads through the alternates, the copied index matches the work
//!   tree, and commits and branches land in the bot's git directory; the owner's git is byte
//!   for byte as it was. For a repository, a linked worktree and a folder with no `.git`
//!   (`history_inside_*`).
//! - Paths the owner's git config names as programs or includes (`core.hooksPath = .husky/_`,
//!   `include.path`) and the engine's own files are read-only inside and listed
//!   (`husky_hooks_path_is_protected_and_listed`).
//! - Named MCP servers never reach the jail: not in the provider's arguments, not in any command
//!   line it can read (`mcp_servers_are_stripped`).
//! - The filter stops and its unmount is confirmed when the provider exits or is killed, and
//!   when the launcher gets SIGTERM, SIGINT or SIGHUP. When the launcher is killed, the kernel
//!   ends its namespace, and the mount with it, and the next start finds nothing in its way. A
//!   second launcher for the same bot, two starts racing before either mounts, or a mount left
//!   at the mount point on the host or in any namespace, stops the start (`lifecycle_*`).
//! - A `private` folder that is the project's subfolder on disk, bound elsewhere, is refused:
//!   folders are compared by filesystem and path within it, from `mountinfo`
//!   (`private_bound_from_the_project`).
//! - The launcher never runs git in the bot's git directory: a second start and `plan` after the
//!   bot named programs there run none of them (`restart_runs_nothing_of_the_bot`).
//! - An owner whose index is split (`core.splitIndex`), whose objects live behind its own
//!   `objects/info/alternates`, or whose `core.worktree` is not the project, is refused before
//!   anything is made (unit tests in `owner` and `botgit`).
//!
//! # Not guaranteed
//!
//! - On the host, the jail's bubblewrap command line is readable by the user's other processes,
//!   as any process's is: it names the project, the state and socket folders, the read-only
//!   paths, the mount point, the owner's objects folder, every variable of the jail's
//!   environment and every provider argument. Inside, only the entry's part is readable (see
//!   above): anything secret in the provider's arguments is readable by the provider.
//! - The bot's git directory is made once and keeps one copy of the owner's refs: the branch
//!   `HEAD` named at that first start, no tags, no other branches. Later starts keep it as the
//!   bot left it, so the owner's later commits are readable through the alternates but no ref
//!   names them. The launcher does not refresh them: writing refs into a folder the bot
//!   controls means following none of its links, through `packed-refs` and the stored form,
//!   and the bot could rewrite them anyway.
//! - The filter's start limits on the bot's git directory ([`gitfilter::limits`]) are enforced
//!   by the filter alone: a directory the bot grew past them makes the next start fail.
//! - The keyring and the outer half: the launcher, the outer bubblewrap, the inner half and the
//!   filter run without the jail's system call filter and in the caller's session keyring. The
//!   provider reaches none of them (no process, no signal, no keyring call: the jail's probe
//!   holds `keyring-*`, `processes`, `signal` and `procroot` through the launcher), but nothing
//!   here limits what they do themselves.
//!
//! # The `.git` filter's list
//!
//! Of `gitfilter`'s "What the launcher must do":
//!
//! - Stored form, never hard-linked: met. `botgit` writes `HEAD` as [`gitfilter::STORED_HEAD`],
//!   copies the index and writes every other file; unit tests in `botgit`,
//!   `history_inside_*`. Storing `HEAD` as `HEAD` makes the filter refuse to start.
//! - A read-only view of the owner's `objects` alone, named in `alternates`: met, at
//!   [`botgit::OBJECTS_INSIDE`]; `launcher_targets` (`owner-objects`), `history_inside_*`.
//! - `core.checkStat = minimal`: met; `history_inside_*` (`git diff-files` is empty inside).
//! - Both backing folders out of reach: met. The launcher's folder is never bound, and the
//!   project's path inside shows the mount; `launcher_targets`.
//! - Never a bind mount of one backing folder's subfolder as the other: met for the folders the
//!   settings name and the owner's git directory, compared on disk through `mountinfo`;
//!   `private_bound_from_the_project` and the unit tests of `mounts`.
//! - Mount point visible only inside the sandbox: met, mounted in the launcher's own mount
//!   namespace; `launcher_targets`.
//! - Daemon arguments unreadable from the sandbox: met, by the jail's PID namespace;
//!   `what_the_provider_reads_of_any_process`.
//! - The bot's git directory within the start limits: open, left to the filter's start check.
//! - Never run git in the bot's git directory outside the sandbox: met by construction (the
//!   launcher runs git in the project only, without `GIT_DIR` and the other redirecting
//!   variables); `restart_runs_nothing_of_the_bot`.
//! - Protect every path the owner's config names: met for the keys of `protect::keys`, taken
//!   from `git-config(1)` of git 2.56.1, and for path-like words in the command strings they
//!   hold; `husky_hooks_path_is_protected_and_listed` and the unit tests of `protect`.
//!
//! Of its "What stays open", the part the launcher can act on:
//!
//! - Config included from the work tree: closed for the include files the config names
//!   (protected and listed), at any depth.
//! - Programs the owner's config names in the work tree: the program itself is protected. What
//!   it then runs or reads from the work tree (a hook that runs `npm run lint`) stays open: no
//!   launcher can read that from a shell string.
//! - Drivers in the owner's global config that a bot-written `.gitattributes` switches on: open.
//!
//! # The caller's duties
//!
//! - Write the settings with absolute paths, one `private` folder per bot, mode `0700`, owned by
//!   the user the launcher runs as, apart from every folder the jail shows.
//! - For a project whose owner config runs code from the work tree (see above), either refuse
//!   the project or run the owner's git there with hooks and drivers off. `plan` and
//!   `protected.json` list what the config names.
//! - Pass MCP config inline: with servers to strip, a `--mcp-config` value that is not a JSON
//!   object (a file path) stops the launcher. The Codex app server takes its config over
//!   standard input, as JSON-RPC, so stripping it would need a proxy on the provider's standard
//!   input that parses every message, removes the named servers from the config it carries, and
//!   ends the run on anything it cannot parse. The launcher does not do that.
//! - Point T3 Code's provider binary at a wrapper that calls `foldbots-launch run`, so T3 Code's
//!   arguments reach the launcher, not the provider.
//! - Treat the bot's git directory as hostile, as `gitfilter` says an import tool must.
//! - After a launcher was killed, nothing needs cleaning: the next `run` checks that nothing is
//!   left and refuses to start otherwise.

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

pub mod botgit;
pub mod handoff;
pub mod inner;
pub mod mcp;
pub mod mounts;
pub mod owner;
pub mod protect;
pub mod run;
pub mod settings;

/// The paths the filter would protect in the settings' project, and why, as JSON. Changes
/// nothing.
pub fn plan(settings: &settings::Settings) -> Result<String, owner::Error> {
    let git = owner::Git {
        program: settings.tools.git.clone(),
        env: Vec::new(),
    };
    owner::read(&git, &settings.project)?;
    let protected = protect::find(&git, &settings.project, &settings.protect)?;
    Ok(serde_json::json!({ "protected": protected }).to_string())
}
