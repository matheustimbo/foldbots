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

- **Deferred parts cost before they pay.** `main.dart.wasm` is 562 KB with
  `--enable-wasm-deferred-loading` and 522 KB without it (gzip -9). Splitting pays once the deferred screens
  weigh more than about 40 KB together. They are empty today.
- **Material is not used.** A page with a text field and selectable text is 589 KB on `widgets` alone and 738 KB
  with Material's `TextField` and `SelectionArea` (`main.dart.wasm`, gzip -9).
