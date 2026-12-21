# client-contract

The wire contract between the FoldBots service and its clients: the commands a client sends and the events it receives.

The Rust types in `src/` are the source of truth. Everything else is generated from them and committed:

| Path | What it holds |
|---|---|
| `src/` | The contract types, the glossary (in `lib.rs`), and `CONTRACT_VERSION` |
| `schema.json` | The JSON Schema, emitted by schemars from the Rust types |
| `golden/v<N>/` | The fixtures recorded for each contract version, with a `manifest.json` |
| `must-reject/` | Inputs every language must refuse, written by hand, with a `manifest.json` |
| `sequences/` | Recorded runs of the stream, each with the state a client holds at its end, written by `write` from `src/bin/client-contract/sequences.rs` |
| `codegen/schema2code.mjs` | The generator from `schema.json` to TypeScript and Dart. It is a Node script with no dependencies |
| `../../packages/client-contract-ts` | The generated TypeScript package (`src/index.ts`) and its checks (`check/`) |
| `../../packages/client-contract-dart` | The generated Dart package (`lib/`) and its checks (`tool/`) |
| `src/bin/client-contract/` | The `write` and `verify` tool, the fixtures, and the Rust labels |

## Commands

```bash
mise run check                  # the Rust gate: schema up to date, fixtures, wire tests
mise run client-contract-gen    # regenerate schema.json, the current fixtures, TypeScript, and Dart
mise run client-contract-check  # everything below, in all three languages
```

`client-contract-check` runs four steps:

1. **Generator tests.** These are `node --test` over `codegen/`. They cover the behavior of the generated code in both languages, strict compilation of the output, and a refusal for each shape the generator does not support.
2. **Up to date.** The step generates everything into a temporary directory and fails if a committed file differs. It never writes to the working tree.
3. **Type-level checks.**
   - Mixed-up ids do not compile in Rust, TypeScript, or Dart. In Dart, each line of `tool/must_not_compile/mixed_ids.dart` marked `// error: <code>` must raise that error.
   - The step adds an event kind and an enum value to a copy of the schema. The exhaustive matches in `check/describe.ts` and `tool/describe.dart` must then stop compiling, and the Rust matches in `label.rs` must refuse a missing arm.
4. **Round trip and compatibility.** TypeScript and Dart decode and re-encode every fixture of every recorded version. Then `client-contract verify` compares their output with Rust's. It also checks that each language refused every input in `must-reject/`, and prints the counts per language. Last, `check/replay.ts` and `tool/replay.dart` replay every sequence in `sequences/` with the rules below and must reach the state it expects.

## The wire

- The wire format is JSON with camelCase field names. A frame is UTF-8 text, without a byte order mark, of at most `FRAME_BYTES_MAX` bytes (2 MiB). A reader refuses a longer one before it parses it, and refuses a byte that is not UTF-8 instead of replacing it. A Dart reader that decodes bytes with `utf8.decode` checks for the mark first, because that decoder drops it.
- A client sends `CommandEnvelope`s and reads `ServiceFrame`s: an `EventEnvelope`, which has a `seq`, or a `ReplyEnvelope`, which has a `commandId`. A frame with both keys or neither is refused.
- Every root decoder (`CommandEnvelope`, `EventEnvelope`, `ReplyEnvelope`, and `ServiceFrame` through them) checks the whole frame before it reads any part, in all three languages (`src/frame.rs`):
  - It nests at most `FRAME_DEPTH_MAX` (32) levels of objects and arrays, the envelope included.
  - Every string and every key is Unicode text. A lone surrogate (`"\ud800"`) is refused, in a field no one reads too.
  - Every number is finite, and a number is read by its value: `1`, `1.0`, `1e0` are the same whole number, and `-0` is `0`. Writers send `1` and `0`.
  - A key that appears twice keeps its last value.
- A union carries its kind in a tag field: `type` for commands, events, and replies, `kind` for an author and for what a request asks, `state` for a task state, `answer` for a reply to a request, and `by` for how a request ended.
- A `Uint64` travels as a decimal string, because JSON numbers lose precision above 2^53.
- Every kind of frame fits `FRAME_BYTES_MAX` at its worst: every string full of control characters, 6 bytes each, every list and map full, every unknown member at its weight. `cargo run -p client-contract -- sizes` prints the worst case of each kind, and a test fails when one passes the bound. The largest is a full page of history, `messagesRead`, at 1,960,167 bytes.
- Every string, list, and map has a bound, listed in `src/bounds.rs`. A decoder in every language refuses a value past it. A string's bound counts Unicode code points, as JSON Schema's `maxLength` does, so 40 emoji fit a bound of 40 although they take 80 UTF-16 units. A map bounds its entries and the length of each key.
- An absent field and a `null` field are different things:
  - An optional field (an `Option` with `skip_serializing_if`) is absent when it has no value. A writer never sends it as `null`. A reader in every language takes `null` as absent, and writes it back absent.
  - A nullable field (an `Option` marked required) is always present and travels as `null` when it has no value.

### The stream

The rules are on `EventEnvelope` in `src/event.rs`, on `CommandEnvelope` in `src/command.rs`, and on the events and replies they name. In short:

- A connection starts with `hello`, which carries the client's contract version. The service answers `welcome`, with the newest and the oldest version it serves and the client's own `clientId`. A client older than the oldest gets `commandRejected` with `unsupportedVersion`, and the connection closes. A command before `hello` gets `helloFirst`.
- Every command gets exactly one reply, on the connection that sent it, with its `commandId`: the read it asked for, `commandAccepted` (applied now, or `alreadyApplied` for a resend), or `commandRejected` with a reason from a closed set. Only `busy` invites sending the same envelope again, and the service records nothing for it. A command id is random, at least 22 characters, and remembered per client for at least 24 hours.
- Events are the space's history, the same on every connection, numbered by `seq`. Replies are not: they have no `seq`. A reply that reads the state (`stateRead`) or a page (`messagesRead`) carries a `position`: every event sent before it on that connection is at or below it, every event after it above.
- `readState` replaces what the client holds and sets the last `seq` applied to its `position`. An event at or below the last `seq` applied is ignored, which covers a new connection that repeats what the old one delivered. A `seq` can skip numbers, and a skip alone never means a loss.
- The one loss signal is an event that cannot apply: a piece of text past the end of what the client holds, a finish whose length differs, or a bot, channel, or request the client should hold and does not. The client then reads the channel's newest page again, or the state.
- A message a bot writes arrives as `messageCreated` in state `writing`, grows with `messageAppended`, whose `offset` says where its text goes, and ends with `messageFinished` or `messageFailed`, which carry the whole length. A repeated piece, a second finish, and a finish after a failure are ignored.
- The home screen shows each channel's newest message that is not being written. `channelPreviewChanged` replaces it, without the client holding any page.
- A request is read whole with `readRequest`, and never changes. Its approvals and its refusals are apart: a client offers an approval only when it knows the request's kind and shows all of it. `botRequestResolved` names the client that answered by its `clientId`, and every client removes the request however it ended.
- `dismissAway` dismisses the notice after time away for every client: `awayDismissed`, and the state says `dismissed`.

`sequences/` holds recorded runs of this, which Rust, TypeScript, and Dart replay. `reconnect_mid_stream` has an expected state written by hand: a piece of a message before and after its page, a lost connection, a repeated event, a late answer, a busy retry, and a second state read after a lost event. `lost_piece` takes its expected state from the Rust replay.

### Forward compatibility

Every union and every enum is open. A client that meets a kind or a value it does not know keeps what arrived instead of failing:

| | Rust | TypeScript | Dart |
|---|---|---|---|
| Unknown union member | `Unknown(Map<String, Value>)` | `{ tag: "$unknown", raw }` | `XUnknown(raw)` |
| Unknown enum value | `Unknown(Text<64>)` | `{ raw }` | `XUnknown(raw)` |
| Unknown field | ignored | ignored | ignored |

This holds on both sides: the service reads commands with the same rules, so an unknown answer or an unknown command kind reaches it as unknown, and it answers with `commandRejected`. A value this build does not know is kept up to 64 code points, and refused past that.

An unknown union member is kept as a copy, within its union's bound (`UNKNOWN_*` in `src/bounds.rs`, `x-maxDepth` and `x-maxWeight` in the schema):

- It nests at most the bound's depth, the member itself being level 1.
- It weighs at most the bound's weight: one for each value it holds, the member included, plus every code point of its keys and strings.
- A number in it is a whole number from -(2^53 - 1) to 2^53 - 1, which every language holds and writes back the same.

These bounds are a promise to older readers. A new kind, member, or value must fit the bound of every reader still served: an enum value fits in 64 code points, and a new union member fits its union's depth and weight. A bound only grows.

An unknown kind is not the same as a malformed known one. A known member with a missing or wrong field fails to decode, with the path to the field.

## Changing the contract

1. Change the Rust types in `src/`. Keep the change additive whenever you can:
   - A new command or event kind.
   - A new enum value.
   - A new optional field.

   Renaming or removing a field, renaming a kind or a value, or changing a field's type breaks clients that are already installed.
2. If you add a kind or a value, update everything that matches on it:
   - The hand-written `Deserialize` of the union or the enum in `src/` (one arm per known kind or value).
   - `src/bin/client-contract/label.rs`.
   - `packages/client-contract-ts/check/describe.ts`.
   - `packages/client-contract-dart/tool/describe.dart`.
   - At least one fixture in `src/bin/client-contract/fixtures.rs`. The test `the_fixtures_cover_every_case_kind_and_value` fails until every kind and value appears in a fixture.
3. Run `mise run client-contract-gen`.
4. If the fixtures changed, `write` refuses to change a recorded version. Increase `CONTRACT_VERSION` in `src/lib.rs` and run the generator again. This records `golden/v<N+1>/` beside the old versions.
5. Run `mise run check` and `mise run client-contract-check`, and commit the generated files with the change.

A new version does not mean a breaking change. It means the recorded examples changed. Every old version must still pass.

## The must-reject corpus

`must-reject/` holds inputs the contract refuses: a `Uint64` with a leading zero, an enum value written as an object, a known kind with a missing field. Each case is a file of raw JSON text. `must-reject/manifest.json` lists each case with its envelope and the rule it breaks. The gate feeds the same bytes to Rust, TypeScript, and Dart, and fails if any language accepts one. `mise run check` runs the Rust half.

The corpus lives apart from `golden/` because the two change in opposite ways. A golden set records what one version writes, and it never changes once published. The corpus records what the current contract refuses. It has no version, and it grows:

- When two languages disagree on an input, add the input here first, then fix the code.
- Remove a case only when the contract deliberately starts to accept that input, and say so in the commit.

The case files are written by hand. They are inputs, not generated output.

### What the three languages agree on

`must-reject/` holds every input on which the three decoders disagreed when they were last run over a hostile set: lone and reversed surrogates in a text, an id, a tag, a key, an enum value, an unknown member, and a field no one reads; a number that is not finite; a frame nested past its depth; an unknown member past its depth or weight or holding a fraction or an integer past 2^53 - 1; a byte that is not UTF-8; a byte order mark. On these inputs they now agree: a NUL character (`"\u0000"`) is text like any other; `1.0`, `1e0` and `-0` in an integer field are whole numbers; a key twice keeps its last value.

A reader that is not one of these decoders must apply the same rules. The checks run on a decoded JSON value, so the frame's size in bytes is the transport's to check.

## When the compatibility gate fails

The gate decodes every fixture of every recorded version with the current types. A failure like this means the change breaks a client or a server that speaks an older version:

```
FAIL rust v1/evt_message_delta: the current contract cannot decode it: messageDelta: missing field `chunk`
FAIL rust v1/evt_message_by_bot: writes back {...} and loses part of what it read
FAIL rust v1/evt_task_suspended_rate_limited: decodes to `taskStateChanged suspended ?rateLimited`, recorded as `taskStateChanged suspended rateLimited`
FAIL ts v1/evt_message_delta: decodes to `error: $.event: missing field chunk`, recorded as `messageDelta`
```

- **Cannot decode:** a field was renamed, removed, or became required, or its type changed.
- **Loses part of what it read:** an optional field was renamed or removed, so old data disappears on the next write.
- **Decodes to `?value`:** a kind or a value was renamed, so old data becomes unknown.

- **Never edit or delete a recorded `golden/v<N>/`.** Those files are what older clients and servers send. A version is published once its directory is on the base branch, and CI refuses a pull request that changes, adds, or deletes a file under a published version (`scripts/client-contract-golden-frozen.sh origin/main` runs the same check locally).
- **Make the change additive instead.**
  - Add the new field as optional and keep the old one.
  - Add a new kind or value next to the old one.
  - Widen a type only in a new field.
- **Delete `golden/v<N>/` only if your branch created it.** A version that has not landed on `main` is not a promise yet.

A failure for `ts` or `dart` with no failure for `rust` means the generated code or the generator is wrong. Fix the generator in `codegen/`, not the generated files.

## What the generator supports

The generator understands only the shapes this contract uses. It throws `UnsupportedSchema` on anything else, with the JSON Pointer of the node, so a new shape never becomes an `any` or a `dynamic` and no keyword is dropped. It is not a JSON Schema implementation:

| Shape | Supported as |
|---|---|
| Struct with camelCase fields | TypeScript interface, Dart final class |
| Field types | `Text<N>`, `bool`, integers up to 32 bits, `Uint64`, `List<T, N>`, `TextMap<T, N, K>`, a named type, `Option<T>` |
| Bounds | `maxLength` on a string, `maxItems` on a list, `maxProperties` and `propertyNames: { maxLength }` on a map, each checked by the decoders |
| Branded string id | TypeScript `string & { __brand }`, Dart extension type, with a `maxLength` |
| Open enum of camelCase strings | literal union with an unknown case |
| Open union tagged by one field | sum type with an unknown case, whose member carries `x-maxDepth` and `x-maxWeight` |
| `x-frame` at the top: `maxBytes`, `maxDepth` | exported constants, and the whole-frame check in each root decoder |

Each shape lists the keywords it may hold. Any other keyword stops generation, wherever it appears. It refuses:

- A string, a list, or a map without its bound: a plain `String`, `Vec`, or `BTreeMap` in Rust.
- A closed enum or union, and an unknown member without `x-maxDepth` and `x-maxWeight`.
- A 64-bit integer that is not a `Uint64`, and floating point numbers.
- A `minimum` or `maximum` that narrows an integer's format, such as `#[schemars(range(min = 1))]`.
- A `format` on a string, and any keyword beside a `$ref`.
- A field that may be absent but is not an `Option`, as `#[serde(default)]` on another type makes it.
- An inline object.
- A union member without exactly one required camelCase tag, a tag or an enum value that appears twice, and a struct that is a member of two unions.
- A struct used both as a union member and as a field.
- A doc comment with a carriage return, a line separator, or another control character. It would end a Dart doc comment early.
- A type name that another generated type also takes (`ShapeDot`, `ColorUnknown`, `ColorKnown`), or that the generated code or its language uses (`Error`, `Object`, `Map`, `ContractDecodeError`, ...).

In Dart, a field or an enum value named like a Dart keyword or a member the class already has (`default`, `hashCode`, `noSuchMethod`, `toJson`, and for an enum value `values`, `index`, `name`) gets a trailing `_`. No contract name has an `_`, so the new name cannot collide with another.

If you need a new shape, add it to the generator together with a test in `codegen/schema2code.test.mjs`.
