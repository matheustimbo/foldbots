# T3 Code compatibility

The contract suite (`mise run contract`) passes against these versions.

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
- A stream stops after a few unacked chunks (8 on 0.1.17).
- An unknown RPC tag fails with a `Die` cause, `Unknown request tag: <tag>`. The socket stays open.
- A read-only session's mutation fails with `EnvironmentAuthorizationError`, naming the missing
  `orchestration:operate` scope.
- `thread.settle` is refused while the thread has a run that has not ended. `thread.stop` first.
- At startup the server reads `PATH` from a login shell (`$SHELL -ilc`) and starts the Codex app
  server it finds there. The contract lab gives it a `SHELL` that reads no profile and a `PATH`
  with no provider CLI, so no provider process starts.
- The nightly's `t3` wrapper mounts the AppImage under `$TMPDIR/.mount_T3-Cod*` with two
  `--appimage-mount` helpers in their own session. After SIGKILL the mount and the helpers stay;
  `fusermount3 -uz` and SIGHUP to the helpers remove them.
