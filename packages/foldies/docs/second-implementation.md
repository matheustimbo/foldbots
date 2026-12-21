# Writing a second Foldies implementation

This page is for whoever ports the Foldies to another language. The motion and the shapes live in language-neutral JSON. The engine's behaviour is pinned by recorded frames. Port the engine to match the frames, then draw with the geometry. The TypeScript in `src/` is the reference when this page is not enough.

## Files

| File | What it holds |
|---|---|
| `data/motion.json` | Curves, springs, every numeric channel (`unit`, `min`, `max`, `about`), eye shapes, the states (pose, eyes, mouth, fold, cycle, entry), reactions, modifiers, the four temperaments, blink, flip, `smallAmp` and `limits`. |
| `data/geometry.json` | The 100 × 100 drawing box: colours, outlines, eyes, mouths, cheeks, fold path and colours, the signs and their small variants, effects. |
| `data/look.json` | The look's closed sets, its version and the stored look's byte cap. |
| `data/fixtures.json` | Scripted input and the engine's recorded frames: 114 cases. |
| `data/*.schema.json` | One JSON Schema (draft 2020-12) per file. Validate against them and generate your typed views from them, as `tools/data.mjs` does here. |

`pnpm run check` fails when a data file breaks its schema, when a generated module is stale, or when `data/fixtures.json` is not what the engine gives now.

## Units

Times are in ms. Spring and blend steps take `dt` in seconds. Lengths are box units (the drawing box is 100 wide), so 1 unit is 0.24 px at 24 px and 2 px at 200 px. Angles are degrees. `motion.json` `units` names every unit and `channels` gives each channel's unit and range. `gazeX` and `gazeY` run from −1 to 1. Scale channels are added to a scale of 1.

## One tick

`tick(now, dt, {reduced, target})` starts every channel at 0 and adds, in this order. The order matters: later steps read what earlier ones wrote.

1. **Modifier weights.** A weight moves toward 1 while the modifier is on and toward 0 while it is off, by `dt × 1000 / max(1, span)`, where span is `enter` or `leave`, clamped to [0, 1]. Under reduced motion the weight is 1 or 0 at once. A modifier that is off at weight 0 is dropped. A modifier above weight 0.5 sets the eyes, a fixed gaze, `silencesStateCycle` and `statePace`. Modifiers are kept in a list, and one held while absent joins its end. When several are above 0.5, the later one in the list wins.
2. **Pose targets.** The state's pose plus each modifier's pose times its weight. Under reduced motion a modifier uses its `reduced.pose`.
3. **Pose springs**, for every channel but the gaze. `k = springs.pose.k × spring × jitter`, `c = springs.pose.c × √(spring × jitter)`, with `spring` from the temperament. Each step runs `ceil(dt / 0.016)` sub-steps of `h = dt / steps`: `v += (k(target − x) − c·v)·h`, then `x += v·h`. Reduced motion puts `x` on the target with `v = 0`.
4. **State cycle**, unless a modifier silences it. The time is `((now − stateStart) × pace × statePace + phase) mod period`, or `reducedFrame` (else 0) under reduced motion. Skip shape tracks, and tracks whose `minSize` is above the size. Gaze tracks add to the gaze target, the rest to the channel.
5. **Modifier cycles**, not under reduced motion: time `((now − start) × pace) mod period`. Small avatars skip `fxSleep`. A value is scaled by the weight, or by 1 above weight 0.5 and 0 below for a `fixed` track.
6. **Reactions.** Drop finished ones first. Under reduced motion a reaction adds its `reduced.pose` and its `reduced.eyes`. Otherwise its time is `(now − start) × pace` (× 1 for a state's entry); numeric tracks are scaled by its amplitude unless `fixed`, and the last shape track that has a value sets the eyes.
7. **Blink**, not under reduced motion and only with eyes `open`. When `now ≥ nextBlink`, the blink starts and `nextBlink = now + a + r × (b − a)` from `blink.interval`. The blink tracks play for 120 ms.
8. **Gaze.** A fixed gaze wins. Else a target `(dx, dy)` in px from the centre aims: `v = (dx + 0.06 × size, dy + 0.01 × size)`, `m = min(1, |v| / (0.8 × size))`, turned away by `1 − 2 × gazeAvert`. Else `gazeAvert` pulls the gaze toward (0.85, 0.55). The gaze then follows its own spring (`springs.gaze`), or snaps under reduced motion. Reduced motion ignores the target. Attention eases toward 1 while aiming, by `min(1, 6 × dt)`, and is 0 below 1e-4. Then `faceX += 1.5 gazeX`, `faceY += 1.2 gazeY`, and the lean (`temperament.lean × attention`, halved when small) adds `4 gazeX` to `bodyTilt`, `2 gazeX` to `faceX` and `3 gazeX` to `bodyX`.
Steps 9 to 11 are skipped under reduced motion.

9. **Petting lean**: while petting is held, `bodyTilt += fingerLean × guided.longPressLean`.
10. **Drag jelly** (`springs.jelly`) toward the finger offset, and its stretch: `min(0.18, |velocity| / 400)` along the faster axis and 0.6 of it taken off the other. It adds the offset to `bodyX`/`bodyY` and a quarter of `x` to `bodyTilt`.
11. **Scroll inertia**: a jelly spring scaled by `jitter` toward the scroll amount. It adds `0.12x` to `bodyScaleY`, takes `0.06x` from `bodyScaleX`, and adds `−direction × 3x` to `bodyY`.
12. **Flip.** After a state change the frame's `foldClose` follows `flip.track`. The fold's colour and sign swap at `flip.swapAt`.
13. **Clamp** every channel to its `[min, max]`. Springs overshoot by under 0.001 past a range edge (`blush`, `mouthOpen`, `pauseTint`), and that is past the tolerance, so clamp too.

A track's value between two keys follows the arriving key's curve (else the track's, else `smooth`). Curves are cubic Béziers solved by 22 steps of bisection on x. Before the first key a track holds the first value; after the last, the last value. A shape track holds each value until the next key, and `null` hands the eyes back.

## Events

- `react(name)`: resolve the temperament's variant. If the base name is still cooling down, do nothing unless forced. Set its cooldown. Under reduced motion, a reaction without a `reduced` pose is used up but plays nothing. Drop finished reactions and any of the same kind, so it restarts. If `limits.reactions` (4) others still play, the state's entry not counted, drop the one that started first. Amplitude is `temperament.amp × amp × (smallAmp when small)`.
- `setState`: modifiers bound to another state go off, a running entry ends. Without reduced motion the flip starts and the new state's entry plays as a reaction at the usual amplitude but at pace 1. Under reduced motion the fold swaps at once.
- `tap`: a tap within `guided.tapWindowMs` of the earlier ones counts. At the temperament's `tapsToDizzy`, `dizzy` plays if it is not cooling down. Otherwise a forced `tap` plays.
- `hold(name, on)`: resolves the variant; off turns off every modifier of that base.

**Random draws**, in this order, from mulberry32 seeded with the case's `seed` (`src/random.ts`): at construction `nextBlink = now + 800 + r × 4000`, then, when small (size ≤ 64), `jitter = 0.85 + 0.3r` and `phase = 10000r`. A size change runs that second step again, so it draws only when the new size is small. Each blink draws once. When not small, jitter is 1 and phase 0.

## The painter's business

The engine knows nothing about drawing. The painter, given a frame, the look and the size, does all of this:

- Fold opening `L = clamp((foldOpen + foldPeek) × frame.foldClose, 0, 1.3)`, interpolated between `fold.rest` and `fold.open`. The sign fades in as `L` goes from 0.55 to 0.9.
- The sign: its marks, or its `small` marks at `smallSigns` (32 px) and below. The transform comes from `signY`, `signTilt` and `signScale` about the pivot. `signPhase` drives the sequences: the bubble's ring radius grows over the first 12% and fades over the last 10%; the lines draw one after another.
- Eyes, mouth, cheeks, blush (`blush` clamped to [0, 1] × its opacity), the paused grey (`pauseTint` mixes the paint toward `paused`) and the effects.
- Rounding for output, `bodySpin mod 360`, and anything in px or on screen: pointer, visibility, frame scheduling, detecting reduced motion.

`signY` and the `foldClose` channel are not driven by any track today, and stay 0.

## Fixtures

Each case gives the start (`state`, `temperament`, `size`, `reduced`, `seed`), the last tick `until`, and `events`. Ticks run at 0, 16, 32 ms and so on, each with `dt = 0.016`. Before a tick, apply that tick's events in the order listed. `target` and `reduced` persist until changed. After the tick, record every `every`-th frame, starting with the tick at 0.

`frames` is column-wise: element *i* of each column belongs to tick `t[i]`. A column with the same value all along is stored once, as that value. `reactions` counts what plays after the tick, the entry included.

**Tolerance.** Each numeric value must be within `1e-4` of the recorded one, in its unit: 0.0002 px at 200 px. Everything else must match exactly: `eyes`, `mouthDot`, `foldColor`, `sign`, `small` and `reactions`. Values are written rounded to 6 decimals. The engine uses only `+ − × ÷`, `√` and `hypot`. The first four and `√` are correctly rounded in IEEE 754 doubles in any language. `hypot` may differ in the last place, and the springs damp that error away. So a faithful port should land far inside 1e-4, which leaves room for that without hiding a real slip.

Watch for: integer ms for `now`; `mod` on non-negative values only, so truncating and Euclidean remainder agree; `−0` written as 0; and unsigned 32-bit arithmetic in mulberry32.
