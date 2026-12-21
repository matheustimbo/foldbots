# FoldBots web app

The owner's web client: React 19, TypeScript, Vite. It shows what the service says and sends the
owner's commands. Every rule lives in the service.

```bash
mise run web-check      # token tests, unit and component tests, build with tsc and eslint, bundle check
pnpm --filter @foldbots/web dev   # on the in-memory mock service; add ?scenario=ordinary for the ordinary return
mise run web-capture /abs/out/dir # the visual check in headless Chromium (default /usr/bin/chromium)
```

| Path | What it holds |
|---|---|
| `src/core/` | The client core, free of React: `transport.ts` (the transport interface), `client.ts` (connect, re-read then follow, outbox with command ids), `state.ts` (pure state changes) |
| `src/core/gaps.ts` | What the screens need and the client contract lacks. Each type moves into `crates/client-contract` and leaves this file |
| `src/ui/` | The screens. `Avatar.tsx` is a placeholder for `packages/foldies`, with the same box and props |
| `src/i18n/` | Every string, in one catalogue per language |
| `src/theme/tokens.css` | Generated from `design/tokens.json` by `design/tokens2css.mjs`. Do not edit |
| `mock/` | The in-memory service and its scenario. Tests and `--mode mock` only: production builds never include it, and `scripts/check-bundle.mjs` proves it |

A production build has no transport yet: it shows that it cannot reach the service and keeps
retrying.
