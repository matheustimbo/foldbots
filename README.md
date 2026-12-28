# FoldBots

Always-on bots that work through your own [T3 Code](https://github.com/pingdotgg/t3code) servers.

The project is at an early stage. What can be tried is one bot on your own computer, for a test: [docs/first-bot.md](docs/first-bot.md) takes you from setup to a conversation and back to nothing. What the bot asks reaches you in the app, and you answer it there.

## What it will be

- **Bots with an identity.** Each bot has a name, a persona, and a policy that says what it can reach.
- **Channels.** A conversation with one or more bots that never ends, even when the model's context does.
- **Routines and triggers.** Work that starts on a schedule or on a signal, without anyone asking.
- **Clients for web, desktop, and mobile**, with push notifications.

T3 Code runs the agents and keeps the original conversations. This project does not modify T3 Code. It adds a local service beside it.

## Design rules

- A bot's provider process runs inside an operating-system confinement. A rule in a prompt is not a guarantee.
- A bot reaches T3 Code, the model, and outside systems only through a local broker that checks every call against the bot's policy.
- A task survives the death of the machine that ran it, with one owner at a time and no duplicated outside effect.

## Layout

| Path | What it holds |
|---|---|
| `crates/t3-adapter` | Client for the T3 Code orchestration API, with contract tests against real T3 Code binaries. It holds the two programs that name T3 Code: `foldbots-node`, the node service, and `foldbots-server`, the central service whose bots answer through T3 Code |
| `crates/jail` | The sandbox on Linux: bubblewrap's command line for a bot's provider, the entry program inside it, and a hostile probe that tests both |
| `crates/bot-tools` | What the broker and the launcher share of a bot's tools: the one that tells the steps of its work, and the messages |
| `crates/broker` | The broker: checks each tool call a bot makes against the node's policy before the engine sees it |
| `crates/client-contract` | The wire contract between the service and its clients, in Rust. See its [README](crates/client-contract/README.md) |
| `crates/central` | `foldbots-central`, the service that owns the state of the owner's spaces in a SQLite file and serves the client contract over a WebSocket on loopback, with the engine behind a port and a lab engine for tests. The owner declares the bots in its configuration file, and another program can run it as a library with an engine of its own. Its crate docs list its choices, its limits, and what it does not do yet; it serves the owner's devices alone, each let in by a link and known by its credential. **Copy the store's folder before an update**: a build that opened a store may move it up, and the build before then refuses it |
| `crates/private-socket` | Binds one Unix socket that only its owner can reach, in a directory no other user can redirect. The node service's exits and its socket for the app, and the central service's control socket use it |
| `crates/node-protocol` | What the service of the app asks the node about the bots made in it, and what the node answers, one line of JSON each over a private Unix socket. Its crate docs are the protocol |
| `packages/client-contract-ts` | TypeScript types for the client contract, generated from the Rust types |
| `packages/client-contract-dart` | Dart types for the client contract, generated from the Rust types |
| `crates/gitfilter` | `foldbots-gitfilter`, a FUSE filter over a bot's project that gives the bot its own git directory and refuses the writes it knows can make the host's git run a program; its crate docs say what stays open (owner config that runs code from the work tree) |
| `crates/claude-login` | Reads the login of the Claude Code installed on this computer, on Linux, for a bot whose owner chose `claude-login-in-jail`: the access token and when it expires, never the refresh token, and it never writes the file. Such a bot can read that token and send it out in anything it writes |
| `crates/launch` | `foldbots-launch`, which starts a bot's provider in the jail over the git filter's view, in a mount namespace of its own, and keeps the paths its settings name in `protect` read-only to the bot. Known gap in the MVP: a bot can edit the project's work tree, so if the owner's git is configured to run a file from it (a hooks folder inside the project, an alias, a filter), the owner's own git command runs what the bot wrote, and the launcher does not detect or warn about it. The planned unit is the git config list, after the MVP. Its crate docs list what it guarantees, what it does not, and the caller's duties |

## Development

The toolchain is pinned in `mise.toml` and `rust-toolchain.toml`.

```bash
mise install        # Rust
mise run check      # format, lint, unit tests
mise run fetch-t3   # download the pinned stable T3 Code into .cache/
mise run contract   # contract tests against real T3 Code servers
mise run jail       # the sandbox against a hostile probe (needs bubblewrap and user namespaces)
mise run client-contract-gen    # regenerate the client contract's schema and TypeScript and Dart packages
mise run client-contract-check  # client contract checks in TypeScript and Dart
mise run central    # the central service end to end: recorded sequences, a client in Node, and a SIGKILL at every step
mise run gitfilter  # mount tests of the git filter (Linux, needs FUSE)
mise run launch     # the launcher end to end: the jail over the filter's view (needs bubblewrap, user namespaces and FUSE)
mise run first-bot-check  # scripts/first-bot.sh by itself, with stand-ins, in one to two minutes
mise run first-bot        # the rehearsal of docs/first-bot.md with your installed Claude Code and a made-up model (local only)
```

The two `client-contract-*` tasks install their own pinned Node, Dart, and TypeScript the first time they run, `central` and `first-bot-check` their Node, and `first-bot` its Node and pnpm. The other tasks need Rust alone.

Contract tests start disposable T3 Code servers on loopback, with temporary profiles. They never read or change your own T3 Code profile. CI runs them against the pinned stable T3 Code on every pull request.

## License

[AGPL-3.0-only](LICENSE).
