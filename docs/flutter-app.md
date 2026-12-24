# The Flutter app

`apps/app` is FoldBots for the web, Android, iOS, macOS, Linux and Windows. The React app (`apps/web`) is its
specification: the look, every word, and the behaviour. Where this page and the React app differ on what the
owner sees, the React app wins.

To port a screen, read this page and the React screen.

## Commands

| Command | What it does |
|---|---|
| `mise run app-check` | Format, lints with no warning, the generated tokens, every test |
| `mise run app-web` | The release web build and its size budget |
| `mise run app-tokens` | Writes `lib/theme/tokens.g.dart` anew after a change in `design/` |
| `flutter run -t test/demo/main.dart` | The app with made-up bots. `--dart-define=scene=many` has 500 of them |
| `dart run tool/shots.dart <build> <folder> '#/' ...` | Pictures of a web build at four widths in three themes |

Flutter is the version in `.fvmrc`. The scripts take it from PATH, from fvm, or from `FOLDBOTS_FLUTTER`, and
refuse any other. Run the last three commands in `apps/app`.

## The parts

| Folder of `lib/` | What it holds |
|---|---|
| `screens/` | One folder for each screen, and `table.dart`, the one table that says which route shows which |
| `shell/` | The layout by width, the places, the side with nothing open, and `Spine`, the frame of the list and of the settings |
| `ui/` | Shared controls |
| `store/` | How the UI reads the client: `Select`, the groups of the list, names made safe to show |
| `routes/` | The places of the app, their hashes, and the router |
| `theme/` | Tokens, the owner's choice of theme, motion |
| `words/` | Every sentence |
| `text/` | Text that a bot or the service chose |
| `platform/` | What differs between the web and the rest |

There is no Material and no Cupertino: controls are built on `package:flutter/widgets.dart`. There is no
navigator either: the router says where the app is, and the shell puts the page there.

`store/stand_in.dart` holds the place of `packages/foldbots_client` until that package is in. Only
`store/client.dart` and the tests import it.

## State

The client holds one immutable state. A widget reads a part of it with `Select`, and is rebuilt only when that
part changes:

```dart
Select(
  (state) => talkIn(state, channelId),
  builder: (context, talk, _) => Text(talk?.lastMessage?.text ?? ''),
)
```

- The first function runs at every event. It looks something up and builds nothing. What takes work goes in a
  function that keeps its last answer, as `groupsOf` does.
- Pick the smallest part that the widget shows. Two values are the same when they are equal. For a list made
  anew each time, pass `same: listEquals<T>`.
- Outside a build, use `ClientScope.of(context)`.
- Names in the state are already safe to show (`store/display.dart`). Inside a sentence, wrap one in `isolate`.
  Show one alone with `Said`.

## Layout

| Width | `context.shellWidth` | What stands there |
|---|---|---|
| below 600 | `phone` | The list, or one page over it. Places at the foot |
| from 600 | `halves` | The list and the page, half each |
| from 840 | `side` | The same, with the places down the side |
| from 1200 | `three` | The same, and the panel beside an open conversation |

The page is the same widget at every width, so a window that changes keeps what was written in it. Read the
width with `context.shellWidth`, and `.beside` for "the list is next to this".

## Routes

`routes/route.dart` has every place, with the hash the React app gives it. To go somewhere:

```dart
RouterScope.of(context).go(TalkRoute(channelId), beside: context.shellWidth.beside);
RouterScope.of(context).up();
```

What opens over a page, such as a menu, goes inside `Closes(onClose: ...)`. Escape and the device's back then
close it before they leave the page.

## How to add a screen

Every route already has its folder and a line in `screens/table.dart`. The screen there shows only its header
(`NotPorted`). To port one:

1. Work in its folder, `lib/screens/<name>/`. Keep the class name and the constructor of `<name>_screen.dart`,
   and the table needs no change. A route that does not exist yet takes a line in `routes/route.dart` and one in
   the table, which does not compile without it.
2. Start from `PageFrame`: the header with the way back, what scrolls, and the foot.
3. Take every sentence from `t` (`words/words.dart`). All of `pt-BR.ts` is there. A sentence that is not in the
   React app is not yours to invent: say so in your report.
4. Take every colour, text style and measure from the theme: `context.fold.color`, `context.fold.talk(paint)`,
   `TextStyles`, `Sizes`, `Motion`.
5. Put its tests in `test/screens/<name>_test.dart`. `test/app_kit.dart` has `showApp`, which shows the whole app
   at a width, a route and a text size, and `rebuiltBy`, which says what an event rebuilt.
6. Look at it with `test/demo/main.dart` on a phone, an emulator and a browser, beside the React app's picture.

The test must show that:

- it works at the four widths, and at 200% text with nothing cut (`showApp(..., textScale: 2)`);
- an event it does not show rebuilds nothing of it (`rebuiltBy`);
- each control has the words the React app gives a screen reader (`find.bySemanticsLabel`);
- Escape and the device's back do what they do in the React app.

### Shared controls

| Use | For |
|---|---|
| `Press` | Every button. It has the focus ring, the keyboard, the ground under the pointer and the semantics |
| `IconButtonOf` | A button that is only a picture |
| `PageFrame` | A page over the list, or beside it |
| `PicIcon` | The icons of `Icon.tsx` |
| `Avatar` | A bot's face. The seam of `packages/foldies_flutter` |
| `Said` | A name or a text that somebody else chose |
| `Toaster.of(context).say(...)` | What was just done, in passing |

What does not come back when pressed must ask twice, with the rule of `confirming.ts`. Its control is not in yet:
do not make one of your own.

### In a list, never

- Build all the rows: use a lazy list, with a stable key for each row.
- Read the whole list from a row. A row gets an id and reads itself with `Select`.
- Use `Opacity`, a clip that needs a layer, or a shadow. Paint the colour that you want to see.
- Animate through `build`. Animate a painter with `repaint:`, inside a `RepaintBoundary`.
- Measure with `IntrinsicHeight` or `IntrinsicWidth`.

## The web

- The build is WebAssembly, with the JavaScript that Flutter emits for browsers without it. The engine and the
  fonts are in the build. Nothing is asked of another host.
- Screens that are rarely opened are deferred imports in `screens/table.dart`.
- Flutter 3.50.1 can put a hash in the names of the files (`--web-content-hash`), but refuses to do so with
  deferred parts. So no name has a hash today, and a server must have every file asked for again.
- The page needs `'wasm-unsafe-eval'` in the `script-src` of its policy, and `connect-src 'self'` for the files
  that the engine fetches. `crates/central` does not send those yet.

### Letters the fonts do not have

The bundled fonts have the letters of Latin alphabets. For any other, the emoji included, Flutter's web engine
asks Google's servers for a font unless it is told otherwise. `web/flutter_bootstrap.js` points it at
`fallback-fonts/` of the build, which is not there yet, so on the web such a letter shows as a box. The other
platforms use the fonts of the system.

## Budgets

`apps/app/perf/` has the budgets, the numbers measured, and how each was taken.
