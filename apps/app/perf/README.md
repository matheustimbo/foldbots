# Budgets of the Flutter app

Numbers are of release or profile builds, never of debug. Each says where it was taken.

| Budget | File | Held by |
|---|---|---|
| Bytes of the web's first load, after gzip | `web.json` | `mise run app-web`, in CI |
| Files and bytes of the whole page, as the service takes it | `web_files` and `web_bytes` in `crates/central/src/limits.rs` | `mise run app-web`, in CI |
| Start and frames of a long list in the browser | `frames.json` | `mise run app-perf`, by hand: the numbers are of the computer |

**A limit rises only with a measure of what is in the first part and of what was tried to take out, never to make a gate
pass.** Both go in this file, with the date.

## Measured on 24/12/2026, on the base with no screen ported

Sizes by `tool/web_budget.dart` (gzip -9), Flutter 3.50.1.

| What | Bytes |
|---|---|
| First load, browser with WebAssembly GC | 2,251,051 |
| of which the engine (`skwasm.wasm`) | 1,562,791 |
| of which the app (`main.dart.wasm`, `main.dart.mjs`) | 575,323 |
| First load, JavaScript fallback | 2,742,198 |

With the real client in (`packages/foldbots_client`, in the place of a stand-in) and the shared controls, the same
day: 2,346,425 with WebAssembly, of which the app 670,706, and 2,812,881 with the JavaScript fallback. The limit of
the app was raised for it.

With the list, the door, the settings, the look and the pages of a channel in, and everything but the shell, the door and
the list in a part of its own: 2,497,652 with WebAssembly, of which the app 820,960, and 2,911,709 with the JavaScript
fallback. What was measured to see why, `main.dart.wasm` alone, with the `gzip`
of macOS, which makes it 1% smaller:

| Build | Bytes |
|---|---|
| Flutter's `WidgetsApp` with one `Text`, and nothing else | 423,979 |
| The same, with one part that loads late | 464,908 |
| This app | 803,686 |
| This app with `-O 3`, which leaves out the checks of implicit casts | 9,000 less |
| This app with `-O 4`, which leaves out the checks of bounds too | 16,600 less |

About 85 KB in each of them are the engine's tables of the fonts it could fetch for what the bundled ones do not have.
No option leaves them out.

From this, on 24/12/2026, the limits of `web.json` are 862,000 for the app and 2,540,000 for the whole load with
WebAssembly: 5% over the app that was measured, and not a tenth, because a new screen is a part of its own and brings
nothing to the first load. The one of the JavaScript fallback stayed. What is ours in the first part is needed before the
first screen: the contract and the client (93 KB before gzip), the Foldies (24 KB), the controls (23 KB), and the shell,
the list and the text (11 to 12 KB each). What was tried to take out: every other screen, the search field and the
letters of the door are late parts now; one late part for all of them gives the same first load as many. `-O 3` and
`-O 4` were refused: a wrong cast or a wrong index has to fail as a Dart error.

With every screen in, the same day: 2,547,914 with WebAssembly, of which the app 867,774, and 2,942,916 with the
JavaScript fallback. The limits rose by 35,000, to 2,575,000 and 897,000: what the conversation brought. What came into
the first part, from the source maps of `main.dart.wasm`:

| What came in | Bytes after gzip | Why it cannot be late |
|---|---|---|
| Text that can be selected over many messages, in the conversation | 26,000 | It is in Flutter's own paragraph and scroll view, which the list uses too. A build without `SelectableRegion` is this much smaller |
| The rest of the conversation: Flutter's code that two parts share, and names and types | 9,000 | A part cannot fetch from another part: what two share goes to the first |
| The pages of a bot: what they share with others, their words, and the names between the parts | 5,700 | The same |
| `edit_bot/bot_watch.dart`, `not_mine/not_mine_watch.dart` and what they use of the client | 3,900 | They run whatever page is open. Their own files are 3,300 bytes before gzip |

Tried: `SelectionContainer.disabled` around the whole conversation gives the same bytes to the last one, so a narrower
region saves nothing: what counts is that the program has one. The conversation is the only place that has it.

With the tasks of the bots, on 27/12/2026: 2,554,594 with WebAssembly, of which the app 902,534, and 2,947,044 with the
JavaScript fallback. The app was at 895,943 before them, so 1,057 bytes were left of its limit. The limit of the app rose by
7,000, to 904,000: what the tasks brought, and about the room there was. The other two stayed. What came into the first
part:

| What came in | Bytes after gzip | Why it cannot be late |
|---|---|---|
| The contract and the client: reading, holding and cancelling tasks. Measured as the app before, over the new client | 2,900 | The client takes every event from the first one on, whatever page is open |
| The rest: the routes, the place in the menu and beside the list, the cleaning of the titles, `TaskWatch`, and the types and names that the late parts share | 3,700 | The first screen has the menu and the routes, and the state is cleaned before any page reads it |

The page of a task, the list and the strip are late already: the source maps show none of their code in the first part.
Tried, and not kept: the app without `TaskWatch`, which says what came of a cancelling on whatever page is open, is 360 bytes
smaller; the list and the page of a task as one part instead of two, 170 bytes.

With who answers in a channel beside the tasks, on 27/12/2026: the app at 905,380, and its limit at 907,000. Over the tasks
that work weighs 2,842 and not the 443 that it shows without them: alone, it moves code of the contract out of the first part,
and the tasks need that code there.

With version 8 of the contract, the routines, on 27/12/2026: 2,562,847 with WebAssembly, of which the app 910,583, and 2,953,913
with the JavaScript fallback. The limit of the app is 913,000. No page shows a routine yet: the 5,200 bytes are the reading of
what the wire gained, which the client takes from the first event on.

With the pages of the routines, the same day: the app 918,459. The limit of the app is 921,000. The pages and their sentences
load late; what is in the first load is the client's hold of the routines, 3,300 bytes, and the ways to the pages.

With the bar of the places in a wide window, on 29/12/2026: 2,578,449 with WebAssembly, of which the app 923,536, and 2,966,419
with the JavaScript fallback. The app was at 919,147 before it. The limits rose by 3,500 and 4,500, to 924,500 and 2,579,500.
The bar's rows and the side with nothing open load late; the room that the bar takes, and whether it has names, decide the
first layout. Measured by leaving each out: the way that the width moves is 1,400 bytes (`TweenAnimationBuilder`), and what the late
bar shares with the first part 1,800. Tried, and not kept: the cards of the empty side without their folded corner, no byte less.

With the pictures that a bot shows, version 9 of the contract, on 29/12/2026, measured with the bar of the places in:
2,584,633 with WebAssembly, of which the app 929,465, and 2,974,406 with the JavaScript fallback. Beside the numbers above,
that is 6,184, 5,929 and 7,987 more. The limits rose by 6,500 and 6,000, to 2,586,000 and 930,500: what the pictures brought.
The one of the JavaScript fallback stayed. What came into the first part, by a build of the client alone and by the source
maps, both taken before the bar of the places came in:

| What came in | Bytes after gzip | Why it cannot be late |
|---|---|---|
| The contract and the client: reading and holding the files of a message, and fetching their bytes | 2,400 | The client takes every event from the first one on, whatever page is open |
| Flutter's code that the conversation now shares with the first part (the gesture of two fingers, the decoding of a picture), and the types and names between the parts | 3,500, the rest of it | A part cannot fetch from another part: what two share goes to the first |

The picture in the conversation, the large view and the reading of the text are in the late part of the conversation: the source
maps show 300 bytes before gzip of our own code beside the client's in the first part, so there was nothing of ours left to move.

With the pictures that the owner sends, version 10 of the contract, on 29/12/2026: 2,586,044 with WebAssembly, of which the app
930,656, and 2,976,052 with the JavaScript fallback: 1,411, 1,191 and 1,646 more. The limits rose by 1,500, to 2,587,500 and
932,000. The one of the JavaScript fallback stayed. By where the code is, what came into the first part is the client's: the way to send
a picture, and those of a message on its way, which the state holds from the first screen on. The choice of a picture, its
making smaller and the field are in the late part of the conversation, so there was nothing of ours left to move.

- **Deferred parts cost before they pay.** `main.dart.wasm` is 562 KB with
  `--enable-wasm-deferred-loading` and 522 KB without it (gzip -9). Splitting pays once the deferred screens
  weigh more than about 40 KB together. They are empty today.
- **Material is not used.** A page with a text field and selectable text is 589 KB on `widgets` alone and 738 KB
  with Material's `TextField` and `SelectionArea` (`main.dart.wasm`, gzip -9).

## Start, frames and memory, on 24/12/2026

The list with 500 conversations: its first frame, and a scroll to the end and back in 8 seconds. `test/demo/measure.dart`
measures, `tool/perf.dart` starts it. Fresh start each time, the middle one of three runs, on one Apple silicon Mac, times in
milliseconds.

| What | Chrome, release, WebAssembly | macOS, profile | Android emulator, profile |
|---|---|---|---|
| First frame, from the start of the app | 483 | 315 | 653 |
| Build of a frame, middle and 99th of 100 | 1.4 and 2.9 | 0.7 and 1.4 | 1.4 and 2.6 |
| Raster of a frame, middle and 99th of 100 | 0.8 and 1.7 | 0.6 and 0.8 | 2.1 and 3.7 |
| Slowest build and raster | 3.5 and 2.0 | 1.8 and 1.8 | 4.5 and 7.5 |
| Memory of the process before and after, MB | not told | 145 and 154 | 198 and 227 |

A frame has 16.7 ms at 60 a second, and 8.3 at 120. An emulator is not a phone: no phone was measured. iOS has no profile
build for a simulator, so it was not measured either. The limits of `frames.json` are about twice what Chrome gave.

The first frame of the app itself (`lib/main.dart`, a device that is not in), before and after the safe place and the page
that takes a link, the same day. Eight starts of each, by turns, after one that does not count. The first frame does not
wait for the safe place. In milliseconds, the middle one and all from the shortest to the longest:

| What | Before | After |
|---|---|---|
| macOS, profile | 212 (192 to 232) | 207 (181 to 258) |
| Android emulator, profile | 336 (287 to 358) | 331 (323 to 371) |
| iOS simulator, debug: there is no profile build for it, so only the difference says something | 1,838 (1,745 to 1,987) | 1,930 (1,756 to 2,004) |

The two are as far apart as one start is from the next. A read of the safe place takes 1 to 2 ms on each. The Android app
in profile grew by 527 bytes and the program for macOS by 89 KB before compression. No dependency came in.

A conversation of 5,000 messages on the same Mac, in profile, at 120 a second. The middle, the 95th of 100 and the slowest
frame. 8 of its 5,002 messages are built at a time.

| What | Build | Raster |
|---|---|---|
| It opens | 0.1, 0.3 and 5.4 | 0.6, 2.3 and 9.8 |
| Read upwards | 0.4, 0.9 and 1.5 | 0.5, 0.7 and 4.2 |
| The bot writes a word each 33 ms, seen from higher up | 0.1, 0.2 and 1.2 | 0.5, 0.8 and 3.0 |
| The same, seen at the end | 0.1, 0.2 and 0.6 | 0.5, 0.7 and 1.3 |

**Icons are paths, and not letters of a font.** 300 icons that change colour at each frame, build and raster of the middle
frame: in Chrome 0.4 and 1.4 as paths, 3.5 and 0.9 as letters; on macOS 0.4 and 0.5 as paths, 3.6 and 0.5 as letters.
