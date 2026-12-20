# T3 Code compatibility

The contract suite (`mise run contract`) passes against these versions. CI runs it against the
stable release on every pull request and push to `main` (the `adapter-contract` job). The nightly
row is checked only by a local run, with the AppImage installed as `t3`.

| Version | Build | Database migration | Orchestration protocol |
|---|---|---|---|
| 0.1.17 | stable release, Linux x64 tarball | 164 | 2 |
| 0.1.16-nightly.20261208.5927 | nightly desktop AppImage, run through its `t3` wrapper | 133 | 2 |

## Differences

No field the adapter reads differs between these versions, so the adapter needs no
per-version code.

Differences seen in answers the adapter does not read:

| Where | 0.1.17 | 0.1.16-nightly.20261208.5927 |
|---|---|---|
| `server.getSettings` keys | has `autoUpdateProviders`, `backgroundCompactionEnabled`, `codexMcpToolApprovals`, `defaultSidebarRowLayout`, `defaultSidebarRowLayoutSetAt`, `disabledAgentMcpServers`, `dismissedMcpSignIns` | has `linkedEnvironmentsEnabled` |
| Message `nodeId` | `node:run:<random>` | `node:run:<encoded run id>:root` |
| Stream event `id` | `event:<uuid v7>` | `event:thread:<thread id>:command:<command id>:<uuid>` |

## Behavior both versions share

- A message sent with `t3 thread send` is stored with `createdBy: "agent"` and
  `creationSource: "mcp"`, and it starts a run. The CLI has no deferred mode.
- An attachment's id changes when the message is stored: the upload id starts with `pending-`.
- The server writes a stream's next chunk only after the client acks the one before (a latch per
  chunk in the RpcServer bundled with 0.1.17). A client that stops acking pauses the stream, and
  nothing is lost when it acks again.
- `{"_tag":"Interrupt","requestId":"<id>"}` ends a stream: the server answers an `Exit` for that
  id, sends no `Defect`, and the socket stays open.
- The server sends `{"_tag":"Defect","defect":…}` when it cannot handle a frame the client sent
  (read in the bundled RpcServer, not triggered by the suite).
- `freshContext` on `message.dispatch` is stored on the run the message prepares
  (`runs[].freshContext`, matched by `runs[].userMessageId`), not on the message.
- `thread.settle` sets the thread's `settledAt`.
- A token the server never issued is refused by the ticket endpoint with 401 or 403.
- `server.getConfig` lists every provider with `installed` and `status` (`ready`, `warning`,
  `error`, `disabled`). With no provider CLI in reach, `codex` and `claudeAgent` are `error` and
  the others `disabled`, all with `installed: false`.
- An unknown RPC tag fails with a `Die` cause, `Unknown request tag: <tag>`. The socket stays open.
- A read-only session's mutation fails with `EnvironmentAuthorizationError`, naming the missing
  `orchestration:operate` scope.
- `thread.settle` is refused while the thread has a run that has not ended. `thread.stop` first.
- At startup the server reads `PATH` from a login shell (`$SHELL -ilc <command>`) and starts the
  Codex app server it finds there. When `$SHELL` gives no `PATH`, it tries the user's shell from
  `/etc/passwd`, then `/bin/bash`, which read the real profile. When none gives a `PATH`, it adds
  `/home/linuxbrew/.linuxbrew/bin`, `/usr/local/bin`, and `$HOME/.local/bin` where they exist
  (`hydratePosixPath` in 0.1.17).
- The contract lab gives the server a `SHELL` stand-in that runs its last argument and reads no
  profile, and a `PATH` with no provider CLI. That can fail open, and closing it needs a mount
  namespace: inside `bwrap` the AppImage cannot mount itself, because the setuid `fusermount3`
  does not work in a user namespace. So the lab detects instead. After each start it reads
  `server.getConfig` until every provider has settled and fails on any `installed: true`, and a
  watcher fails the test on any lab process whose executable is not T3 Code's own, a shell, or
  one of the lab's tools. The guard has its own contract tests with `codex` stand-ins. A
  `codex` that answers and exits at once can run between two looks of the watcher, and T3 Code
  then reports it `installed: true` with `status: "error"`, which the status check catches.
- A pending request needs a provider that asks. The lab's scripted provider is a shell script,
  `tests/support/scripted_codex.sh`, that the lab writes into its own directory and sets as the
  `binaryPath` of one Codex provider instance, `codex_lab`. It speaks the Codex app server's
  JSON-RPC on stdin and stdout, calls no model, and opens no connection. Both versions accept it
  when it reports version `0.179.0` (0.130.0 is reported `broken`, recommended `>=0.159.0`). The
  guard allows that one instance to be `installed: true` and no other, and the script uses only
  the shell and the lab's tools, so the process watch still fails on anything else it would start.
  `the_lab_sees_a_scripted_provider_that_runs_another_program` and
  `a_scripted_lab_still_sees_a_provider_t3_code_finds_on_its_own` show the guard still fires.
- T3 Code sends the Codex app server a bearer token for its own MCP server in `thread/start`. The
  scripted provider writes what it reads to a file in the lab, which the lab removes; tests never
  print those lines.
- The installed `t3` wrapper, written by the desktop app, exports
  `T3CODE_CLI_PATH=<real home>/.t3/bin/t3` whatever the environment says, so a lab server started
  through it carries that path. A reviewer read that the server only checks the path's metadata;
  the suite does not check it.
- The nightly's `t3` wrapper mounts the AppImage under `$TMPDIR/.mount_T3-Cod*` with two
  `--appimage-mount` helpers in their own session. After SIGKILL the mount and the helpers stay;
  `fusermount3 -uz` and SIGHUP to the helpers remove them.
