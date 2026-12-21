# FoldBots web app

The owner's web client: React 19, TypeScript, Vite. It shows what the service says and sends the
owner's commands. Every rule lives in the service.

```bash
mise run web-check      # token tests, unit and component tests, build with tsc and eslint, bundle check
pnpm --filter @foldbots/web dev   # on the in-memory mock service (query below)
mise run web-capture /abs/out/dir # the visual check in headless Chromium (default /usr/bin/chromium)
```

| Path | What it holds |
|---|---|
| `src/core/` | The client core, free of React: `transport.ts` (the transport interface, which tells a refused command from a lost connection), `client.ts` (connect, re-read then follow, a bounded re-read when an event refers to what the state lacks, outbox with command ids), `state.ts` (pure state changes, ordered by `seq`) |
| `src/core/gaps.ts` | What the screens need and the client contract lacks. Each type moves into `crates/client-contract` and leaves this file |
| `src/ui/` | The screens. A bot's face is a Foldie from `packages/foldies`: `face.ts` holds its look (derived from the bot's id until the contract carries one) and the state each activity shows, `reactions.ts` what its faces react to. `text.tsx` holds what makes chosen text safe to show: cleaned names, bidi isolation, wrapping |
| `src/i18n/` | Every string, in one catalogue per language |
| `src/theme/tokens.css` | Generated from `design/tokens.json` by `design/tokens2css.mjs`. Do not edit |
| `mock/` | The in-memory service and its scenarios. Tests and `--mode mock` only: a production build fails when a module of it ships (`vite.config.ts`), and `scripts/check-bundle.mjs` fails on any of its strings in the build |

On the mock, `?scenario=ordinary` shows the ordinary return, `?scenario=hostile` bots that choose
hostile text (an unbroken run, a very long request, a bidi override, invisible characters in
names), and `?refuse=<reason>` makes the service refuse the first command (`busy`, `invalid`, ...).

A bot's name shows with its control and invisible characters (bidi overrides and isolates, zero
widths, separators) replaced by a space, then trimmed, so it cannot reorder the app's sentence or
pass for another name by an invisible difference. An emoji keeps its joiners. A name with nothing
visible left shows as "Bot sem nome". A message keeps its text as sent, isolated in its own
direction.

A production build has no transport yet: it shows that it cannot reach the service and keeps
retrying.
