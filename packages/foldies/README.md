# @foldbots/foldies

The Foldies are FoldBots' bot avatars: a body shape with a folded corner that turns to show what the bot is doing. This package draws them in React and moves them as the approved motion study defines.

## Use

```tsx
import { Foldie, parseLook } from '@foldbots/foldies';

const look = parseLook(stored); // validate what comes from storage or the wire
if (look.ok) <Foldie look={look.look} state="working" name="Bento" size={48} />;
```

- `@foldbots/foldies/description` holds the description alone: `parseLook`, `lookFromJson`, `lookToJson`, the closed sets, the state keys and `stateOrFallback`. It pulls in no engine, scheduler, painter or React: a consumer's bundle of all of it is 2.7 kB minified, 1.3 kB gzipped (`node check/weigh.mjs`, which `pnpm run check` runs and which fails if the entry pulls in one of them). The package declares no side effects and does no work at import time.
- `look` is a `FoldieLook`: `shape`, `paint`, `eyes`, `mouth`, `cheek` and `temperament`, each from a closed set (`lookParts`), plus `version: 1`. `parseLook` refuses unknown fields and values and reads each field once; `lookFromJson` refuses input over 1024 bytes; `lookToJson` writes it with a stable key order. 7 × 10 × 4 × 4 × 5 × 4 = 22,400 combinations.
- `state` is one of `stateKeys`: `idle`, `thinking`, `working`, `writing`, `awaitingApproval`, `asking`, `done`, `paused`, `error`, `rateLimited`. The fold's colour and sign keep each state readable without motion. At `smallSigns` (32 px) and below, the ring, dots and lines draw heavier (two lines instead of three) so thinking, working and writing stay apart on a 1x screen. An unknown state draws as `fallbackState` (`idle`).
- `modifiers` holds conditions while they last: `typing`, `drowsy`, `asleep`, `forgotten`, `longTask`, `asksForHelp`, `contextFull` and the rest of `modifierKeys`.
- A ref gives `react(reaction)` for one-off reactions (`reactionKeys`), `lookAt(point, ms)` and `scroll(amount, direction)`.
- `gestures="full"` (default above 64 px) handles tap, quick taps into dizziness, long press petting, stroking and drag. `"tap"` (default at list sizes) keeps the page scrollable.
- `attention="pointer"` follows the pointer nearby; `"hover"` (default at list sizes) only while the row is hovered, which the caller passes in `hovered`.
- The avatar is an image named "name, state" for assistive technology. `decorative` hides it when the name is already next to it.
- `FoldieStill` draws a face that never moves: the state's still frame, painted once. It keeps no engine, joins no animation loop and takes no reactions or gestures, so a long list (a conversation log) costs only its markup. Each state's still frame is computed once per temperament and size class and shared.
- `FoldieStack` draws the channel activity strip: 24 px faces that overlap by 7, up to seven, then `+N`.
- `composerEdit`, `isThanks`, `isLongPaste`, `mentionedNames` and `boredom` turn what the owner types and how long they are away into reactions and modifiers. The app decides when to call them.
- Every user-facing string is in `src/strings.pt-BR.ts`. Pass `strings` to translate.

## Motion and performance

`data/motion.json` is the motion study as data: curves, springs, every channel with its unit and range, every state's pose and cycle, every reaction and modifier, and the four temperaments. `data/geometry.json` holds the shapes and colours and `data/look.json` the look's closed sets. Each has a JSON Schema beside it. TypeScript reads them through `src/generated/`, which `pnpm run data` writes and `pnpm run check` keeps in step. `FoldieEngine` sums them per channel and is pure, so the unit tests drive it with a hand-made clock. `data/fixtures.json` records its frames for 114 scripted cases (`pnpm run fixtures` writes it, `pnpm run check` fails when it is stale); [docs/second-implementation.md](docs/second-implementation.md) explains how another implementation replays them, and within what tolerance. One shared animation loop paints every avatar: it reads layout for all of them before any writes, writes only attributes that changed, skips avatars at rest, and stops for avatars off screen and while the tab is hidden. Under `prefers-reduced-motion`, or with `reducedMotion`, each state holds its still frame and only reactions with a still pose show.

## Commands

From the repository root:

```bash
mise run foldies           # install from the lockfile, type check, unit tests, gallery build
mise run foldies-gallery   # the gallery on 127.0.0.1:5199
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-capture -- <dir>  # screenshots of every state
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-frames -- <dir>   # frame times with 50 avatars
```
