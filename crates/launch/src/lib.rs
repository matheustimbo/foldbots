//! Starts a bot's provider in the jail, over the `.git` filter's view of its project.
//!
//! `foldbots-launch open` starts one with no wall at all, for an owner who chose that: [`open`] says what
//! is left then. All that follows is of `run`.
//!
//! `foldbots-launch run SETTINGS [--] ARGS...` reads a bot's settings ([`settings::Settings`],
//! a JSON file the caller writes), then:
//!
//! 1. judges `ARGS` by a closed list ([`args`]), puts our own tool servers in place of the
//!    engine's, and notes whether it was started in the bot's project. A start that runs no turn,
//!    `--version` or one in another folder, goes on over an empty project of its own, without the
//!    lock and without step 4 ([`asks`]);
//! 2. takes a lock on `<private>/lock`, so one session of the bot runs at a time, and refuses to
//!    start while any mount namespace of the machine still has a mount at `<private>/mnt`. It waits
//!    for the lock, [`queue::WAIT`] at most, in the order the starts came, and gives the mount of a
//!    session that was just killed 2 seconds more if it needs them;
//! 3. refuses to start when a `protect` path, a folder above one or anything below a protected
//!    folder is a symbolic link, or a protected file that is not a folder has more than one hard link
//!    ([`protected`]);
//! 4. reads where the owner's repository is with `git rev-parse` and `git symbolic-ref` (its
//!    work tree, common git directory, index, object format, shared index and `HEAD`), and
//!    nothing else of the owner's git configuration: it lists, grades and protects nothing from
//!    it (see the known gap below);
//! 5. makes the bot's git directory at `<private>/git` if it is missing, and the mount point;
//! 6. starts its own inner half in a new user, mount and PID namespace (an outer bubblewrap
//!    that holds `CAP_SYS_ADMIN` only there), which starts the filter, waits for its ready line
//!    and for the mount in its own `mountinfo`, drops every capability and runs the jail over
//!    the mount. The provider's standard input is a pipe that only the inner half writes, line by
//!    line, with what [`input::Filter`] gives for each line the engine sent ([`pump`]);
//! 7. when the provider ends, when a line is refused, or on SIGTERM, SIGINT or SIGHUP, stops the
//!    jail and the filter, and confirms that no process of the machine keeps a mount at the mount
//!    point.
//!
//! The filter of the standard input runs in the inner half because that is the one process of the
//! chain that starts the jail and outlives it, on the host's side of it: the credentials it reads
//! stay in a memory the jail cannot see, and it ends the jail itself on a refusal. It is a thread
//! that starts after the capabilities are dropped, so it holds none.
//!
//! The filter keeps the settings' `protect` paths, and everything below each, read-only to the
//! bot: an engine's own files, named by the caller. Those are the only work-tree paths the
//! launcher protects.
//!
//! It exits with:
//!
//! - 128 plus the signal's number when SIGTERM, SIGINT or SIGHUP reached it before the end, even
//!   if the provider had already exited by then. A stop signal kills the provider at once,
//!   with SIGKILL and no grace; the filter is then asked to stop, and past 30 seconds the
//!   namespace is killed whole.
//! - [`inner::INPUT_REFUSED`] (123) when it refused what the engine sent, an argument or a line of
//!   the standard input. The reason, with no value of the engine's, is in a file of its own in
//!   `<private>/refused` ([`refused`]), whatever becomes of standard error, and then there too
//!   (`a_refusal_is_left_when_standard_error_takes_nothing`).
//! - [`inner::FILTER_DIED`] (124) when the filter ended while the provider ran: the launcher
//!   ends the provider, and confirms the unmount.
//! - [`inner::LAUNCH_FAILED`] (125) when it failed itself: settings it refuses, a start it
//!   refuses or could not make, or an unmount it could not confirm after the run. A session
//!   refused because another of the bot's is open, or left its mount, leaves its reason in
//!   `<private>/refused` too.
//! - Otherwise the provider's status, as the jail's bubblewrap passes it on: 128 plus the
//!   signal's number when a signal ended the provider (`lifecycle_provider_killed`: 137).
//!
//! The caller cannot tell from the status alone who ended the run. The provider shares the
//! launcher's standard error, so it can print the launcher's own message, and it can exit 123, 124,
//! 125, 129, 130 or 143 itself; a stop signal the launcher got and a signal that ended the provider
//! both read as 128 plus its number. Only a refusal is written beside the status, where the
//! provider cannot reach it (`a_hostile_provider_changes_nothing_of_a_refusal`); a provider's own
//! 124 and the filter's death read the same.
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
//! - A bot whose settings name the owner's Claude login ([`settings::Settings::claude_login`]) gets
//!   the login's access token at the start of each session, as [`claude_login::TOKEN_VARIABLE`] in
//!   the provider's environment, and nothing else of the file: the refresh token reaches no
//!   process, no file, no command line and no message. The access token is on no command line, and
//!   the launcher writes it in no file and no message: it goes in the plan and in the jail's
//!   options, each on a sealed descriptor, and a session does not start where a crash would write it
//!   (below). The bot can: in its project, its state, its answers and the name of a program it
//!   crashes, which the kernel logs. The jail shows the login file nowhere. The file is only
//!   read, so a session that starts after the owner's Claude Code renewed it has the new token
//!   (`a_claude_login_gives_the_provider_its_access_token_alone`,
//!   `a_new_session_takes_the_renewed_claude_login`). A login that is missing, a link, open to
//!   others, another user's or not in the form Claude Code writes starts no session, and leaves its
//!   reason in `<private>/refused` (`a_claude_login_that_is_not_right_stops_the_session`). A start
//!   that can run no turn gets a stand-in for the token, whatever the login is, and goes on
//!   (`a_start_that_runs_no_turn_gets_no_token`). What an engine asks in the
//!   bot's project counts as a session, so it gets the token too.
//! - A crash of the launcher, of what it starts or of anything in the jail leaves no core file and
//!   hands nothing to a crash handler that is a program, such as systemd-coredump. Each has a core
//!   limit of 1 byte, soft and hard ([`jail::lower_core_limit`]), set before the settings are read,
//!   and the jail's filter lets none lower it (`no_process_of_the_chain_can_leave_a_core`,
//!   `a_crash_leaves_the_token_nowhere`). Two hosts are not covered: one whose
//!   `kernel.core_pattern` hands crashes over a socket, as `systemd-coredumpd.service` sets it,
//!   which no limit stops, and one that starts the launcher with a hard limit of 0 and has a
//!   program there. On both, a bot on the owner's Claude login does not start: [`run::check`] says
//!   so, and so does each session, in `<private>/refused`
//!   (`the_checks_refuse_only_the_login_where_a_crash_is_kept`,
//!   `a_crash_handler_no_limit_stops_keeps_the_login_out`,
//!   `a_hard_core_limit_of_0_stops_only_the_login`). Every other bot starts there, and a crash of
//!   it leaves its environment, with no credential of the owner's, and its memory, with the
//!   conversation, where the host keeps its crashes. A pattern that changes while a session runs
//!   is seen at the next one.
//! - The provider's environment is the settings' `env`, that token if the bot has one, `PWD`
//!   (bubblewrap's) and [`jail::PORT_ENV`], nothing of the launcher's caller
//!   (`provider_environment`, by name only). The launcher's own git runs with
//!   `HOME`, `PATH`, `GIT_OPTIONAL_LOCKS` and `GIT_TERMINAL_PROMPT` alone (unit tests in
//!   `owner`).
//! - The provider's standard output and error are the launcher's; the jail's system call filter
//!   and options go to bubblewrap on descriptors of their own (`stdio_passes_through`).
//! - The provider reads no byte the engine wrote: every line it gets is one the filter wrote
//!   ([`input`] says what passes). None of the engine's tool servers nor the owner's reaches it,
//!   by an argument or on its standard input, whatever their names; ours are in its arguments
//!   (`the_engines_tool_servers_never_reach_the_provider`).
//! - A line that is refused, and a last line with no newline, do not reach it. A refused argument
//!   starts nothing (`a_refused_line_ends_the_run`, `refused_arguments_start_nothing`, unit tests
//!   in [`pump`]).
//! - The run ends cleanly, with nothing left, when the engine closes its end early, in the middle
//!   of a line or with the provider not reading, when a line never ends, when the provider ends
//!   first and on a stop signal (`input_ends_cleanly_however_it_ends`).
//! - No turn runs for another folder: a launcher started elsewhere than in the project refuses
//!   the first `user` line. It starts all the same, since an engine asks a provider its version
//!   and what it can do from any folder (`a_turn_in_another_folder_is_refused`).
//! - What an engine asks so is answered while a session of the bot is open, and the provider that
//!   answers sees an empty project (`what_starts_no_turn_answers_beside_an_open_session`). A
//!   provider asked in the project's own folder is taken for a session, whatever it is asked: a
//!   session that comes meanwhile waits for it to end, and it waits for an open one. Whoever waits
//!   more than [`queue::WAIT`] is refused.
//! - A start that finds the bot's lock held waits for it and has nothing of a session meanwhile: no
//!   jail, no filter, no mount. Starts that wait are served one at a time, and one that is killed
//!   as it waits is in no one's way (`lifecycle_waiting_starts`,
//!   `lifecycle_waiting_for_a_killed_start`). One whose engine closes its end of the standard input
//!   as it waits is refused then, and what the engine wrote before is not run
//!   (`engine_leaves_as_it_waits`). One that need not wait runs it.
//! - The inner half takes less than [`input::RESERVED`] with the longest line a filter takes
//!   (`the_longest_line_takes_no_more_memory_than_is_reserved`).
//! - No descriptor the launcher's caller left open reaches anything the launcher starts, and the
//!   provider holds none above 2: the lock stays with the launcher and the inner half, the
//!   filter's FUSE descriptor and the launcher's folders with the launcher and the filter, the plan
//!   and the socket to the launcher with the inner half, close-on-exec, and the filter's standard
//!   input is `/dev/null` once it has read its arguments
//!   (`descriptors_stop_at_the_launcher`).
//! - The mount is visible only in the launcher's namespace. While it runs, the host's
//!   `mountinfo` has no mount there, the folder is empty and git finds no repository in it
//!   (`launcher_targets`).
//! - Every gitfilter route, a crafted index and a link to the bot's git directory, tried by the
//!   provider inside, change nothing git takes as a repository, and the host's git then runs
//!   nothing those routes planted, in the project, in folders up to three deep, or through
//!   links (`route_*`, `crafted_index`, `bot_git_reached_through_a_symlink`). This covers the
//!   filter's routes only: a program the owner's own config names in the work tree is the known
//!   gap below.
//! - Inside, the owner's history reads through the alternates, the copied index matches the work
//!   tree, and commits and branches land in the bot's git directory; the owner's git is byte
//!   for byte as it was. For a repository, a linked worktree and a folder with no `.git`
//!   (`history_inside_*`).
//! - The settings' `protect` paths stay as they were: from inside, writing, appending,
//!   changing the mode, writing another ASCII case of the name, writing below a protected
//!   folder, renaming, removing and linking in its place are each refused, a file, a link or a
//!   folder at a protected path that does not exist is not made, and a path no setting names is
//!   written (`engine_files_stay_read_only`). The rule is the filter's, by path
//!   ([`gitfilter`]'s policy); the launcher reads no git config for it.
//! - A link the owner left that would lead a write past that rule stops the start (125), naming
//!   the path: a symbolic link at a protected path, at a folder above one or below a protected
//!   folder, and a protected file with a second hard link. The filter follows no link, while the
//!   kernel inside follows them, so without this the bot writes the link's target or the file's
//!   other name (`links_at_protected_paths_stop_the_start`, unit tests in [`protected`]). The
//!   walk goes down from one descriptor of the project without following links, reads at most
//!   [`protected::ENTRIES`] (10,000) entries below the protected folders, all together, and
//!   stops the start past that. A path that does not exist yet passes: the filter refuses to
//!   create it.
//! - The filter stops and its unmount is confirmed when the provider exits or is killed, and
//!   when the launcher gets SIGTERM, SIGINT or SIGHUP. A filter that ends while the provider
//!   runs ends the provider, with status 124 (`lifecycle_filter_killed`). No thread of the
//!   inner half holds a capability while the jail runs, and the jail starts only while the
//!   filter runs and its mount is the mount point's last (`inner_half_threads_hold_no_capability`,
//!   unit tests in `inner`).
//! - One session of a bot runs at a time, also when any of the launcher's processes is killed, at
//!   any moment. The inner half starts nothing before it holds the bot's lock itself, which it asks
//!   its launcher for, and holds it until it ends: a launcher that is gone by then gives none, and
//!   nothing starts. When the launcher goes later the kernel ends the session, or else the inner half
//!   sees it and stops as on a stop signal (`lifecycle_orphaned_start`, `lifecycle_launcher_killed`,
//!   `killed_session_keeps_its_lock`, `killed_two_at_once`). The lock may come free an instant before
//!   the kernel has ended the rest of the session, so the next start also waits for the mount to go
//!   (`lifecycle_mount_that_goes_late`).
//! - No bot stays locked by a start that was killed. Only the launcher and an inner half that runs
//!   ever hold the lock. The first process of a namespace waits for ever when its bubblewrap ends
//!   before letting it go on, and holds none: the launcher kills it, or the bot's next start does when
//!   the launcher was killed (`killed_stuck_before_it_runs`, `killed_launcher_as_it_starts`). Until
//!   then it keeps the launcher's standard streams open. The same holds for the folder of a start that
//!   runs no turn (`killed_asks_keeps_its_folder`).
//! - Nothing a process outside this bot's own start can do makes the look for such a left process
//!   wait, grow without bound, or end a process that does not hold this bot's plan. It is by its plan
//!   that one is known: a memory file at descriptor 3 that no one can change and that begins with
//!   this bot's mount point. A process that forges one is ended, and it alone
//!   (`killed_others_hold_no_start_up`, unit tests in `handoff` and [`asks`]).
//! - Nothing a process outside this bot's own start can do makes the launcher wait without bound
//!   while it holds the lock. The inner half has [`handoff::ASKS_WITHIN`] to ask for it. When it does
//!   not, or the lock cannot be sent to it, the launcher kills the namespace, tells the owner why and
//!   ends with 125, and the lock is free (`killed_others_keep_no_lock_from_a_start`, unit tests in
//!   `handoff`).
//! - A second launcher for the same bot, two starts racing before either mounts, or a mount left
//!   at the mount point on the host or in any namespace, stops the start when it outlasts
//!   [`queue::WAIT`] (`lifecycle_*`;
//!   `lifecycle_held_start` holds the first start after its lock and before its mount). An
//!   inner half that runs in any of the launcher's namespaces starts nothing
//!   (`an_inner_half_in_the_launchers_namespaces_starts_nothing`).
//! - A `private` folder that is the project's subfolder on disk, bound elsewhere, is refused:
//!   folders are compared by filesystem and path within it, from `mountinfo`
//!   (`private_bound_from_the_project`).
//! - The launcher runs no tool the bot can change: a tool whose folder is a bind mount of a
//!   project folder, a tool of the launcher's user with a second name in the project, a mount at
//!   or below a folder the bot writes, and such a folder on an overlay, are refused before the
//!   provider starts, so no program the launcher runs outside the jail (its git, which reads
//!   the owner's repository at every start, the namespace's bubblewrap, the filter and
//!   `fusermount3`), and not the jail's entry either, is one the bot wrote during an earlier run
//!   (`a_tool_bound_from_the_project_is_refused`, `a_tool_hard_linked_into_the_project_is_refused`,
//!   `a_tool_bound_below_the_state_is_refused`, `a_tool_under_an_overlay_of_the_state_is_refused`;
//!   the rules are in [`tools`]).
//! - The launcher never runs git in the bot's git directory: a second start after the bot named
//!   programs there runs none of them (`restart_runs_nothing_of_the_bot`).
//! - The launcher's own git runs none of the programs the owner's config names (a monitor, a
//!   pager, an editor, hooks), and the caller's git variables change nothing it reads of the
//!   owner's repository (`owner_programs_never_run`, `a_callers_git_variables_change_nothing`).
//! - An owner whose index is split (`core.splitIndex`), whose objects live behind its own
//!   `objects/info/alternates`, or whose `core.worktree` is not the project, is refused before
//!   anything is made (unit tests in `owner` and `botgit`).
//!
//! # Not guaranteed
//!
//! - **Known gap: the owner's git runs what the bot wrote.** A bot can edit files in the
//!   project's work tree. If the owner's git is configured to run a file from the work tree (a
//!   hooks folder inside the project, such as husky's `core.hooksPath = .husky/_`; an alias; a
//!   filter, diff or merge driver, including one the owner's global config defines and a
//!   bot-written `.gitattributes` switches on; a config file included from the work tree), the
//!   owner's own git command runs what the bot wrote. The launcher does not detect or warn about
//!   this in the MVP: it reads no git config to find such files, and protects only the paths the
//!   settings' `protect` names. The planned unit is the git config list, after the MVP. Until
//!   then the caller's duties below say what a caller does about it.
//! - The owner's objects, all of them. The provider reads every object of the owner's store
//!   through the read-only alternates, unreachable ones included: a secret committed and then
//!   reset away, a dropped stash. A caller that wants them gone runs, before the start, `git
//!   reflog expire --expire=now --all` and `git gc --prune=now` in the owner's repository, or
//!   gives the bot a fresh clone to work on.
//! - Filesystems that fold case beyond ASCII or normalise Unicode (casefold ext4 or f2fs, APFS,
//!   ZFS with `normalization`). The filter compares a protected name with the bot's byte for
//!   byte, folding ASCII case only; there another spelling of a protected name can reach the
//!   same file, and the bot can write it.
//! - Config the owner's own environment places elsewhere. The launcher's git runs from a
//!   cleared environment with the owner's `HOME` ([`owner::Git::run`]), so what it reads of the
//!   repository (`core.worktree`, `core.splitIndex`) follows the system file, `~/.gitconfig`,
//!   `~/.config/git/config` and the project's own; an owner whose environment sets
//!   `XDG_CONFIG_HOME`, `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM` or `GIT_CONFIG_NOSYSTEM` has
//!   settings the launcher's git does not read.
//! - `.lfsconfig` the bot writes. git-lfs (not installed where this was written; its
//!   git-lfs-config(5) says so) reads a `.lfsconfig` in the work tree for a few keys, among
//!   them the LFS server's URL: one the bot writes can point the owner's next `git lfs push` or
//!   fetch at a server the bot chose, which then receives the owner's LFS objects or serves its
//!   own. It runs no program. Add `.lfsconfig` to the settings' `protect` to keep it read-only.
//! - What a local user on the host still reads. Any user: the launcher's command line, as its
//!   caller wrote it (the settings' path and the engine's arguments, an MCP config among them
//!   included); `fusermount3`'s, which names the mount point below the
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
//! - A start while another process of the user, the provider of another bot among them, keeps more
//!   descriptors in flight over sockets than the launcher may have open. The kernel then sends none
//!   for the launcher: the start ends at once, and says why.
//! - A mount made on the host between the launcher's check and the jail's start. The rules of
//!   [`tools`] on mounts and layers read `mountinfo` once, before the start: a bind or an overlay
//!   made after that read, at or below a folder the bot writes or a tool's, is not seen.
//! - The access token of a bot that uses the owner's Claude login. The provider holds it in its
//!   environment, and every program the bot runs reads it there through `/proc`. So does any process
//!   of the owner's own user on the host. The bot can put it in a file of its project, in a commit,
//!   in what it says and in what it asks a tool. Claude Code's own scrub
//!   (`CLAUDE_CODE_SUBPROCESS_ENV_SCRUB`) is no help here: it starts a bubblewrap of its own for
//!   each command, the jail forbids new user namespaces, and so every command fails (measured with
//!   2.1.354). Without it Claude Code still leaves the token out of its commands' own environment.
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
//! - No link at a protected path: met, at the start ([`protected`]);
//!   `links_at_protected_paths_stop_the_start`.
//! - Never run git in the bot's git directory outside the sandbox: met by construction (the
//!   launcher runs git in the project only, without `GIT_DIR` and the other redirecting
//!   variables); `restart_runs_nothing_of_the_bot`.
//! - Protect every path the owner's config names: not met. The launcher reads no git config
//!   for it in the MVP and passes the filter the settings' `protect` paths alone: the known gap
//!   above.
//!
//! Of its "What stays open", the part the launcher could act on (config included from the work
//! tree, programs the owner's config names there, drivers a bot-written `.gitattributes`
//! switches on) stays open: the known gap above.
//!
//! # The caller's duties
//!
//! - Write the settings with absolute paths, one `private` folder per bot, mode `0700`, owned by
//!   the user the launcher runs as, apart from every folder the jail shows.
//! - Keep the project, the state, the private folder, the socket folder, each tool file and the
//!   tools' folders off overlay and FUSE filesystems, with no mount below the project and none
//!   at or below the folders the bot writes but the launcher's own mount point: the launcher
//!   refuses such a start, so it does not run in a container whose root is an overlay.
//! - Decide with the owner, before a bot works in a project, whether the owner's git there runs
//!   files from the work tree (the known gap): the launcher neither checks nor warns. Either
//!   let the bot in with the owner's consent, run the owner's git there with hooks and drivers
//!   off, or keep the bot out. Naming such a file in `protect` keeps that file read-only, not
//!   what it runs or reads.
//! - Give the provider's tool servers in the settings' `mcp_servers`, with no credential in one.
//!   What the engine names is dropped, in either channel, and no other form of provider starts:
//!   it speaks JSON lines in and out, or answers `--version`.
//! - Reserve [`input::RESERVED`] of memory for each launcher that runs at once. The launcher
//!   bounds what it takes and reserves nothing itself.
//! - Start one session at a time for a bot: a second one is refused while the first is open (125),
//!   and an engine may keep one open after its turn. Take each refusal out of `<private>/refused`
//!   and tell the owner: past [`refused::KEPT`] the oldest go.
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
//! - Make no link at, above or below a protected path while the launcher runs. The start sees
//!   the links present then; the bot cannot make one (the filter refuses), but one that another
//!   process on the host makes after the start is not seen, and the bot writes through it.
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

/// Says `message` on standard error, or nothing when it takes nothing: the engine may have closed
/// it, and the provider shares it and may have filled it. No run ends otherwise for that.
pub fn say(message: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "foldbots-launch: {message}");
}

pub mod args;
pub mod asks;
pub mod botgit;
pub mod cli;
pub mod handoff;
pub mod inner;
pub mod input;
pub mod mounts;
pub mod open;
pub mod owner;
pub mod protected;
pub mod pump;
pub mod queue;
pub mod refused;
pub mod run;
pub mod settings;
pub mod steps;
pub mod tools;
