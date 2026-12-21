//! Starts a bot's provider in the jail, over the `.git` filter's view of its project.
//!
//! `foldbots-launch run SETTINGS [--] ARGS...` reads a bot's settings ([`settings::Settings`],
//! a JSON file the caller writes), then:
//!
//! 1. takes a lock on `<private>/lock` and refuses to start while any mount namespace of the
//!    machine still has a mount at `<private>/mnt`;
//! 2. removes the named MCP servers from `--mcp-config` in `ARGS`;
//! 3. reads the owner's repository with `git rev-parse` and `git config -z --show-origin
//!    --includes --list` (and each include file, ten deep, as git reads them: measured), and
//!    writes the paths to protect, with why, and the values it could not follow, to
//!    `<private>/protected.json` (see [`protect`]); with `refuse_unresolved` set, any such
//!    value stops the start here;
//! 4. makes the bot's git directory at `<private>/git` if it is missing, and the mount point;
//! 5. starts its own inner half in a new user, mount and PID namespace (an outer bubblewrap
//!    that holds `CAP_SYS_ADMIN` only there), which starts the filter, waits for its ready line
//!    and for the mount in its own `mountinfo`, drops every capability and runs the jail over
//!    the mount;
//! 6. when the provider ends, or on SIGTERM, SIGINT or SIGHUP, stops the jail and the filter,
//!    and confirms that no process of the machine keeps a mount at the mount point;
//! 7. reads the owner's config again and records in `protected.json`, as `changed`, the paths
//!    it names now and did not at the start, and as `changed_unresolved`, the values it cannot
//!    follow now and could at the start, or that are new.
//!
//! It exits with:
//!
//! - 128 plus the signal's number when SIGTERM, SIGINT or SIGHUP reached it before the end, even
//!   if the provider had already exited by then. A stop signal kills the provider at once,
//!   with SIGKILL and no grace; the filter is then asked to stop, and past 30 seconds the
//!   namespace is killed whole.
//! - [`inner::FILTER_DIED`] (124) when the filter ended while the provider ran: the launcher
//!   ends the provider, and confirms the unmount.
//! - [`inner::LAUNCH_FAILED`] (125) when it failed itself: settings it refuses, a start it
//!   refuses or could not make, or an unmount it could not confirm after the run.
//! - Otherwise the provider's status, as the jail's bubblewrap passes it on: 128 plus the
//!   signal's number when a signal ended the provider (`lifecycle_provider_killed`: 137).
//!
//! A provider that exits with 124 or 125 itself reads the same; the launcher's message on
//! standard error tells them apart.
//!
//! `foldbots-launch plan SETTINGS` prints the protected paths as JSON and changes nothing; it
//! exits 0 whether or not values are unresolved.
//!
//! # Guarantees
//!
//! Each is shown by `mise run launch` (`tests/e2e`), with a control that reaches the target
//! outside the launcher, and a mutation of the rule that makes the test fail (recorded in the
//! work's evidence).
//!
//! - The jail's own targets hold through the launcher: its hostile probe reaches 0 of its 38
//!   outside targets, and each allowed one (`jail_probe_through_the_launcher`).
//! - From inside, the provider reaches none of: the real project's `.git` (the path shows the
//!   bot's), the bot's git directory or the launcher's folder on disk, the owner's objects for
//!   writing, and the mount where the host would see it (`launcher_targets`).
//! - Of every process, the provider sees two: the jail's entry, whose command line it reads
//!   (the socket's path, the port, the provider's path and the provider's arguments) and whose
//!   environment it cannot read, and itself. No bubblewrap, no inner half, no filter and no
//!   launcher: the settings' path, the mount point and the launcher's environment, which the
//!   host reads, are in no `/proc/*/cmdline` or `/proc/*/environ` it can read
//!   (`what_the_provider_reads_of_any_process`).
//! - No command line of the chain but the launcher's own names an option, a path or a value of
//!   the settings, with two exceptions the launcher cannot move: `fusermount3`'s names the mount
//!   point, and the jail's command (the entry, the socket's path, the port, the provider and its
//!   arguments) stays on the jail's bubblewrap's, the entry's and the provider's. The namespace's
//!   bubblewrap reads its options from descriptor 4 (`--args`) and the inner half its plan from
//!   descriptor 3; the jail's bubblewrap gets its options and filter the same way from
//!   [`jail::JailCommand`]; the filter reads its arguments on standard input. The namespace's
//!   bubblewrap, the inner half and the filter have for environment the settings' search path
//!   and label, and the filter the mount helper's path, never the caller's; the jail's
//!   bubblewrap none. Read from the host by role, with the settings' paths, the jail's
//!   variables, the launcher's environment and the options as needles
//!   (`what_a_host_user_reads_of_the_chain`).
//! - No step starts with fewer options than meant. Each list goes on a sealed memory file,
//!   written whole and read back before the program starts, or the start fails (unit tests in
//!   `handoff`); the filter refuses an argument list that does not end with its end mark (its
//!   unit tests); the inner half refuses a plan cut short, and to run in any of the launcher's
//!   user, mount and PID namespaces, so a namespace bubblewrap started without one stops before
//!   it mounts (unit tests in `inner`; `what_a_host_user_reads_of_the_chain` checks the
//!   namespaces from the host).
//! - The provider's standard input and output are the launcher's; the jail's system call filter
//!   and options go to bubblewrap on descriptors of their own (`stdio_passes_through`).
//! - No descriptor the launcher's caller left open reaches anything the launcher starts, and the
//!   provider holds none above 2: the lock, the filter's FUSE descriptor and the launcher's
//!   folders stay with the launcher and the filter, the plan with the inner half, close-on-exec,
//!   and the filter's standard input is `/dev/null` once it has read its arguments
//!   (`descriptors_stop_at_the_launcher`).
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
//! - Paths the owner's git config names as programs or includes, as far as [`protect`] can
//!   follow them, and the engine's own files are read-only inside and listed: for husky 9's
//!   real layout, its hooks folder, the parent where the owner's hooks live, and what its `h`
//!   puts in `PATH` (`husky_hooks_path_is_protected_and_listed`). Values it cannot follow are
//!   listed by key and origin, and stop the start when the settings ask
//!   (`unresolved_values_stop_the_start_only_when_asked`); what the config names after the run
//!   and did not before is listed as changed (`a_config_changed_during_the_run_is_reported`).
//! - Named MCP servers never reach the jail: not in the provider's arguments, not in any command
//!   line it can read (`mcp_servers_are_stripped`).
//! - The filter stops and its unmount is confirmed when the provider exits or is killed, and
//!   when the launcher gets SIGTERM, SIGINT or SIGHUP. A filter that ends while the provider
//!   runs ends the provider, with status 124 (`lifecycle_filter_killed`). No thread of the
//!   inner half holds a capability while the jail runs, and the jail starts only while the
//!   filter runs and its mount is the mount point's last (`inner_half_threads_hold_no_capability`,
//!   unit tests in `inner`). When the launcher is killed, the kernel
//!   ends its namespace, and the mount with it, and the next start finds nothing in its way. A
//!   second launcher for the same bot, two starts racing before either mounts, or a mount left
//!   at the mount point on the host or in any namespace, stops the start (`lifecycle_*`;
//!   `lifecycle_held_start` holds the first start after its lock and before its mount). An
//!   inner half that runs in any of the launcher's namespaces starts nothing
//!   (`an_inner_half_in_the_launchers_namespaces_starts_nothing`).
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
//! - The protected list is best effort, and a snapshot. [`protect`] says what it follows, what
//!   it over-protects and what it leaves unresolved; settings of tools not installed where its
//!   key table was surveyed are not covered beyond the rows it lists. Between the start and the
//!   end the bot writes everything else; `changed` names what the config named by the end, not
//!   what the bot did with it.
//! - The owner's objects, all of them. The provider reads every object of the owner's store
//!   through the read-only alternates, unreachable ones included: a secret committed and then
//!   reset away, a dropped stash. A caller that wants them gone runs, before the start, `git
//!   reflog expire --expire=now --all` and `git gc --prune=now` in the owner's repository, or
//!   gives the bot a fresh clone to work on.
//! - `.lfsconfig` the bot writes. git-lfs (not installed where this was written; its
//!   git-lfs-config(5) says so) reads a `.lfsconfig` in the work tree for a few keys, among
//!   them the LFS server's URL: one the bot writes can point the owner's next `git lfs push` or
//!   fetch at a server the bot chose, which then receives the owner's LFS objects or serves its
//!   own. It runs no program. Add `.lfsconfig` to the settings' `protect` list to keep it
//!   read-only.
//! - What a local user on the host still reads. Any user: the launcher's command line, as its
//!   caller wrote it (the settings' path and the provider's arguments, MCP config included,
//!   before any server is stripped); `fusermount3`'s, which names the mount point below the
//!   launcher's folder, as libfuse starts it; and the jail's command on the jail's bubblewrap,
//!   the entry and the provider. The launcher's own user, besides: the launcher's environment,
//!   which is its caller's, and the provider's, which holds the jail's variables; the entry's
//!   is not readable, since it is not dumpable. Inside, only the entry's command line is
//!   readable: anything secret in the provider's arguments is readable by the provider.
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
//!   object (a file path) stops the launcher. A provider that takes its config over standard
//!   input, as JSON-RPC, would need a proxy on that input that parses every message, removes
//!   the named servers from the config it carries, and ends the run on anything it cannot
//!   parse. The launcher does not do that.
//! - Point the engine's provider binary at a wrapper that calls `foldbots-launch run`, so the
//!   engine's arguments reach the launcher, not the provider. Put no secret in those arguments:
//!   any local user reads the launcher's command line. Values go in the settings' `env`.
//! - Keep the project, the `private` folder and the state where the jail lets the bot write:
//!   not `/var/tmp` itself, not a disk's mount folder or above it, nowhere below the folders
//!   host programs trust, and not in, below or above a place of the home that programs read and
//!   run, such as `~/.config`, `~/.local`, `~/.ssh` or a shell's startup files (the lists are on
//!   [`jail::Jail::new`]). The bot writes the project and the bot's git directory through the
//!   mount, so the jail holds them to those rules, and the launcher stops before the provider
//!   runs otherwise (`private_in_a_home_place_programs_read`).
//! - Treat the bot's git directory as hostile, as `gitfilter` says an import tool must.
//! - After a launcher was killed, nothing needs cleaning: the next `run` checks that nothing is
//!   left and refuses to start otherwise.
//! - Clear what the bot leaves that stops its next start. A socket at the top of the bot's git
//!   directory, or a link there to one, makes the jail refuse to bind it (status 125, "is or
//!   holds a socket"): remove it from `<private>/git` while no launcher runs for the bot
//!   (`a_socket_left_in_the_bot_git_stops_the_next_start`).
//! - Call [`run::run`] as a library only from a process that can give up SIGTERM, SIGINT and
//!   SIGHUP: it handles them while it runs, and the handler library it uses (signal-hook) does
//!   not restore their default action after, so the process no longer ends on them. Call it
//!   from a thread that lives until it returns, one call at a time per process: the namespace's
//!   bubblewrap runs with `--die-with-parent`, which the kernel ties to the thread that started
//!   it (a bubblewrap started by a thread that then ended was killed while its process ran on,
//!   measured). Its signal thread, and any kill it still had pending, end when it returns.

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
pub mod tools;

/// The paths the filter would protect in the settings' project, and why, as JSON. Changes
/// nothing.
pub fn plan(settings: &settings::Settings) -> Result<String, owner::Error> {
    let git = settings.git();
    owner::read(&git, &settings.project)?;
    let report = protect::find(&git, &settings.project, &settings.protect)?;
    report.json(None)
}
