# foldies_flutter

The Foldies, FoldBots' bot avatars, as Flutter widgets. `packages/foldies` draws the same ones in React and is the specification: its `data/*.json` is the only source of the numbers, and its README says what each state, part and reaction is.

## Use

```dart
import 'package:foldies_flutter/foldies_flutter.dart';

final look = FoldieLook.parse(stored); // a FormatException when storage or the wire holds something else
Foldie(look: look, state: FoldieState.working, name: 'Bento', size: 48);
```

- `Foldie` moves. A `FoldieController` gives it one-off reactions (`react`), something to look at (`lookAt`) and scrolling (`scroll`). `gestures`, `attention`, `hovered`, `modifiers`, `decorative`, `strings` and `reducedMotion` mean what they mean in React, with the same defaults by size.
- `FoldieStill` draws the still frame of a state, painted once: for long lists.
- `FoldieStack` is the channel activity strip.
- Reduced motion follows the system (`disableAnimations`, and `reduceMotion` on iOS) unless `reducedMotion` says otherwise.
- `lib/src/engine/` is pure Dart and knows nothing of Flutter.

## What a frame costs

One callback moves every Foldie. It asks for a frame only while one of them, on screen, has something to move: a page of still faces costs none, and nor do faces scrolled away, on a covered route or in an app that is hidden. A window that is only out of focus keeps moving, as in a browser. A moving Foldie repaints alone and rebuilds nothing.

[`perf/budget.json`](perf/budget.json) holds what a frame may cost and [`perf/results`](perf/results) what was measured. In profile mode on an Apple M1 Max, 50 Foldies of 48 px that never rest:

| Where | Build p50 / p95 | Raster p50 / p95 | Refreshes dropped, of 300 |
|---|---|---|---|
| Chrome 159, WebAssembly | 1.5 / 3.0 ms | 2.1 / 3.1 ms | 0 |
| The same, with the processor asked to be 4x slower | 2.4 / 3.2 ms | 3.7 / 4.5 ms | 0 |
| Android 16 emulator | 1.2 / 1.7 ms | see below | 0 |

The emulator's raster time says nothing about a Foldie: it is 16.2 ms with 50 of them and 16.4 ms with none, the wait for its screen. Flutter has no profile mode for the iOS Simulator. No real phone has been measured.

## Work on it

Flutter 3.50.1. `mise run foldies-flutter` is what CI runs.

```bash
dart tool/data.dart          # lib/src/generated from packages/foldies/data
node tool/drawing.mjs        # test/data/drawing.json from the TypeScript painter (needs pnpm install)
flutter test
cd example && flutter run -d chrome --wasm
```

The gallery in `example/` shows every state, temperament, part, modifier and reaction. Only its web folder is in the repository. For a phone, run `flutter create --platforms=android,ios --org dev.foldbots --project-name foldies_gallery .` there first.

With `FOLDIES_CHROMIUM` naming a Chrome or Chromium, `mise run foldies-flutter-web -- <dir>` builds the gallery, lays 160 still faces over the TypeScript ones pixel by pixel (both pictures go to `<dir>`), and measures. For a device, press "Medir" in a profile build, wait for the table, and give the log to `node perf/measure.mjs log <name> <file>`.

## How it is held to the TypeScript package

- `test/engine_fixtures_test.dart` replays the 113 cases of `packages/foldies/data/fixtures.json`, every number within 1e-6 (the file allows 1e-4).
- `test/drawing_test.dart` compares 93 drawings with what the TypeScript painter writes, within its rounding to two decimals. Colours are equal.
- `tool/compare.mjs` compares pixels.

What differs, on purpose:

- The loop also sleeps in the pauses inside a cycle and between blinks. `test/quiet_test.dart` holds that nothing would have moved.
- `parseLook` returns a result there. Here `FoldieLook.parse` throws.
- `full` gestures take the touch from a button around the Foldie. Use `tap` or `none` inside one.
- The `+N` of the strip grows with the system's text size. There it has a widest size of 36 px.
- Accents in what the owner types are removed by a table (Latin, Greek, Cyrillic), as Dart has no Unicode normalization.
