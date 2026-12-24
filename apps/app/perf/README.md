# Budgets of the Flutter app

Numbers are of release or profile builds, never of debug. Each says where it was taken.

| Budget | File | Held by |
|---|---|---|
| Bytes of the web's first load, after gzip | `web.json` | `mise run app-web`, in CI |

A limit is what was measured and a tenth more. `dart run tool/web_budget.dart --write` writes it anew from
the build that is there. Raise it only with a reason in the commit.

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
fallback. **The first two are over their limits.** What was measured to see why, `main.dart.wasm` alone, with the `gzip`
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

- **Deferred parts cost before they pay.** `main.dart.wasm` is 562 KB with
  `--enable-wasm-deferred-loading` and 522 KB without it (gzip -9). Splitting pays once the deferred screens
  weigh more than about 40 KB together. They are empty today.
- **Material is not used.** A page with a text field and selectable text is 589 KB on `widgets` alone and 738 KB
  with Material's `TextField` and `SelectionArea` (`main.dart.wasm`, gzip -9).
