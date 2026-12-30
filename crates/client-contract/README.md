# client-contract

The wire contract between the FoldBots service and its clients: the commands a client sends, the events it receives, and the HTTP bodies by which a device gets in.

The Rust types in `src/` are the source of truth. Everything else is generated from them and committed:

| Path | What it holds |
|---|---|
| `src/` | The contract types, the glossary (in `lib.rs`), and `CONTRACT_VERSION` |
| `schema.json` | The JSON Schema, emitted by schemars from the Rust types |
| `golden/v<N>/` | The fixtures recorded for each contract version, with a `manifest.json`. Two frames of `golden/v4` stand for their shape only: see [A correction to version 4](#a-correction-to-version-4) |
| `must-reject/` | Inputs every language must refuse, written by hand, with a `manifest.json` |
| `sequences/` | Recorded runs of the stream, each with the state a client holds at its end, written by `write` from `src/bin/client-contract/sequences.rs` |
| `cases.json` | The rules no frame carries, as cases written by hand: which texts are blank, each close reason with its code, which devices are left when one is removed, which have an author the list does not hold, what a client says of a link that ended while it was away, what it does with the answer to `makeDeviceLink`, which commands it may send to a service, which bots answer a message, which folders a page holds, what the owner can press on the page of updates, and how many bots a change of version stops |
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
4. **Round trip and compatibility.** TypeScript and Dart decode and re-encode every fixture of every recorded version. Then `client-contract verify` compares their output with Rust's. It also checks that each language refused every input in `must-reject/`, and prints the counts per language. Then the three languages read the differential set (see [The scan](#the-scan)), and `client-contract differential` fails unless each takes exactly the frames the rule takes. Last, `check/replay.ts` and `tool/replay.dart` replay every sequence in `sequences/` with the rules below and must reach the state it expects, and `check/cases.mjs` and `tool/cases.dart` must agree with every case of `cases.json`, as `tests/integration/cases.rs` does in Rust.

## The wire

- The wire format is JSON with camelCase field names. A frame is UTF-8 text, without a byte order mark, of at most `FRAME_BYTES_MAX` bytes (2 MiB). A reader refuses a byte that is not UTF-8 instead of replacing it. A Dart reader that decodes bytes with `utf8.decode` checks for the mark first, because that decoder drops it.
- A client sends `CommandEnvelope`s and reads `ServiceFrame`s: an `EventEnvelope`, which has a `seq`, or a `ReplyEnvelope`, which has a `commandId`. A frame with both keys or neither is refused.
- Every root is read from a frame's text, never from a value a JSON parser made: `from_text` in Rust, `decodeCommandEnvelope(text)` and `decodeServiceFrame(text)` in TypeScript, `CommandEnvelope.fromText` and `ServiceFrame.fromText` in Dart. Each scans the text first, by the rule below, then parses it, then decodes the types. The five HTTP bodies are roots too, read the same way (see [Getting in](#getting-in)).
- A writer escapes only what JSON requires: `"`, `\`, and the control characters U+0000 to U+001F, each as a `\` escape of at most 6 bytes. Every other character it writes as UTF-8, at most 4 bytes for one code point. The worst case of 6 bytes per code point in `client-contract sizes` assumes it. A reader refuses a frame past `FRAME_BYTES_MAX` whatever its content, so a writer that escapes more can write a frame no reader takes.
- A union carries its kind in a tag field: `type` for commands, events, and replies, `kind` for an author and for what a request asks, `state` for a task state, `kind` for what a task came from, `how` for how a task ended, `kind` for when a routine runs, `state` for whether it does, `kind` for how far a run came, `answer` for a reply to a request, `by` for how a request ended, `how` for how a device's link ended, and `kind` for how a bot's folder is chosen.
- A `Uint64` travels as a decimal string, because JSON numbers lose precision above 2^53.
- A `Timestamp` is RFC 3339 in UTC with one shape, which every decoder checks: `YYYY-MM-DDTHH:MM:SS`, an optional fraction of 1 to 9 digits after a dot, then `Z`. An offset (`+00:00` too), a lower case `t` or `z`, a space for the `T`, and a leap second are refused. The shape bounds each field (month 01 to 12, day 01 to 31, hour 00 to 23), not the calendar: `2026-02-30` has it.
- Every kind of frame fits `FRAME_BYTES_MAX` at its worst: every string full of control characters, 6 bytes each (a timestamp or an approval token, held to an ASCII shape, 1 byte each), every list and map full, every unknown member at its weight. `cargo run -p client-contract -- sizes` prints the worst case of each kind, and a test fails when one leaves less than 5% of the bound to spare (1,992,294 bytes). The largest are `requestRead` with 80 changed files at their worst, 1,984,602 bytes, a full page of history with 4 removed bots beside it, `messagesRead`, 1,987,599 bytes, and `stateRead`, 1,986,316 bytes. `update` in a state has a bound of its own, `UPDATE_BYTES_MAX` (16,000 bytes), so what a later version adds to it cannot take the room of the rest. A `Message` is what has the least room left: a page holds 16, so a field added to it may take about 293 bytes at its worst in each before `messagesRead` passes the 1,992,294. A later version that needs more makes the page shorter, or says it elsewhere.
- Every string, list, and map has a bound, listed in `src/bounds.rs`. A decoder in every language refuses a value past it. Input past a bound is refused, never cut: the service denies a request whose command line (32,768), a path (4,096), or its list of paths (80) passes its bound, instead of showing the owner part of it. A message's text holds at most 16,384 code points: a client splits a longer text the owner writes into several messages itself, and shows the owner that it did. A string's bound counts Unicode code points, as JSON Schema's `maxLength` does, so 40 emoji fit a bound of 40 although they take 80 UTF-16 units. A map bounds its entries and the length of each key.
- A text is **blank** when it holds nothing but the characters of `BLANK` (`src/blank.rs`): the 25 that Unicode gives `White_Space`, and U+FEFF. The empty text is blank. `is_blank` in Rust and `isBlank` in TypeScript and Dart read that one list, which the schema carries as `x-blank`; a language's own `trim` takes a different set (Rust's leaves U+FEFF, JavaScript's leaves U+0085). The service answers `invalid` to a blank message, bot name, or required answer in the owner's own words. It is the service's check: a decoder takes a blank text, so that the client gets an answer and not a closed connection.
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

`scripts/client-contract-differential.mjs` writes the differential set: frames that differ from a valid one only in the spelling of a number (in an integer field and in a member no one reads), in how keys and escapes are arranged (in values, keys, nested objects, overwritten values, and a known text field), in a string held to a shape (an approval token, a timestamp, a folder's path or name), or in their size and depth, each with what the rule and the shape say of it. The check runs all three decoders over it and fails on any frame where one of them disagrees with the rule.

### The connection

The rules and their constants are on `src/connection.rs`. The schema carries the client's as `x-connection`, so TypeScript and Dart export them.

- **Who a client is.** A client draws a key once, keeps it, and offers two subprotocols on every connection: `foldbots`, and `foldbots.key.` followed by the key, 22 to 128 characters of base64url. The service answers with `foldbots`. Alone the key is an identity, not authentication: it tells one client from another, and until the service asks for a credential it takes any key it never saw. For a browser authorised on the loopback it is also half of the credential: a browser sends a cookie to every port of the computer, so the service asks for the cookie and for the key it was authorised with.
- **Where a credential goes.** In the headers of the HTTP upgrade, of `POST /session`, of `POST /file` and of `POST /upload`: a cookie from a browser, `Authorization: Bearer` from an app. Never in `hello`, nor in a subprotocol. A script cannot read the browser's cookie, which is `HttpOnly`, so a page could not write it in `hello`, while the browser sends it with the upgrade by itself. `hello` comes after the service gave the connection a place, so strangers who never say it could hold every place. Servers and proxies log subprotocols, and `Cookie` and `Authorization` are the headers made for credentials. (The key does travel in a subprotocol, but where it is half of a credential no proxy stands in between.) It goes in no second place, which would make two sources of one truth. No frame of the contract carries it.
- **Whether the other side is there.** A client that heard nothing for `PING_AFTER_MS` (10 seconds) sends the command `ping`, and gives the connection up when no frame arrives for `GIVE_UP_AFTER_MS` (15 seconds) after it. So a silent network is noticed within 25 seconds. Every frame counts, and one ping waits at a time. The rule is a command because a page can neither send a WebSocket ping nor see one. A page hears of a frame only when all of it arrived, so a long one on a slow network looks like silence: after a connection given up for silence, the client waits twice as long on the next, up to `GIVE_UP_AFTER_MAX_MS` (240 seconds), until a ping is answered within the first 15 again, and unless a ping was answered in time on that connection, it counts as one that failed when the client decides how soon to connect again. The other way, the service sends a WebSocket ping after 30 seconds without a byte to or from the client, and closes with `silent` after 30 more. Every WebSocket client answers it without the program's help, one in a hidden tab included, whose timers a browser slows to one a minute.
- **Why the service closed.** The close frame carries a reason from an open set, `CloseReason`, and a code that follows from it. `tooManyConnections` is a refusal the service makes after it took the upgrade, only so that it can say why:

| Reason | Code | What a client does |
|---|---|---|
| `undecodableFrame` | 1007 | Never sends the same bytes again |
| `unsupportedVersion` | 1008 | Needs an update |
| `helloTimeout` | 1008 | Connects again |
| `slowReader` | 1013 | Connects again and reads the state |
| `goingAway` | 1001 | Connects again |
| `tooManyConnections` | 1013 | Says that another tab must close |
| `silent` | 1008 | Connects again |
| `deviceRemoved` | 1008 | Drops everything it holds of the space, and stops connecting. A new link lets it in again |

A browser cannot tell these apart, because it gives a page code 1006 and no reason for each, so that no page can probe a network: the service is down, the network is gone, the service refuses the `Host` or the page's origin (HTTP 403, before the upgrade), the key is malformed, or too many refused connections are being told why at once and the rest get a plain HTTP 503. A client says of all of them that it cannot reach the service. One case it can tell apart, from version 4 on: a device that is not authorised, or no longer. A client sends `POST /session` when it loads, and after a connection that failed before it opened, and a 401 says so (see [Getting in](#getting-in)).

### Getting in

A device is authorised by a link that works once: `<address>/pair#<code>`. The code stands after the `#`, which a browser never sends to a server. The device sends it in a body, before it opens the WebSocket. The types are in `src/entry.rs`. A body is no frame and has no envelope, but it is read from its text by the same scan.

| Request | Body | Answer |
|---|---|---|
| `POST /pair` | `PairRequest`: the link's `code`, the device's `name`, its `key` | 200 with `PairAnswer`: the `clientId`, and the `token` only for a request without an `Origin`, which is an app. A browser gets a cookie |
| `POST /session` | `SessionRequest`: the `key` | 204 without a body, and the credential is renewed |
| `POST /file` | `FileRequest`: the `key`, and the `fileId` | 200 with the bytes, always as `application/octet-stream`. 404 when there is no such file, or it is gone. See [Files in a message](#files-in-a-message) |
| `POST /upload` | The `key`, and the `bytes` of a picture in base64: see `src/file.rs` | 200 with an `AttachmentRef`. 413, 415 and 507 say why the picture is not kept. See [Pictures of the owner](#pictures-of-the-owner) |
| One of them, refused | | `EntryRefused` with its `reason`, from an open set, and the HTTP status that reason has (`src/entry.rs`). Three are refused by the status alone: 403 for the `Host` or the `Origin`, before the body is read; 413 for a body that is too long, as soon as the service knows that it is; 503 when too many requests wait or the service could not hear this one through, which may come after the whole body was read |

- A device that got no answer from `/pair` sends the same body again, and gets a new credential in place of the first while the link has time left. Only while it is still authorised: once it was removed, the answer is `linkUsed` and no credential is made.
- Only a 401 from `/session` says that the device is not authorised. Any other answer, and none, says nothing of the device: a client does not ask for a new link on a 503.
- A device not used for 90 days is forgotten, and `/session` says `deviceExpired`. What it authorised stays, as after a removal: see `addedBy` in [The stream](#the-stream).

- A code is exactly 22 characters of base64url (16 random bytes), and a token exactly 43 (32 random bytes). A decoder refuses another length.
- `DeviceLinkCode`, `DeviceToken`, `ClientKey`, and `ApprovalToken` have a `Debug` that shows nothing of them, and so does a union member the build does not know. So do `FolderPath`, `FolderName`, and `NewFolderName`, which name a folder of the owner's (`tests/integration/bots.rs`). No error of a `from_text` in Rust shows a text it found (`tests/integration/devices.rs`). What that does not cover: a secret written in a field of text (a device's name, say), in an id (`commandId`, `clientId`, `linkId`), or as an unknown value of an enum is that field's own value, and `Debug` shows it. In TypeScript and Dart they are strings at run time: a client does not print them, nor an object that holds one.

### The stream

The rules are on `EventEnvelope` in `src/event.rs`, on `CommandEnvelope` in `src/command.rs`, and on the events and replies they name. In short:

- A connection starts with `hello`, which carries the client's contract version. The service answers `welcome`, with the newest and the oldest version it serves and the client's own `clientId`. A client older than the oldest gets `commandRejected` with `unsupportedVersion`, and the connection closes. A command before `hello` gets `helloFirst`.
- Every command gets exactly one reply, on the connection that sent it, with its `commandId`: the read it asked for, `commandAccepted` (applied now, or `alreadyApplied` for a resend), or `commandRejected` with a reason from a closed set. Only `busy` invites sending the same envelope again, and the service records nothing for it. A command id is random, at least 22 characters, and remembered per client for at least 24 hours. The service checks that least length and answers `invalid`; the schema does not carry it, because version 1 recorded commands with shorter ids that every decoder still reads.
- A frame the service cannot decode, by the scan or by the types, gets no reply: the service never answers by a command id it read from a frame it refused. It closes the connection, with the close reason `undecodableFrame`. The client must not send the same bytes again, on that connection or a later one.
- Events are the space's history, the same on every connection, numbered by `seq`. Replies are not: they have no `seq`. A reply that reads the state (`stateRead`) or a page (`messagesRead`, `endedRequestsRead`, `removedBotsRead`) carries a `position`: every event sent before it on that connection is at or below it, every event after it above.
- `readState` replaces what the client holds and sets the last `seq` applied to its `position`. A page read (`messagesRead`) leaves the last `seq` applied: every event at or below the page's `position` arrived before the page, and every event after it is above. An event at or below the last `seq` applied is ignored, which covers a new connection that repeats what the old one delivered. A `seq` can skip numbers, and a skip alone never means a loss.
- The newest page replaces the history the client holds. An older page, read with `before`, goes in front of that message, in place of anything held before it. A client that no longer holds the `before` message when the reply arrives (a `stateRead` dropped its pages, or a newest page replaced them without it) drops the reply.
- The one loss signal is an event that cannot apply: a piece of text past the end of what the client holds, a finish whose length differs, or a bot, channel, or request the client should hold and does not. The client then reads the channel's newest page again, or the state.
- A message a bot writes arrives as `messageCreated` in state `writing`, grows with `messageAppended`, whose `offset` says where its text goes, and ends with `messageFinished` or `messageFailed`, which carry the whole length. A repeated piece, a second finish, and a finish after a failure are ignored. `messageFailed` says why in its `reason`, from an open set, and the message keeps it as its `failure`, so a page read later says it too.
- The state says whether the space is full (`spaceFull`), and `spaceFullChanged` says when that changes. While it is full the service takes no text and no new request from a bot, and no message from the owner: `postMessage` gets `commandRejected` with `spaceFull`. A client says so before the owner writes, and keeps the text of a message that was refused. Reading, answering, and marking as read still work, and no message is needed to make room.
- The home screen shows each channel's newest message that is not being written. `channelPreviewChanged` replaces it, without the client holding any page.
- A request is read whole with `readRequest`, and never changes. Its approvals and its refusals are apart: a client offers an approval only when it knows the request's kind and shows all of it. `botRequestResolved` names the client that answered by its `clientId`, and every client takes the request off the ones that wait, however it ended.
- A request's summary carries its `kind`, from which a client writes the heading in its owner's language, and its `place`: the message after which the bot asked, null when the channel had none. The place never changes. `title`, the heading in English, stays for version 2 clients. The words in `summary` and `reason` are the bot's own, and a client shows them as such.
- A request of kind `questions` can carry `recommended`: the one option, of one of its questions, that the bot recommends. The client sets it apart and chooses nothing for the owner. The service drops the mark, and keeps the request, on every kind whose answer cannot be undone: `runCommand`, `readFiles`, `changeFiles`, `appPermission`, and `appAccess`. The service keeps that list, and a new kind is on it until this says otherwise.
- A bot's `job` is what it does, in a word or two of its owner's ("Invitations"), and a client shows it before the name. `role` stays the longer line. The service sees to it that a `job` is one line and not blank.
- The requests of a channel that ended are read in pages, with `readEndedRequests`: each as it was, with how it ended. They have pages of their own because a page of messages is full at its worst, and because between two messages there can be more of them than one frame holds. The newest page replaces what the client holds of them, an older one goes in front of its `before`, and `botRequestResolved` adds one, in the order they were opened. While the page held says `hasOlder`, a request opened before its first one is not added: it comes later, with the older page. In front, it would be the next `before`, and what lies between would never be read. A client sends this only when `welcome` says version 3 or later.
- The `requestRead` reply carries an `approvalToken`: opaque to the client, 22 to 128 characters of base64url, made by the service for that request, that client, and that read. An answer that approves (`approveOnce`, `approveForSession`, `reply`) must carry the token of a read this client received; a refusal carries none. An approval without one does not decode. One whose token the service did not make for this request and this client gets `notShown`. The token proves that the service sent the full request to that client. It does not prove that a person read it: what the client shows, and whether the owner looked, the service cannot see.
- An answer the service does not apply gets the first reason that holds: `requestEnded` once the request no longer waits, whether it offered the answer or not; then `notOffered`; then `notShown`.
- The state holds the owner's `devices`, at most 32, and `devicesChanged` replaces the list whole: when one is added, removed, noticed, or forgotten after 90 days without use, and when the service writes when one was last seen, at most once an hour for each. A device is the client: its `clientId` is the one `welcome` told it and the one `botRequestResolved` names.
- Any authorised device may let another in. `makeDeviceLink` is answered with `deviceLinkMade`: the link's `linkId`, its `code`, when it ends, and the service's outside `address` when it has one. That reply goes only to the connection that asked, and it is the one frame that ever holds a code. The service keeps none, so a resend is answered `alreadyApplied` without it, and a client that lost the reply makes another link. An older reader never meets the reply, since only its command brings it.
- One link is open at a time. A new one ends the one before, whether a device or the computer's command made either. `deviceLinkEnded` says how a device's link ended: `used`, with the new device, after the `devicesChanged` that lists it; `expired`; `cancelled`, by `endDeviceLink` or because its maker was removed; or `replaced`. Every client gets the event, which holds only the `linkId`: the one that made the link knows it, and the others ignore it. A client that was away reads `openLinkId` in the state: a link it shows that is not there is over. It was used if the list has a device whose `addedBy` is this client and that was not in it when the link was made, and every device whose `addedBy` was this client then still has it. The list to compare with is the one the client holds when `deviceLinkMade` arrives, after it has read the state on that connection. If one of those is gone, a device it let in may have passed to this client without using the link, and nothing in the list tells the two apart. Tabs that share a `ClientId` are one client here, and a device let in by another tab's link meets both conditions: a client that cannot rule that out says only that the link is over. Unless both hold, the client says only that the link is over, and not that nobody used it: a device the list had already may have used it to be authorised again, and it keeps its `clientId`. `cases.json` holds what a client says of such a link.
- A link is refused with `tooManyDevices` when there are 32 devices, and with `busy` when the device made 10 in the last minute. A link that arrives after the owner closed the place where it would stand is ended with `endDeviceLink`. Once that place is closed, a client that sends a `busy` command again by itself also stops doing so with this one. If the reply was lost and nobody waits for the link, the client does nothing: that link stays open until its time, which is harmless, because its code reached no one. `cases.json` holds what a client does with each answer.
- `removeDevice` removes the device it names, and no other. `devicesRemoved` names that one alone, `devicesChanged` gives every client the list without it, and its connections close with `deviceRemoved`. Any device may remove another, its own author included, and may remove itself: it may then hear the close reason alone. The last device can remove itself too: the list is then empty, and only the computer's command lets a device in. Before it sends this, a client can show the devices whose `addedBy` is that one: they stay, and after the removal the list no longer tells them apart.
- `addedBy` says where a device stands, for the owner to see: under its author, whose link authorised it, and once that one left the list, under the author's own author. It is absent when the computer's own command authorised the device, or when every device above it left. By this alone the list does not tell a device that moved up from one its author let in, so a client words it as where the device stands, not as proof of who let it in. From version 5 `authorRemoved` tells: it is true once the device that let this one in left the list, whether the owner removed it or the service forgot it after 90 days without use. In both, `addedBy` no longer names the one that authorised this device: it names the device this one passed to, or none. It stays true when the one that left comes back by a new link. Nothing is computed from it for a removal. When a device leaves the list, removed or forgotten, those it authorised stay and pass to its own author: `addedBy` moves up to it or goes absent, and `devicesChanged` says so. A removal changes nothing in another device but its `addedBy` and its `authorRemoved`: a notice not yet dismissed stays. A device the list still has, let in again by a link, keeps its `addedBy`, so no list can loop. A client shows an `addedBy` that names no device in the list as unknown, and one that follows `addedBy` visits each device once, so that even a list that loops comes to an end, and still shows every device. The service sends neither. `cases.json` holds the list each removal leaves, which authors are unknown, and a list that loops.
- A device that is not yet `noticed` has a notice on every other device. `noticeDevice` dismisses it for all of them. A device that names itself gets `invalid`, and the service may answer the same to another it does not let dismiss this one: the client keeps the notice, and says to dismiss it on another device. Today every other device may, the one that authorised it included, because almost every device descends from the computer and barring those above would leave notices nobody can dismiss. So a stolen device can authorise another and dismiss its notice. That is a limit: removing the first leaves the second, which then stands under the first's own author, and the owner has to remove it by itself.
- `dismissAway` dismisses the notice after time away for every client: `awayDismissed`, and the state says `dismissed`.

### Bots, channels, and spaces

What version 5 adds: the owner makes, edits, pauses, and removes bots from the app, and makes channels and spaces. The rules are on each command in `src/command.rs`, on `src/bot.rs`, and on `src/folder.rs`. In short:

- **What a service does.** `stateRead.abilities` lists the parts of version 5 that work now. A client shows the rest closed. It sends a command of version 5, or a value or a field one of them brought, only when `welcome` says 5 or later and the state lists the `Ability` it takes; otherwise the service answers `notOffered`. `noticeBots`, `readFolderNotices`, `readRemovedBotNotices`, and the `to` of a message take no ability. A command of version 6 follows the same rule with 6 in place of 5, one of version 7 with 7, and one of version 8 with 8. `cases.json` holds what a client may send.
- **Folders.** A folder is named from the owner's home on, as in `Projetos/cartazes`, and never by its real path: `FolderPath` and `FolderName` refuse a leading `/`, an empty name, `.`, `..`, and a NUL, in every language. They count characters, and take a character that only looks like a `/`: the computer refuses a name too long in bytes, and nobody normalises one. `readFolders` lists the folders inside one, by pages of 96, each with what the owner can do with it (`free`, `holdsBot`, `openOnly`, `takenByBot`) and whether it is a git project. The list leaves out what the owner may not see there without saying so, and a hidden folder is refused with `notAllowed` whether it exists or not. `FoldBots` is the first folder of the home, also before it exists. It is not repeated at the place of its name, and is never what the next page is asked `after` (`folderPages` in `cases.json`). A folder of the first level can be opened, and not chosen (`topFolder`).
- **A bot's folder** is a `FolderChoice`: `fresh`, a new one in `FoldBots`, whose name gets a number when it is taken; `make`, a new one at a path; or `use`, one that exists, where the bot works on the owner's own files.
- **The notice of a folder.** Whoever holds an authorised device can put a bot in any ordinary folder and read it. So a bot put in one that existed carries a `folderNotice`, with the device, the time, and the last name of the folder, on every other device until one of them sends `noticeBots`. Whoever holds the device must not be able to make it go away, so:
  - **A notice is never replaced.** The service keeps those of a bot in the order they happened. The wire shows the oldest that was not dismissed, and in `waiting` how many wait behind it. A bot has at most 20: at that, the service refuses another folder that exists with `noticesFull`, and a folder made for the bot still works.
  - **A dismissal names the notice the owner saw**, by the bot and the `noticeId`. The service dismisses it only while it is the one shown, and answers `alreadyApplied` when it dismisses none, so a command sent again hours later never takes away what nobody saw. `botChanged`, or `botRemoved` for a removed bot, then carries the next notice, or none. A device that names its own gets `invalid`, and nothing is dismissed. A client with more than 50 to dismiss sends several commands.
  - **It outlives the bot.** A removed bot keeps its notices. Those of bots removed before the 30 the state holds come in `removedBotNotices`, the last 4, each with the bot's name and face, and `olderRemovedBotNotices` says that there are more, which `readRemovedBotNotices` reads by pages of 20. A client reads them all at once: the first page before the first bot of `removedBotNotices`, and each other before the first bot of the page that came last.
  - **A client shows every notice it is told of**, on a bot, on a removed bot, or apart from one, once for each bot. With `waiting` above zero it offers to show the others, which `readFolderNotices` reads: every notice of one bot, live or removed, the oldest first. Every device may read them, and to read dismisses nothing. The device that left the one shown shows it only while others wait behind it, and says to dismiss it on another device: without the read it would not learn in which folder another device put the bot after it.
- **Making again.** `makeBot`, `makeChannel`, and `makeSpace` are answered whole again to a resend, with the ids of what was made. A client that lost the answer sends the same envelope, and never makes a second bot.
- **The computer.** `readFolders`, `makeBot`, `removeBot`, and an `editBot` with `folder` or `publishes` ask the computer, and are answered within 20 seconds. `computerUnreachable` means that nothing changed. `computer` in the state and `computerChanged` say whether it is in reach.
- **A removed bot** leaves `bots`, and its conversation leaves `channels`, with `botRemoved`. A client keeps the pages it holds of the conversation, still reads it, and writes nothing there. The state holds the 30 removed last, and `readRemovedBots` reads the ones before by pages of 20. `botRemoved` comes again when a notice of the bot is dismissed: a client that does not hold the bot as removed leaves it out, because it comes with an older page. A page of a channel names in `removedBots` those that wrote in it, at most 4, and ends sooner when there would be more. A page of ended requests does the same for those that asked, because one can have asked and written nothing, a page of tasks for those that have one there, and a page of routines or of runs for those a run was for.
- **Who answers.** A message in a channel is answered by the bots its `to` names, and by all of them when it is absent or empty. The client fills it from what the owner picked. The service never looks for a name in the text. `cases.json` holds who answers.
- **A bot written by hand** in a file on the computer says `madeInFile`. The app pauses it, renames it, and puts it in channels. It neither edits nor removes it, nor reads its settings: those commands get `madeInFile`.
- **Pages smaller than asked.** A page of 200 folders or of 50 removed bots would weigh more than the 40,000 an older reader keeps of a reply it does not know, and a state with 50 removed bots, or a page of history with every one of its 16 authors removed, would not fit a frame. That is where 96, 20, and 30 come from (`src/bounds.rs`). The 4 notices of a state and the 4 removed bots beside a page leave a later version room for a small field.

### Updates

What version 6 adds: the owner brings a newer version of FoldBots with a button. The rules are on `src/update.rs` and on the commands in `src/command.rs`. In short:

- **One value says it all.** `stateRead.update` holds the version that runs, the `phase` and `since` when, the `run` under way, the last look, the `offer`, how the `last` update ended, the one that was `left`, and the `notices`. `updateChanged` replaces it whole, and is the same for every device.
- **One yes goes all the way.** `startUpdate` makes the computer fetch the version, build it, and change to it as soon as it is whole. It waits for no bot, so no phase and no command is about waiting. `leaveUpdate` leaves it while the phase is `fetching` or `building`. The phase is then `leaving` until it ends. Once it is `changing`, that gets `updateChanging`.
- **Who began it, and when.** `run` has the device that began the update under way and the time, whichever notices wait and whether they were dismissed. `last` and `left` keep it after the end, so a device tells a failure of its own by `last.run.by.clientId`. Without `by`, somebody began it at the computer. `since` is of the phase alone, so a page counts from it how long the change takes, and never from the beginning of the update.
- **To leave an update names its run.** The same offer can be tried again, and a `leaveUpdate` that arrives late does not touch the new try.
- **An update that was left is told, and erases nothing.** `left` says which, who left it, and when. It stands beside `last`, so whoever begins an update and leaves it does not hide that the one before failed or went back. `last` gives way only to an update that ends another way, because that one is what is true of the version now.
- **Why an offer needs the computer.** `needsComputer` is a reason, and absent when a client can start the update. The computer can know it from the look on. Only `historyChanged` comes with a warning: somebody else may have done it.
- **No client chooses a version.** An `offerId` says which offer the owner saw. One that is not the offer shown now gets `offerGone`, and nothing is brought. A command of an update holds its type and at most one id. A reader ignores a field it does not know, so a command that carries another field as well decodes, and the field is gone: `tests/integration/update.rs` checks that with every name of a field the contract has.
- **What the owner reads is short and plain.** An offer holds at most 5 sentences of 200 characters, and `moreChanges` counts the others. A client shows them as text, with no markup and no link. A problem is a word from an open set, never a line of a log.
- **The service goes away in the middle.** While the client holds `changing`, it says that FoldBots is changing version, and not that it has no connection. It connects again as always. The state then says how it ended, and a `versionId` that is not the one of the first state means that the page came with the version before, and has to load itself again.
- **The notices.** `startUpdate` leaves a notice, with the device and the time, before anything else happens. A device is shown the oldest that another device left, and only that one it may dismiss. Its own it is never shown, cannot dismiss (`invalid`), and is never held by. `notices` has the two that this takes: the oldest of all, and behind it the oldest of another device than that one's. A client shows the first that it did not leave. `waiting` counts all that wait behind that one, whichever device left them, the reader's own included. There is no most: a refusal like `noticesFull` would leave an owner with one device with no way to update. Notices go after 30 days.
- **`update` without the ability `updates`** is a service that tells its version and cannot bring another now. A client then offers nothing, and still loads itself again and shows the notices.

Two rules here are for the page, and no package implements them. Their statement is the test, in the three languages: `updatePages` in `cases.json` has what the owner can press in each phase, and `botsAtWork` how many bots a change stops. The client counts those in the bots it holds, by their activity, and those that wait for the owner apart. The number is of now, and the change comes minutes later: the client promises nothing about it.

#### What a service must do

No decoder checks these.

- Look only when a device asks, and at most once a minute.
- Write the notice before anything else happens. Keep it when the device that left it is removed, and for 30 days when nobody dismisses it.
- Compare an `offerId` with the offer it shows now, and do nothing else with it. It is a text a client wrote: `main` decodes as well as any other.
- Not change the offer while it is being brought, even when a newer version appears.
- Set `needsComputer` after three updates to one version that failed or went back. Those that were left do not count.
- Change `since` with each phase, and never the `at` of the run.
- Keep the ids and the answers of the commands across the change of version, so a `startUpdate` sent again hears `alreadyApplied` and starts nothing.
- Drop its connections when it loses its updater or finds it again. No event changes the abilities, so a connected client goes on showing the button until it reads another `welcome` and state, or a refusal tells it.
- Decide whether to bear `startUpdate` and `leaveUpdate` again and again: the contract does not bound them. A service may answer `busy` to `startUpdate`. Never to `leaveUpdate`: after `busy` a client sends the same command again by itself, and a leave that comes back later can find that the change began.
- Not remember a `computerUnreachable` as the answer to a `leaveUpdate` whose order stands at the computer. The update can still be left after it, so the same command sent again hears what came of it.
- Put no path, no address, and no line of a log in the sentences. The bound is only on their length.

One thing no service can close: a stolen device that lets a second one in can dismiss with it the notice of the first. It is so with the notices of folders today. The `run` in `last` still names the first.

### Tasks

What version 7 adds: the owner follows a long piece of work a bot does, and cancels it. The rules are on `src/task.rs`, on the commands in `src/command.rs`, and on `taskChanged` in `src/event.rs`. In short:

- **A message becomes a task** when the bot that answers it says its steps. The task runs in that conversation, where its answer and its requests are, as for every other message. A bot has at most one task that did not end in each channel.
- **One value says it all.** `taskChanged` holds the whole task and replaces the one the client has. `taskStateChanged`, of version 1, stays in the contract, and no service sends it.
- **`state` says where it is, and `outcome` how it ended.** `waiting`, `running`, `suspended` with a reason, or `finished`. Only a `finished` task has an `outcome`, and it never changes again. Of a state, a reason, an origin or an outcome that a client does not know, it says only what it is sure of: the text of each type tells what.
- **The state holds no task.** `readTasks` reads them by pages of 10, those that did not end apart from those that did, of one bot or of all. `readTask` reads one, with the text of the message that began it. A client drops what it holds at each `stateRead`, and reads the newest pages again.
- **The owner's answer.** A task `suspended` for `awaitingAuthorization` has its request among the open ones. One for `stepsLeft` has none: the owner writes in the conversation, and it goes on.
- **`cancelTask`** gets `alreadyApplied` for a task that was cancelled already, `taskEnded` for one that ended another way, and `taskNotFound` for one the service does not have.
- **A step is drawn by its own `doneAt`**, never by the `outcome`. Only a task whose origin is `message` promises that `done` leaves no step: one of another origin can end as `done` with 3 of 4.
- **`cancelled` is what the owner stopped**, by `cancelTask`, by removing the bot or taking it out of the channel, or in the engine's own app.
- **`saidWhy`** says whether the bot wrote a message in the try that failed. Absent, it is not known, and a client promises no message.
- **The title and the steps are the bot's words.** A client shows them as text, with no markup and no link, and never as something the service checked.

#### What a service must do with tasks

No decoder checks these.

- Give an `outcome` exactly when the `state` is `finished`, and change nothing of the task after it.
- Refuse a blank title and a blank step from the bot.
- Keep at most one task that did not end for a bot in a channel.
- Order those that did not end by when they were created, and those that did by when they ended, with one order for equal times, so that a page holds none twice.
- Change `since` with each `state`, and never `createdAt`, `origin` or `messageId`.
- End as `cancelled` the tasks of a bot that is removed, or taken out of the channel, before it says so of the bot or the channel. The tasks of a channel that is removed go with it.
- Say `done` of a task whose origin is `message` only when the bot left no step undone. One that stopped with steps undone is `suspended`.
- Name in `removedBots` each removed bot of a page of tasks, once, and end the page sooner, with fewer tasks and `hasOlder`, when there would be more than 4. `taskRead` names the one of its task.
- Make `attempt` grow for a new try only, and not when the bot goes on after a wait on the usage limit or on the computer. It is not the `Turn.attempt` of the engine port, which grows with every `GoOn` and never repeats: a service keeps both, and never sends that one.

### Routines

What version 8 adds: a bot works by itself at the times the owner chose. The rules are on `src/routine.rs`, on the commands in `src/command.rs`, and on the three events in `src/event.rs`. In short:

- **A routine is a plan and a state.** The plan is what the owner writes: a name, a text, a bot, a conversation, and a schedule. It travels whole, and `changeRoutine` names the `revision` the owner saw, so two devices never write over each other in silence. The state is `active`, or `paused` with a reason.
- **The schedule holds the time of a clock on a wall**, with the name of its time zone, and never an offset. `nextAt` says the moment it comes to. A client shows a schedule of a kind it does not know as one it cannot tell, and does not offer to edit it.
- **A run is one time the routine ran, or should have.** It is `waiting`, it `began`, or it `didNotRun` and says why. Its `dueAt` never changes and orders the runs.
- **At most once a day.** By its schedule a routine begins at most once per day of its zone, whatever the owner changes that day. `runRoutine` does not count, and does not use up the day. `nextAt` is the first time of the schedule still ahead on a day it did not begin on, and is absent while the routine is paused or its schedule has no next time.
- **A missed time runs once.** When the computer is back, the latest time that passed runs, late, and says so in `lateWhy`, however many days went by. Each one before is a run that `didNotRun`. The late one uses up the day it begins on.
- **The open run is never lost.** A routine has at most one run that waits or did not end. It is the `lastRun`, or `openRun` when later times passed over it, and never both. The rule on `openRun` keeps it from `routineRunChanged` alone.
- **A run that waits has one end.** It begins, or its day ends, or it `didNotRun` because the owner paused the routine (`routinePaused`), its bot left the channel (`botLeftChannel`), the channel was removed (`channelRemoved`), or the plan got another bot, place or schedule (`planChanged`). Another name or text alone does not end it. It goes with a routine that is removed.
- **A run that began is a message and a task.** The message has the routine as its author, and what to show of it in `routine`, which stays as it was when the routine is changed or removed. The task has `routine` as its origin. The run says of the task what the history shows, so a client reads no task for it.
- **`done` can leave steps.** A run is never `suspended` with `stepsLeft`, because nobody may be there to answer. One that ends as `done` with 3 of 4 says so by its `steps`.
- **`runRoutine`** makes a run now, of a paused routine too. It moves neither `nextAt` nor the state. What keeps it from beginning is in the run, and is no refusal.
- **A notice for each device that wrote a routine** is on every other device until one of them dismisses it, because a routine goes on after its device is taken out. It names what the owner saw by its `noticeId`.
- **The state holds no routine.** `readRoutines` reads them by pages of 4, and `readRoutineRuns` the runs of one by pages of 20. A client drops what it holds at each `stateRead`, and reads again.
- **What a run says in `result` is the bot's words.** A client shows it as text, with no markup and no link.

#### What a service must do with routines

No decoder checks these.

- Give `nextAt` exactly while the routine is `active` and its schedule has a next time, and never on a day it began on by its schedule. Give a run its `outcome`, `endedAt` and `workedSeconds` exactly when its `state` is `finished`, and change nothing of it after.
- Give a message its `routine` exactly when a routine is its author.
- Begin at most one run by the schedule per day of the zone, also after a crash between the run and its message, and never two of one routine at once. Give no two runs of a routine the same `dueAt`.
- Give the open run as `openRun` when it is not the `lastRun`, and never as both.
- End a run that waits with the reason that is true, and send its `routineRunChanged` before the event of the pause, of the channel, or of the plan.
- Write the message and the task only when the run begins. One that waits has neither.
- Move the `revision` with the plan alone.
- Keep one notice for each device, never let one take the place of another's, and give it a new `noticeId` when its device writes again.
- Keep the last 100 runs, but never drop one that did not end.
- Name in `removedBots` each removed bot of a page, once, and end the page sooner, with `hasOlder`, when there would be more than 4.
- When a bot is removed, end its runs and send `routineRemoved` for each of its routines before `botRemoved`. When it leaves the channel, or the channel is removed, pause the routines that ran there, and say why.
- Leave the time in which a run waits for the owner out of `workedSeconds`, and out of the limit that ends it as `tookTooLong`.

### Files in a message

What version 9 adds: a bot shows a picture in its message. The rules are on `src/file.rs`, on `readMessageFiles` in `src/command.rs`, and on `messageFilesChanged` in `src/event.rs`. In short:

- **Words stand for each file.** They are part of the message's text, and say what the file shows. A client that draws the file puts it in their place and gives it the words as its name. One that does not shows the words. So a message makes sense without its files, and nobody sees where on the computer a file is.
- **A message says how many it has**, in `fileCount`, and `readMessageFiles` brings them. They are not in the message because a page of history has no room for them (see [The wire](#the-wire)).
- **`messageFilesChanged` brings all files of a message**, whenever one is added or changes. A client that hears it reads nothing. One that reads a page asks for the files of each message with a `fileCount`.
- **A file is `coming`, `ready` or `missing`**, and says why it is missing. `ready` and `missing` do not change, but for a file that is `removed` with its bot, of which no event tells.
- **The bytes come by `POST /file`**, and by no frame. A client gets no file by an address that somebody else could open.
- **What a bot shows is not trusted.** A client draws the four kinds that `mediaType` can say and no other, and decodes no more pixels than it shows.

#### What a service must do with files

No decoder checks these.

- Send the words before the event that tells of their file, and give each file words of its own that are not blank and do not overlap another's.
- Give `fileCount` exactly when a message has files, `picture` exactly when a file is `ready` and one, and `missing` exactly when it is.
- Judge what a file is by its bytes. Give no picture past `FILE_BYTES_MAX`, `PICTURE_SIDE_MAX` or `PICTURE_PIXELS_MAX`.
- Give no bytes that the bot could not read itself.
- Never answer `POST /file` with a type that a browser would run, and say `nosniff`.

### Pictures of the owner

What version 10 adds: the owner sends pictures. The rules are on `src/file.rs`, and on `PostMessage` in `src/command.rs`. In short:

- **Only where the state lists the ability `attachments`.** A client shows no way to add a picture without it.
- **First the bytes, then the message.** `POST /upload` takes one picture of at most `UPLOAD_BYTES_MAX` and answers with a reference, which only the device that sent it can use, once, within a day. `postMessage` carries up to `ATTACHMENTS_MAX` of them. So a message is written with all its pictures or not at all, and a picture that failed is sent again without the others.
- **They stand in the message as a bot's files do**, `ready` from the start: `fileCount` says how many, `readMessageFiles` brings them, and `POST /file` gives the bytes, to every device of the owner's. No event tells of them, because they never change but by a removal. The id of the file is that of the reference. The text ends with one character, 📷, for each, which an older client shows.
- **A client removes what a photo says of itself before it sends**, the place above all, and makes a picture smaller that is over the bound. The service does neither: it decodes no picture.

#### What a service must do with them

- Judge the credential before it reads the body, and take nothing from who has none. Judge the picture by its bytes.
- Give a reference that waits to no other device, and take none from another.
- Write the message, its files and their bytes at once, and spend no reference when it refuses.
- Delete those that no message took: after a day, and with the device that leaves.

### The recorded runs

`sequences/` holds recorded runs of this, which Rust, TypeScript, and Dart replay. `reconnect_mid_stream` has an expected state written by hand: a piece of a message before and after its page, a lost connection, a repeated event, a late answer, a busy retry, and a second state read after a lost event. `older_page_after_state` has one too: the newest page held, an older page asked, an event lost, the state read again, and the older page's reply arriving after the client no longer holds its anchor, which it drops. `approve_with_token` has one as well: an approval with a token another client read (`notShown`), an approval with the token of the client's own read (accepted), and an answer the ended request never offered (`requestEnded`). `device_chain` has one: a device makes a link and a second one comes in by it, that one lets a third in, and the first removes the second. The third stays and passes to the first. In another branch a device is then forgotten, and the one it authorised passes to the first too. `failed_message`, `request_place`, `ended_older_than_page`, and `silent_peer` have one each: a space that fills up while a bot writes, with the reason still there after a reload; two requests asked after one message, back at their place after a reload; two requests that end while the client holds a page of newer ones, and stay out of it until the older page; and a service that goes silent, with the ping and the wait at the millisecond the contract says, and the longer wait on the connection after it. `bot_made_again` and `bot_removed_while_read` have one each: a bot made whose answer is lost, asked again after a reload, with one bot and not two; and a bot that another device removes while this one reads its conversation, with an older page that arrives after the removal and still lands in it, a message refused with `notFound`, a second removal, and the notice of its folder dismissed. `notice_seen_late` has one: a notice dismissed as the connection drops, a bot moved again before the dismissal arrives, the second notice shown once the first is gone, a device refused when it dismisses its own beside another, and what that device reads when the phone moves its bot too. `notices_of_removed_bots` has one: notices of bots the state does not list, in the state and in two pages, whose `before` each replay works out for itself, two of them dismissed elsewhere, and the older page of removed bots, which brings each once. `lost_piece` takes its expected state from the Rust replay.

Six runs are of an update, each with a state written by hand. Each phase in them has its own `since`, and the run keeps its `at`. `update_changes_while_away` is one from the look to the new version, with the service gone in the middle, a bot at work, and a page of the version before. In `update_fails_and_nothing_changed` the answer to `startUpdate` is lost and the command sent again, the version cannot be built, and the owner tries again and leaves it: the failure stays beside who left, and a late `leaveUpdate` of either does not touch the third try. In `update_goes_back` it is too late to leave, the new version does not start, after the third time the offer needs the computer, and a tablet that begins a newer one and leaves it does not hide that. In `update_two_devices` two devices say yes at once, one dismisses the notice of the other and cannot dismiss its own, and its own, the oldest, holds back neither of the two that come after. In `update_offer_gone` a newer offer comes before the owner's yes to the one on the page. In `update_at_the_computer` no device began the update, and a look finds that the versions were written again.

### A correction to version 4

The texts of version 4 were first published on 22 December 2026 with another rule: a removal also took every device the named one had authorised, and those they had authorised. The change that added this section corrected them, before any service implemented the version. With it, the rule by which a client that was away says that its link was used gained a second condition: see `openLinkId` in [The stream](#the-stream). The shape of the contract never changed.

Two frames recorded in `golden/v4` date from the withdrawn rule, and stay as they are because a published set never changes: `rpl_devices_removed.json`, with 2 ids, and `rpl_devices_removed_bounds.json`, with 32. They stand for the shape only. A reader must still take a list of up to 32 ids. A service answers `removeDevice` with exactly the one id asked. A client concludes nothing from a longer list but that these devices are gone.

### Version 9 beside version 10

- **An older client on a version 10 service** works as before. It keeps `attachments` as an ability it does not know, sends none, and shows the owner's pictures as it shows a bot's, or the 📷 that stands for each.
- **A version 10 client on an older service** finds no ability `attachments`, and offers no picture. That service would answer `notFound` to the message.
- **No command, event, reply, or type gained a field.** The `attachments` of a `postMessage` are there since version 1, and no service took one.
- The service of this repository says 10 where it said 9, when it keeps routines. It takes pictures whatever version it says.

### Version 8 beside version 9

- **An older client on a version 9 service** works as before. It ignores `fileCount`, keeps `messageFilesChanged` as unknown, and shows the words that stand for each file. At its largest the event is 23,781 bytes on the wire, within the 16 levels and the 40,000 that such a reader keeps, which `tests/integration/files.rs` checks.
- **A version 9 client on an older service** finds no `fileCount`, so it never sends `readMessageFiles` or `POST /file`.
- **No command, event, reply, or type of an older version gained a field but the message**, whose `fileCount` is absent unless it has files. So everything else is written byte for byte as version 8 writes it.
- The service of this repository says 9 where it said 8, when it keeps routines. It sends files whatever version it says.

### Version 7 beside version 8

- **An older client on a version 8 service** works as before. It keeps the three events, the author of a message a routine wrote, the origin of its task, and the ability `routines` as unknown. It shows that message without a name, ignores its `routine`, and shows no routine. At its largest `routineChanged` is 96,947 bytes on the wire, `routineRunChanged` 24,298 and `routineRemoved` 511, all within the 16 levels and the 40,000 that such a reader keeps, which `tests/integration/routines.rs` checks. A task of a routine can end as `done` with steps left, which its steps show.
- **A version 8 client on an older service** finds no ability `routines`, and shows no list. It sends none of the nine commands, which that service would answer with `unknownCommand`.
- **No command, event, reply, or type of an older version gained a field but the message**, whose `routine` is absent unless a routine wrote it. So everything else is written byte for byte as version 7 writes it.
- The service of this repository keeps no routines yet. It says 5, 6 or 7 as before, lists no `routines`, and answers `notOffered` to the nine commands.

### Version 6 beside version 7

- **An older client on a version 7 service** works as before. It keeps `taskChanged` and the ability `tasks` as unknown, and shows no task: the conversation has the messages and the requests all the same. At its largest the event is 28,964 bytes on the wire and within the 16 levels and the 40,000 that such a reader keeps, which `tests/integration/tasks.rs` checks.
- **A version 7 client on an older service** finds no ability `tasks`, and shows no list. It sends none of the three commands, which that service would answer with `unknownCommand`.
- **No command, event, reply, or type of an older version gained a field**, so everything else is written byte for byte as version 6 writes it.
- The service of this repository keeps tasks once its engine tells it of each turn, and none does yet. Until then it says 5 or 6 as before, lists no `tasks`, and answers `notOffered` to the three commands. With tasks it says 7, also without an updater: then it answers `notOffered` to `lookForUpdate`, `startUpdate` and `leaveUpdate`, and `alreadyApplied` to `dismissUpdateNotice`.

### Version 5 beside version 6

- **An older client on a version 6 service** works as before. It ignores `update` in the state, and keeps `updateChanged` and the ability `updates` as unknown. At its largest the event is 15,576 bytes on the wire and within the 16 levels and the 40,000 that such a reader keeps, which `tests/integration/update.rs` checks. It says nothing of an update: when the service changes version it sees a lost connection and connects again. It does not load itself again, and does not show who began the update.
- **A version 6 client on an older service** finds no `update` in the state and no ability `updates`, and shows no row for updates. It sends none of the four commands, which that service would answer with `unknownCommand`.
- **No command, event, reply, or type of an older version gained a field but the state**, so everything else is written byte for byte as version 5 writes it.
- The service of this repository says 6 where it has an updater. Elsewhere it says 5 to every client, 6 included, answers `unknownCommand` to the commands of version 6, and its state has no `update`.

### Version 4 beside version 5

- **An older client on a version 5 service** works as before. It ignores the new optional fields, and keeps `channelChanged`, `channelRemoved`, `botRemoved`, `spacesChanged`, and `computerChanged` as unknown: each at its largest is within the 16 levels and the 40,000 that such a reader keeps, which `tests/integration/bots.rs` checks. So it learns of a removal late. It shows the bot, and its conversation, until it next reads the state, and a message it sends there gets `notFound`. An event about a channel it was never told of is one it cannot apply, and makes it read the state. It sees a message of a removed bot without a name. Its messages have no `to`, so every bot of the channel answers.
- **A version 5 client on an older service** finds none of the new fields in the state. Without `abilities` it offers nothing of version 5, and it does not guide the owner through a first bot, because an absent `hadBots` does not say that there was none. It sends no command of version 5, which an older service would answer with `unknownCommand`, and no `to`, which one would ignore: every bot would answer. It finds no `authorRemoved` on a device, and takes that for not known, and not for false: it does not say that `addedBy` let the device in.
- **`to` is on a command that older versions have.** Absent, the command is written byte for byte as version 4 writes it, so the same id sent again by a client that was updated meanwhile is still the same command to a service that compares them.
- The service of this repository makes a bot, reads folders, and keeps the notices when a computer can be asked. Until a program links one, `abilities` is empty, and every command that takes one gets `notOffered`.

### Version 3 beside version 4

- **An older client on a version 4 service** works as before, once it holds a credential, which is no part of a frame. It ignores `devices` and `openLinkId`, and keeps `devicesChanged` and `deviceLinkEnded` as unknown: the largest list weighs well under the 40,000 that such a reader keeps, which a test checks. It reads `deviceRemoved` as a lost connection, tries again, and is refused before the upgrade.
- **A version 4 client on an older service** finds no `devices` in the state, and shows no list. It sends `removeDevice`, `noticeDevice`, `makeDeviceLink`, and `endDeviceLink` only when `welcome` says version 4 or later. An older service would answer `unknownCommand`.
- Each client of the service of this repository belongs to an authorised device: one that brings no credential gets HTTP 401 before any `hello`.

### Version 2 beside version 3

- **A version 2 client on a version 3 service** works as before. It ignores the new optional fields, keeps `spaceFullChanged` as unknown, never asks for the ended requests, and still finds the English `title`. It sends no `ping`; the service's WebSocket ping is answered by its WebSocket library. It learns no more than it did: a failed message without a reason, and a full space only when a message of the owner's is refused, with a reason it does not know and does not retry.
- **A version 3 client on a version 2 service** finds the new fields absent. It shows a message that stopped with no reason, heads a request with general words, never with the English `title`, and does not know its place. It sends no `readEndedRequests`, and no `ping`: that version would remember each one among the client's commands. So it learns that the network went silent only from a command that gets no answer.

### Forward compatibility

Every union and every enum is open. A client that meets a kind or a value it does not know keeps what arrived instead of failing:

| | Rust | TypeScript | Dart |
|---|---|---|---|
| Unknown union member | `Unknown(UnknownMember)`, a map | `{ tag: "$unknown", raw }` | `XUnknown(raw)` |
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

`must-reject/` holds inputs the contract refuses: a `Uint64` with a leading zero, an enum value written as an object, a known kind with a missing field. Each case is a file of raw JSON text. `must-reject/manifest.json` lists each case with its envelope, or the HTTP body it stands for, and the rule it breaks. The gate feeds the same bytes to Rust, TypeScript, and Dart, and fails if any language accepts one. `mise run check` runs the Rust half.

The corpus lives apart from `golden/` because the two change in opposite ways. A golden set records what one version writes, and it never changes once published. The corpus records what the current contract refuses. It has no version, and it grows:

- When two languages disagree on an input, add the input here first, then fix the code.
- Remove a case only when the contract deliberately starts to accept that input, and say so in the commit.

The case files are written by hand. They are inputs, not generated output.

A case can prove less than its name suggests. The five that put a `version`, a `commit`, a `branch`, an `address`, or a `path` in `startUpdate` in place of the `offerId` prove only that the `offerId` is required. That such a field beside it does nothing is proved in `tests/integration/update.rs`.

### What the three languages agree on

The three decoders read a frame by the same scan and the same types, so they take the same frames:

- Every input in `must-reject/` is refused by all three.
- On the differential set, each takes exactly the frames the scan's rule takes.

Both sets are inputs, not a proof. A reader that is not one of these decoders must apply the same scan to the frame's text before it parses it.

## What the checks leave open

- Of an update, only the service can keep [what a service must do](#what-a-service-must-do), and only a page the two rules above that list.
- A request whose detail is of a kind the client does not know still carries its `approvals` in the decoded value: the type does not remove them. The client must offer only the refusals, and the service answers an approval of it `notShown`.
- Two tabs of one browser that share its storage can share one `ClientId`. The service cannot tell them apart, and a resolution that names that id names both. A device let in by a later link of one tab looks, in the state the other reads, like one that used the other's link. A tab that cannot know whether another made a link since does not say that its own was used.
- The three replays of `sequences/` (`sequences.rs`, `replay.ts`, `replay.dart`) were written by one author, so their agreement can share a misreading of the rules. The expected states written by hand, of every run but `lost_piece`, are the check that does not come from a replay.
- A request that ended under version 2 may come without its `kind` and `place`, or not at all: that version kept only that it ended. The service restores the ones its kept events still describe.
- The service need not notice a repeated command id on a read, a `ping`, or a `hello`. None of them changes anything, so no harm follows (`idReused` in `src/reply.rs`).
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

- **Never edit or delete a recorded `golden/v<N>/`.** Those files are what older clients and servers send. A version is published once its directory is on the base branch, and CI refuses a pull request that changes, adds, or deletes a file under a published version (`scripts/client-contract-golden-frozen.sh origin/main` runs the same check locally). When the meaning changes and the shape does not, the frame stays and a text says so, as in [A correction to version 4](#a-correction-to-version-4).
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
| `x-connection` at the top | exported constants: the subprotocol, the key's prefix and lengths, the two waits of the ping |
| `x-blank` at the top: `[first, last]` pairs of code points | `isBlank(text)` |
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
