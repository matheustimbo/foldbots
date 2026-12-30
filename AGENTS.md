# Rules for agents working in this repository

## Language

Code, comments, commit messages, and docs in this repository are in English.

## Commands

```bash
mise run check      # before a push: cargo fmt --check, cargo clippy -D warnings, unit tests
mise run fetch-t3   # download and verify the pinned stable T3 Code into .cache/t3/
mise run contract   # contract tests against the pinned stable T3 Code, or every binary in T3_BINS
mise run jail       # the sandbox against a hostile probe, with and without the jail
mise run client-contract-gen    # regenerate schema.json, fixtures, and the TypeScript and Dart packages
mise run client-contract-check  # client contract: generator tests, up to date, type checks, round trip
mise run central    # crates/central end to end: the contract's sequences, a client in Node, and a SIGKILL at every step
mise run gitfilter  # mount tests of crates/gitfilter: every known route through a real FUSE mount
mise run launch     # crates/launch end to end: a hostile provider in the jail over the filter's mount
mise run node       # crates/service end to end: two bots at once, each with its jail, filter mount and exit
mise run first-bot-check  # scripts/first-bot.sh with stand-ins: what it refuses, keeps, prints and leaves
mise run first-bot  # docs/first-bot.md rehearsed, setup to clean, with the installed Claude Code and a made-up model (local only)
mise run first-bot-no-wall  # the same for `setup --no-wall`, with one short conversation; also where no jail can start (local only)
mise run unicode-tables  # the fold and masking tables are what crates/gitferry/src/fold/table.py writes (Python 3.14; part of check)
mise run web-check  # web app: token tests, unit and component tests, build with tsc and eslint, no mock in the build
mise run web-capture <abs dir>  # web app: the visual check in headless Chromium, at four widths in the three themes
mise run web-central  # web app and crates/central together: the production build in headless Chromium against the real service
mise run client-dart  # packages/foldbots_client: format, analyzer, tests, and what it does in headless Chromium
mise run client-central  # packages/foldbots_client and crates/central together: the Dart client against the real service
mise run app-check  # Flutter app: format, lints, generated tokens, every test (Flutter as .fvmrc pins it)
mise run app-web    # Flutter app: release web build and its size budget
mise run app-central  # Flutter app and crates/central together: the web build in headless Chromium against the real service, and the React page giving its place to it
mise run app-perf   # Flutter app: start and frames of a long list in Chrome, against its limits (local only)
mise run testflight-check  # what sends the iOS app and the Mac app to TestFlight: its cases on Linux, with stand-ins for GitHub and Apple
mise run foldies    # packages/foldies: install from the lockfile, type check, unit tests, gallery build
mise run foldies-gallery  # the Foldies gallery on 127.0.0.1:5199
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-capture -- <dir>  # screenshots of every state, and reduced motion
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-frames -- <dir>   # frame times with 50 avatars
mise run foldies-flutter  # packages/foldies_flutter: up to date with packages/foldies, format, analyzer, tests
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-flutter-web -- <dir>  # its gallery in Chrome: pixels against the TypeScript faces, frame times against the budget
```

While you work, run the tests of what you change alone: `cargo test -p CRATE NAME`, or `flutter test FILE` in `apps/app`. Before a commit that touches crates, run `cargo fmt --all --check`, and clippy and the tests of each crate it touches (`-p CRATE`). Run `mise run check` once before every push that touches more than the clients, on the commit you push, and again only if that commit changes. Run `mise run contract` before every push that touches `crates/t3-adapter`, `crates/central`, `crates/service`, `crates/launch`, `crates/jail` or `crates/gitfilter`: its bots run confined on the real engine, and its owner talks to one through the central service. It needs what `mise run launch` needs. CI runs the contract suite on every pull request that touches more than the clients and on `main`, against the pinned stable binary only. `scripts/ci-areas.sh` says which jobs a changed path reaches: a path it does not name reaches all, so name a new folder there only when nothing else reads it. So does your local run: the `t3` in PATH is the owner's own, and the suite runs it only when the owner asks for that, with `FOLDBOTS_CONTRACT_INSTALLED=1`. `T3_BINS` names other binaries, as `label=path` with a comma between. Run `mise run client-contract-check` before every push that touches `crates/client-contract` or `packages/`. Run `mise run central` before every push that touches `crates/central` or `crates/client-contract`; it installs its own pinned Node. Run `mise run web-check` before every commit that touches `apps/web`, `design/`, or the pnpm workspace. Run `mise run web-central` before every push that touches `apps/web`, `crates/central` or `crates/client-contract`; it needs Chromium at `/usr/bin/chromium` or at `FOLDBOTS_CHROMIUM`. Run `mise run client-dart` before every commit that touches `packages/foldbots_client`; it needs Chromium as `mise run web-central` does. Run `mise run client-central` before every push that touches `packages/foldbots_client`, `crates/central` or `crates/client-contract`. Run `mise run app-check` before every commit that touches `apps/app`, `design/` or `apps/web/src/i18n`, and `mise run app-web` before every push that does; the first needs Chrome or Chromium, which `FOLDBOTS_CHROMIUM` may name. Run `mise run app-central` before every push that touches `apps/app`, `crates/central`, `crates/client-contract` or `packages/foldbots_client`; it needs the pinned Flutter and Chromium as those do. `docs/flutter-app.md` says how the app is made and how to add a screen. Run `mise run testflight-check` before every commit that touches `scripts/testflight-*`, `scripts/ci-areas*`, `.github/workflows` `apps/app/ios/Runner/Info.plist` or `apps/app/macos/Runner/{Info.plist,Release.entitlements}`. The iOS app and the Mac app for TestFlight are built by CI alone, on a Mac of GitHub, for a pull request that touches them (`.github/workflows/apple.yml`). A new package that the app is built from gets a line in `scripts/ci-areas.sh`. Run `apps/app/tool/mac_follow_check.sh` before every commit that touches `apps/app/tool/mac_follow*` (it is part of `mise run app-check`), and `apps/app/tool/mac_trial_check.sh` on a Mac before every push that touches `mac_trial*`, `iphone_trial.sh` or `apple.sh` there. For a pull request CI runs both on a Mac (`.github/workflows/apple.yml`). So it does `apps/app/tool/pictures_check.sh`, which runs `apps/app/Pictures.swift` on photos that say where they were taken: run it on a Mac when you have one. Run `mise run foldies` before every commit that touches `packages/foldies`. Run `mise run foldies-flutter` before every commit that touches `packages/foldies_flutter` or `packages/foldies`: the second is what the first is held to. Run `mise run gitfilter` before every commit that touches `crates/gitfilter`. It needs `/dev/fuse`, a set-user-ID `fusermount3` 3.15 or newer, and unprivileged user namespaces unless `FOLDBOTS_GITFILTER_CASEFOLD` names a folder on a casefold filesystem, and fails with the fix when one is missing. Run `mise run jail` before every push that touches `crates/jail`; it needs bubblewrap and unprivileged user namespaces, and fails with the reason when the host has neither. Run `mise run launch` before every push that touches `crates/launch`, `crates/jail` or `crates/gitfilter`; it needs everything `mise run gitfilter` and `mise run jail` need. Run `mise run node` before every push that touches `crates/service`, `crates/launch`, `crates/jail`, `crates/gitfilter`, `crates/node` or `crates/broker`; it needs what `mise run launch` needs. `mise run node real_provider` with `FOLDBOTS_NODE_PROVIDER` naming a provider binary runs one real turn in each bot against the lab upstream, one bot on a made-up Claude login and the other on the lab's key, with no credential; it is local only. Run `mise run first-bot-check` before every commit that touches `scripts/first-bot*`; it needs what `mise run launch` needs, and curl, and takes one to two minutes. Name cases to run those alone: `scripts/first-bot-check.sh CASE...`. The cases of the updater are in `scripts/first-bot-updater-cases.sh`. CI runs it too, in the job of `mise run node`. Run `mise run first-bot` before every push that touches `scripts/first-bot*`, `docs/first-bot.md`, `apps/web/scripts/first-bot.mjs` or `apps/app/tool`: the page of the owner's test is the Flutter app, built by `apps/app/tool/web.sh`. Run `mise run first-bot-no-wall` before every push that touches `scripts/first-bot*`, `crates/launch/src/open.rs`, `crates/launch/src/steps.rs` or `crates/bot-tools`; it needs no jail. `mise run first-bot` copies the Claude Code that `claude` on PATH leads to and runs the copy in the jail against a made-up model, with a made-up login, and it fails when Claude Code or Chromium is missing. It is local only: CI has no Claude Code. What `docs/first-bot.md` tells the owner to type is what `apps/web/scripts/first-bot.mjs` types and `scripts/first-bot-model.mjs` answers, so change the three together.

The heavy suites (`check`'s tests, `contract`, `central`, `launch`, `node` and `first-bot-check`) take turns on a computer that several checkouts share: `scripts/turn.sh` lets one go for each 16 processors, never two runs of one suite, and says who has the turn. Do not wrap them in a lock of your own. A wait counts against your command's time limit, so run them in the background. Named tests take no turn. `FOLDBOTS_SUITES_AT_ONCE` sets another number, and 0 turns it off.

`mise run check` fails inside an unprivileged user namespace (a rootless container or a toolbox), because the ownership rules read the host's root as another user there.

`mise run contract` tests the T3 Code API. The client contract is a different thing: the wire between this project's service and its clients. Its rules are in `crates/client-contract/README.md`. Never edit generated files or recorded fixtures by hand.

## Safety of the test lab

Contract tests start real T3 Code servers. These rules have no exception.

- Use temporary profiles only. Every server gets its own `HOME`, `TMPDIR`, and `T3CODE_HOME` inside a fresh temporary directory.
- Bind to `127.0.0.1` on a free port. Never connect to port 3773 or to any T3 Code server the test did not start.
- Never read or write `~/.t3`, `~/.claude`, or any other real profile.
- Kill the whole process group of every server you start, even when a test panics. The installed `t3` command runs from an AppImage and leaves a FUSE mount and two helper processes behind when killed. Unmount and stop them.
- A test run leaves no process, no temporary directory, and no mount behind. The suite checks it.
- Never print a session token, a ticket, or any credential. Types that hold one have a redacted `Debug`.

## Risky paths

Changes under these paths need a full independent review before push. The list grows as the crates appear.

- Confinement launchers and anything that builds a sandbox command line
- `crates/jail`: the bubblewrap jail that confines a bot's provider process, its entry, and the hostile probe that tests it
- `crates/gitfilter`: the FUSE filter that gives a bot its own git directory and keeps it from making the host's git run a program
- `crates/claude-login`: reads the owner's own Claude Code login, whose access token some bots get
- `crates/central`: the service that holds the owner's space; the credential of each device, asked for at the door, keeps others out, with its bind to loopback, the two kinds of name it answers to (this computer's own, and the one outside address), what it refuses from Tailscale's proxy, and the one origin it takes by each (its own page's) beside it. Its settings and steps for the owner are in `docs/install.md`
- `crates/t3-adapter/src/central`: the engine of `foldbots-server`; every word the owner writes goes through it to a bot, and only the check of the bot's own instance keeps it from a provider that is not confined. Every approval goes through it too, and only its sorting by the tool's own item keeps a claim from being shown as a command
- `crates/t3-adapter/src/gate.rs` and `src/gate`: the one way of the central service, which faces the network, to the engine. The node service holds the only session, and what is not on the closed list in `gate/list.rs` is refused. It holds against a central service that is made to send wrong requests, and not against code that runs in it: that service is not confined, and can read the file of the session. A line added to the list is something whoever makes it send requests can do. `gate/room.rs` bounds what they can use up of the node
- `crates/service`: the node service that runs every bot's exit, the broker and the launcher settings, and keeps bots apart from each other
- The broker: policy checks, identity, single-use grants
- `crates/bot-tools`: reads the messages of every bot, for the broker those of a bot with a wall, and says what a tool call takes
- The coordinator: leases, fences, the effect ledger
- `scripts/first-bot.sh`, `scripts/first-bot-update.sh` and `scripts/first-bot-updater.sh`: `update` fetches code, builds it and runs it as the owner. It goes only forward on one branch of one address, its build has none of the owner's environment, and the new programs never open the old data. The updater does the same when a file asks for it, which the service that faces the network writes: nothing of that file gets into a command. `docs/update-files.md` is a promise between the two. `version-make` and `version-start`, with their exit statuses, are a promise between versions: the script of one calls that of another
- `.github/workflows/testflight.yml`, `.github/workflows/apple-build.yml`, `scripts/testflight-*` and `apps/app/tool/store_build.sh`: they sign the iOS app and the Mac app and send them to the owner's devices. The repository is public. The secrets are in the environment `testflight`, for `main` alone, and only the jobs `send` and `send-mac` have them, which run no code of a dependency. No log names the owner's Apple team, certificate or key. `docs/testflight.md` says why each is as it is
- `apps/app/tool/mac_follow.sh`, with `mac_trial.sh` and `apple.sh` beside it: on the owner's Mac it fetches `main`, builds it and runs it as the owner, with nobody looking. Only a commit of `main` of the one address whose CI passed is built, and nothing that the network says gets into a command unchecked
- Authentication and credential handling

## Tests

- Write the failing test first.
- Assert what a caller can observe. A contract test asserts what T3 Code answers, not how the adapter is built.
- Never skip a test silently. A test that cannot run fails with the reason and the command that fixes it.

## Scope

- Everything that speaks to the engine lives in `crates/t3-adapter`. The rest depends on the engine port (`broker::Engine`, `broker::Provision`). Client-facing code never names the engine.
- This project never modifies T3 Code. It configures provider instances and talks to the public orchestration API.
- T3 Code's API is at 0.1.x and changes. Parse T3 Code's answers at the adapter boundary. Tolerate unknown fields. Fail loudly on a missing field the code needs.
