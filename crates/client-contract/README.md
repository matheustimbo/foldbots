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
4. **Round trip and compatibility.** TypeScript and Dart decode and re-encode every fixture of every recorded version. Then `client-contract verify` compares their output with Rust's. It also checks that each language refused every input in `must-reject/`, and prints the counts per language. Then the three languages read the differential set (see [The scan](#the-scan)), and `client-contract differential` fails unless each takes exactly the frames the rule takes. Last, `check/replay.ts` and `tool/replay.dart` replay every sequence in `sequences/` with the rules below and must reach the state it expects.

## The wire

- The wire format is JSON with camelCase field names. A frame is UTF-8 text, without a byte order mark, of at most `FRAME_BYTES_MAX` bytes (2 MiB). A reader refuses a byte that is not UTF-8 instead of replacing it. A Dart reader that decodes bytes with `utf8.decode` checks for the mark first, because that decoder drops it.
- A client sends `CommandEnvelope`s and reads `ServiceFrame`s: an `EventEnvelope`, which has a `seq`, or a `ReplyEnvelope`, which has a `commandId`. A frame with both keys or neither is refused.
- Every root is read from a frame's text, never from a value a JSON parser made: `from_text` in Rust, `decodeCommandEnvelope(text)` and `decodeServiceFrame(text)` in TypeScript, `CommandEnvelope.fromText` and `ServiceFrame.fromText` in Dart. Each scans the text first, by the rule below, then parses it, then decodes the types.
- A writer escapes only what JSON requires: `"`, `\`, and the control characters U+0000 to U+001F, each as a `\` escape of at most 6 bytes. Every other character it writes as UTF-8, at most 4 bytes for one code point. The worst case of 6 bytes per code point in `client-contract sizes` assumes it. A reader refuses a frame past `FRAME_BYTES_MAX` whatever its content, so a writer that escapes more can write a frame no reader takes.
- A union carries its kind in a tag field: `type` for commands, events, and replies, `kind` for an author and for what a request asks, `state` for a task state, `answer` for a reply to a request, and `by` for how a request ended.
- A `Uint64` travels as a decimal string, because JSON numbers lose precision above 2^53.
- A `Timestamp` is RFC 3339 in UTC with one shape, which every decoder checks: `YYYY-MM-DDTHH:MM:SS`, an optional fraction of 1 to 9 digits after a dot, then `Z`. An offset (`+00:00` too), a lower case `t` or `z`, a space for the `T`, and a leap second are refused. The shape bounds each field (month 01 to 12, day 01 to 31, hour 00 to 23), not the calendar: `2026-02-30` has it.
- Every kind of frame fits `FRAME_BYTES_MAX` at its worst: every string full of control characters, 6 bytes each (a timestamp or an approval token, held to an ASCII shape, 1 byte each), every list and map full, every unknown member at its weight. `cargo run -p client-contract -- sizes` prints the worst case of each kind, and a test fails when one leaves less than 5% of the bound to spare (1,992,294 bytes). The largest are `requestRead` with 80 changed files at their worst, 1,983,352 bytes, and a full page of history, `messagesRead`, 1,956,767 bytes.
- Every string, list, and map has a bound, listed in `src/bounds.rs`. A decoder in every language refuses a value past it. Input past a bound is refused, never cut: the service denies a request whose command line (32,768), a path (4,096), or its list of paths (80) passes its bound, instead of showing the owner part of it. A message's text holds at most 16,384 code points: a client splits a longer text the owner writes into several messages itself, and shows the owner that it did. A string's bound counts Unicode code points, as JSON Schema's `maxLength` does, so 40 emoji fit a bound of 40 although they take 80 UTF-16 units. A map bounds its entries and the length of each key.
- An absent field and a `null` field are different things:
  - An optional field (an `Option` with `skip_serializing_if`) is absent when it has no value. A writer never sends it as `null`. A reader in every language takes `null` as absent, and writes it back absent.
  - A nullable field (an `Option` marked required) is always present and travels as `null` when it has no value.

### The scan

JSON parsers disagree at the edges. Before this rule, Rust read `"unread":100.99999999999999` as 101 while TypeScript and Dart refused it, TypeScript and Dart rounded `9007199254740991.4999999999999999999999` and `9.00719925474099149999e15` into range while Rust refused them, and TypeScript and Dart kept the last of two equal keys, so a lone surrogate in a value the second key overwrote never reached their checks. So no reader trusts its parser with a frame. It scans the frame's text once, before any typed decoding, and refuses the frame when:

1. its UTF-8 text is longer than `FRAME_BYTES_MAX` bytes;
2. it is not exactly one JSON value (RFC 8259), with only space, tab, line feed, and carriage return around and between its parts, so a byte order mark or a second value is refused;
3. an object or an array opens past level `FRAME_DEPTH_MAX` (32), the outermost value being level 1;
4. an object holds a key twice, compared after its escapes are read: `"a"` and `"\u0061"` are the same key;
5. a number has a fraction or an exponent (`1.0`, `1e0`), is `-0`, or lies outside -(2^53 - 1) to 2^53 - 1. No field of the contract holds anything but an integer, and every integer has one spelling;
6. a string or a key holds a lone surrogate: an escaped high surrogate (`\ud800` to `\udbff`) not followed at once by an escaped low one (`\udc00` to `\udfff`), or an escaped low surrogate not preceded at once by an escaped high one. A string in TypeScript or Dart is UTF-16 and can also hold a raw one, which is refused the same way. The rule holds in every string of the frame, a value a later key would overwrite included.

After the scan the language's own parser reads the text, and it has no choice left to make: no number to round, no duplicate to pick, no surrogate to keep or refuse. The same rule is written three times, in `src/frame.rs` and in the generator (`codegen/schema2code.mjs`), which emits it into the TypeScript and Dart packages.

`scripts/client-contract-differential.mjs` writes the differential set: frames that differ from a valid one only in the spelling of a number (in an integer field and in a member no one reads), in how keys and escapes are arranged (in values, keys, nested objects, overwritten values, and a known text field), in a string held to a shape (an approval token, a timestamp), or in their size and depth, each with what the rule and the shape say of it. The check runs all three decoders over it and fails on any frame where one of them disagrees with the rule.

### The stream

The rules are on `EventEnvelope` in `src/event.rs`, on `CommandEnvelope` in `src/command.rs`, and on the events and replies they name. In short:

- A connection starts with `hello`, which carries the client's contract version. The service answers `welcome`, with the newest and the oldest version it serves and the client's own `clientId`. A client older than the oldest gets `commandRejected` with `unsupportedVersion`, and the connection closes. A command before `hello` gets `helloFirst`.
- Every command gets exactly one reply, on the connection that sent it, with its `commandId`: the read it asked for, `commandAccepted` (applied now, or `alreadyApplied` for a resend), or `commandRejected` with a reason from a closed set. Only `busy` invites sending the same envelope again, and the service records nothing for it. A command id is random, at least 22 characters, and remembered per client for at least 24 hours. The service checks that least length and answers `invalid`; the schema does not carry it, because version 1 recorded commands with shorter ids that every decoder still reads.
- A frame the service cannot decode, by the scan or by the types, gets no reply: the service never answers by a command id it read from a frame it refused. It closes the connection, with the reason `undecodableFrame`. The client must not send the same bytes again, on that connection or a later one.
- Events are the space's history, the same on every connection, numbered by `seq`. Replies are not: they have no `seq`. A reply that reads the state (`stateRead`) or a page (`messagesRead`) carries a `position`: every event sent before it on that connection is at or below it, every event after it above.
- `readState` replaces what the client holds and sets the last `seq` applied to its `position`. A page read (`messagesRead`) leaves the last `seq` applied: every event at or below the page's `position` arrived before the page, and every event after it is above. An event at or below the last `seq` applied is ignored, which covers a new connection that repeats what the old one delivered. A `seq` can skip numbers, and a skip alone never means a loss.
- The newest page replaces the history the client holds. An older page, read with `before`, goes in front of that message, in place of anything held before it. A client that no longer holds the `before` message when the reply arrives (a `stateRead` dropped its pages, or a newest page replaced them without it) drops the reply.
- The one loss signal is an event that cannot apply: a piece of text past the end of what the client holds, a finish whose length differs, or a bot, channel, or request the client should hold and does not. The client then reads the channel's newest page again, or the state.
- A message a bot writes arrives as `messageCreated` in state `writing`, grows with `messageAppended`, whose `offset` says where its text goes, and ends with `messageFinished` or `messageFailed`, which carry the whole length. A repeated piece, a second finish, and a finish after a failure are ignored.
- The home screen shows each channel's newest message that is not being written. `channelPreviewChanged` replaces it, without the client holding any page.
- A request is read whole with `readRequest`, and never changes. Its approvals and its refusals are apart: a client offers an approval only when it knows the request's kind and shows all of it. `botRequestResolved` names the client that answered by its `clientId`, and every client removes the request however it ended.
- The `requestRead` reply carries an `approvalToken`: opaque to the client, 22 to 128 characters of base64url, made by the service for that request, that client, and that read. An answer that approves (`approveOnce`, `approveForSession`, `reply`) must carry the token of a read this client received; a refusal carries none. An approval without one does not decode. One whose token the service did not make for this request and this client gets `notShown`. The token proves that the service sent the full request to that client. It does not prove that a person read it: what the client shows, and whether the owner looked, the service cannot see.
- An answer the service does not apply gets the first reason that holds: `requestEnded` once the request no longer waits, whether it offered the answer or not; then `notOffered`; then `notShown`.
- `dismissAway` dismisses the notice after time away for every client: `awayDismissed`, and the state says `dismissed`.

`sequences/` holds recorded runs of this, which Rust, TypeScript, and Dart replay. `reconnect_mid_stream` has an expected state written by hand: a piece of a message before and after its page, a lost connection, a repeated event, a late answer, a busy retry, and a second state read after a lost event. `older_page_after_state` has one too: the newest page held, an older page asked, an event lost, the state read again, and the older page's reply arriving after the client no longer holds its anchor, which it drops. `approve_with_token` has one as well: an approval with a token another client read (`notShown`), an approval with the token of the client's own read (accepted), and an answer the ended request never offered (`requestEnded`). `lost_piece` takes its expected state from the Rust replay.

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

   No version adds a field to a member of `RequestDetail`, required or optional, nested or not: a new need is a new member. An older client ignores the field it does not know, shows the member without it, and the owner could approve what was never shown. A new member reaches that client as unknown, and it offers only refusals. The test `no_version_adds_a_field_to_a_request_detail` holds each member's fields to the oldest recorded version that has it.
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

The three decoders read a frame by the same scan and the same types, so they take the same frames:

- Every input in `must-reject/` is refused by all three.
- On the differential set, each takes exactly the frames the scan's rule takes.

Both sets are inputs, not a proof. A reader that is not one of these decoders must apply the same scan to the frame's text before it parses it.

## What the checks leave open

- A request whose detail is of a kind the client does not know still carries its `approvals` in the decoded value: the type does not remove them. The client must offer only the refusals, and the service answers an approval of it `notShown`.
- Two tabs of one browser that share its storage can share one `ClientId`. The service cannot tell them apart, and a resolution that names that id names both.
- The three replays of `sequences/` (`sequences.rs`, `replay.ts`, `replay.dart`) were written by one author, so their agreement can share a misreading of the rules. The expected states written by hand, of `reconnect_mid_stream`, `older_page_after_state`, and `approve_with_token`, are the check that does not come from a replay.
- The Dart checks ran on the Dart VM only. Compiled to JavaScript or WebAssembly, a Dart `int` is a JavaScript number, and none of the Dart decoding has run there.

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
| Branded string id | TypeScript `string & { __brand }`, Dart extension type, with a `maxLength`, and optionally a `minLength` and a `pattern` from the generator's list of shapes (`BRAND_PATTERNS`), each checked by the decoders |
| Open enum of camelCase strings | literal union with an unknown case |
| Open union tagged by one field | sum type with an unknown case, whose member carries `x-maxDepth` and `x-maxWeight` |
| `x-frame` at the top: `maxBytes`, `maxDepth` | exported constants, and the scan of a frame's text |
| `x-roots` at the top | a root reads a frame's text: `decodeX(text)` in TypeScript, `X.fromText(text)` in Dart |

Each shape lists the keywords it may hold. Any other keyword stops generation, wherever it appears. It refuses:

- A string, a list, or a map without its bound: a plain `String`, `Vec`, or `BTreeMap` in Rust.
- A closed enum or union, and an unknown member without `x-maxDepth` and `x-maxWeight`.
- A 64-bit integer that is not a `Uint64`, and floating point numbers.
- A `minimum` or `maximum` that narrows an integer's format, such as `#[schemars(range(min = 1))]`.
- A `format` on a string, a `minLength` or a `pattern` on a string that is not a branded type, a `pattern` outside the generator's list of shapes, and any keyword beside a `$ref`.
- A field that may be absent but is not an `Option`, as `#[serde(default)]` on another type makes it.
- An inline object.
- A union member without exactly one required camelCase tag, a tag or an enum value that appears twice, and a struct that is a member of two unions.
- A struct used both as a union member and as a field.
- A doc comment with a carriage return, a line separator, or another control character. It would end a Dart doc comment early.
- A type name that another generated type also takes (`ShapeDot`, `ColorUnknown`, `ColorKnown`), or that the generated code or its language uses (`Error`, `Object`, `Map`, `ContractDecodeError`, ...).

In Dart, a field or an enum value named like a Dart keyword or a member the class already has (`default`, `hashCode`, `noSuchMethod`, `toJson`, and for an enum value `values`, `index`, `name`) gets a trailing `_`. No contract name has an `_`, so the new name cannot collide with another.

If you need a new shape, add it to the generator together with a test in `codegen/schema2code.test.mjs`.
