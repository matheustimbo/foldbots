# @foldbots/foldies

The Foldies are FoldBots' bot avatars: a paper body with one folded corner. How far the corner is folded, its colour, and the eyes show what the bot is doing. This package draws them in React and moves them.

## Use

```tsx
import { Foldie, parseLook } from '@foldbots/foldies';

const look = parseLook(stored); // validate what comes from storage or the wire
if (look.ok) <Foldie look={look.look} state="working" name="Bento" size={48} />;
```

- `@foldbots/foldies/description` holds the description alone: `parseLook`, `lookFromJson`, `lookToJson`, the closed sets, the state keys and `stateOrFallback`. It pulls in no engine, scheduler, painter or React: a consumer's bundle of all of it is 3.6 kB minified, 1.6 kB gzipped (`node check/weigh.mjs`, which `pnpm run check` runs and which fails if the entry pulls in one of them). The package declares no side effects and does no work at import time.
- `look` is a `FoldieLook`: `shape`, `paint`, `eyes`, `mouth`, `cheek` and `temperament`, each from a closed set (`lookParts`), plus `version: 2`. `cheek` holds the one extra a face can wear. `parseLook` refuses unknown fields and values, reads each field once, and also reads version 1 (see [Looks of version 1](#looks-of-version-1)); `lookFromJson` refuses input over 1024 bytes; `lookToJson` writes it with a stable key order. 8 × 10 × 6 × 6 × 6 × 4 = 69,120 combinations.
- `state` is one of `stateKeys`: `idle`, `thinking`, `working`, `writing`, `awaitingApproval`, `asking`, `done`, `paused`, `error`, `rateLimited`. The fold and the eyes keep the state readable without motion (see [States](#states)). At 32 px and below a face has no mouth. An unknown state draws as `fallbackState` (`idle`).
- `modifiers` holds conditions while they last: `typing`, `drowsy`, `asleep`, `forgotten`, `longTask`, `asksForHelp`, `contextFull` and the rest of `modifierKeys`.
- A ref gives `react(reaction)` for one-off reactions (`reactionKeys`), `lookAt(point, ms)` and `scroll(amount, direction)`.
- `gestures="full"` (default above 64 px) handles tap, quick taps into dizziness, long press petting, stroking and drag. `"tap"` (default at list sizes) keeps the page scrollable.
- `attention="pointer"` follows the pointer nearby; `"hover"` (default at list sizes) only while the row is hovered, which the caller passes in `hovered`.
- The avatar is an image named "name, state" for assistive technology. `decorative` hides it when the name is already next to it.
- `FoldieStill` draws a face that never moves: the state's still frame, painted once. It keeps no engine, joins no animation loop and takes no reactions or gestures, so a long list (a conversation log) costs only its markup. Each state's still frame is computed once per temperament and size class and shared.
- `FoldieStack` draws the channel activity strip: 24 px faces that overlap by 7, up to seven, then `+N` in the text colour and font around it.
- `composerEdit`, `isThanks`, `isLongPaste`, `mentionedNames` and `boredom` turn what the owner types and how long they are away into reactions and modifiers. The app decides when to call them.
- Every user-facing string is in `src/strings.pt-BR.ts`. Pass `strings` to translate.

## The look

| Part | Values |
|---|---|
| `shape` | `sheet`, `pebble`, `arch`, `tent`, `kite`, `ears`, `drop`, `loaf` |
| `paint` | `iris`, `peach`, `mint`, `sky`, `leaf`, `sun`, `pitanga`, `sand`, `grape`, `ice` |
| `eyes` | `round`, `oval`, `line`, `moon`, `block`, `wide` |
| `mouth` | `none`, `straight`, `smile`, `smirk`, `dot`, `frown` |
| `cheek` | `plain`, `glasses`, `brows`, `crease`, `band`, `spot` |
| `temperament` | `calm`, `shy`, `lively`, `curious` |

Each shape places the face and spaces the eyes in its own way. The fold is computed, not drawn: `src/outline.ts` cuts the body along a line and mirrors what it cut off, so any opening of any shape is a true fold. It folds the lower right corner, and the bottom tip on `kite`.

### Looks of version 1

Version 1 had other shapes, eyes, mouths and cheek marks. `parseLook` holds such a look to version 1's own sets, refuses what it refused before, and returns the version 2 look it draws as now. `upgradeLook` does the same for parts that are already typed. The table is [`data/look-v1.json`](data/look-v1.json) and nothing else decides it. **It is a suggestion the owner may revise**: edit the file and run `pnpm run data`.

| Part | Version 1 → version 2 |
|---|---|
| `shape` | `sprout` → `drop`, `cat` → `ears`, `wave` → `arch`, `flame` → `kite`, `clover` → `pebble`, `bolt` → `tent`, `curl` → `sheet` |
| `eyes` | `sparkle` → `round`, `moon` → `moon`, `star` → `round`, `seed` → `oval` |
| `mouth` | `smile` → `smile`, `double` → `smile`, `dot` → `dot`, `none` → `none` |
| `cheek` | `dashes` → `plain`, `freckles` → `spot`, `spot` → `spot`, `heart` → `plain`, `plain` → `plain` |
| `paint`, `temperament` | the same names; every paint has a new value, and `grape` is now a slate grey |

`loaf` is new: no version 1 shape becomes it.

## States

The opening is the fold's depth in units of the 100-unit drawing box. `drop`, `pebble` and `loaf` fold 0.86 of it and `kite` 1.05.

| State | Opening | Fold colour | Face at rest |
|---|---|---|---|
| `idle` | 13 | the bot's, lighter | open eyes |
| `thinking` | 13 | the bot's, lighter | looks up and aside, body leaning |
| `working`, `writing` | 17 | the bot's, lighter | looks down at the fold; `writing` also moves the mouth |
| `awaitingApproval`, `asking` | 21 | lime | bigger eyes, on tiptoe; a small jump every 4.6 s |
| `done` | 17 | green | happy eyes |
| `error` | 18 | red | drooping eyes, straight mouth |
| `rateLimited` | 8 | the bot's, lighter | half-closed eyes |
| `paused` | 8 | grey, on a grey body | closed eyes |

`awaitingApproval` and `asking` draw the same; the avatar's label, and the text beside it, tell them apart. `calm` waits longer between jumps and `lively` less, as with every cycle.

## Motion and performance

`data/motion.json` holds the motion: curves, springs, every channel with its unit and range, every state's pose and cycle, every reaction and modifier, and the four temperaments. `data/geometry.json` holds the shapes and colours, `data/look.json` the look's closed sets and `data/look-v1.json` the table from version 1. Each has a JSON Schema beside it. TypeScript reads them through `src/generated/`, which `pnpm run data` writes and `pnpm run check` keeps in step. `FoldieEngine` sums them per channel and is pure, so the unit tests drive it with a hand-made clock. `data/fixtures.json` records its frames for 113 scripted cases (`pnpm run fixtures` writes it, `pnpm run check` fails when it is stale); [docs/second-implementation.md](docs/second-implementation.md) explains how another implementation replays them, and within what tolerance. One shared animation loop paints every avatar: it reads layout for all of them before any writes, writes only attributes that changed, skips avatars at rest, and stops for avatars off screen and while the tab is hidden. Under `prefers-reduced-motion`, or with `reducedMotion`, each state holds its still frame and only reactions with a still pose show.

## The gallery

It shows every shape in every state and every part, at 42 and 104 px, on the dark, blue or light theme (`?theme=`), moving or still (`?reduced`), and the sizes the app uses. `?only=catalogue` shows the three themes on one page.

## Commands

From the repository root:

```bash
mise run foldies           # install from the lockfile, type check, unit tests, gallery build
mise run foldies-gallery   # the gallery on 127.0.0.1:5199
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-capture -- <dir>  # screenshots of every state
FOLDIES_CHROMIUM=/usr/bin/chromium mise run foldies-frames -- <dir>   # frame times with 50 avatars
```
