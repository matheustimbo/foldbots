# foldbots_client

The FoldBots client in pure Dart, with no Flutter in it: the connection to the central service, the
pairing of this device, the state, and every command of the owner. It is the port of
`apps/web/src/core`. The wire is `packages/client-contract-dart`, which this package exports again,
so a screen imports one library.

The client decides nothing. It shows what the service says and forwards what the owner asks.

## Start

```dart
final credential = await DeviceCredential.open(store); // your CredentialStore
final address = Uri.parse('wss://machine.example-tailnet.ts.net/service');
final client = FoldClient(
  webSocketTransport(address, credential),
  origin: httpOf(address).origin,
  entry: EntryOptions(
    door: httpDoor(address),
    credential: credential,
    name: 'Phone', // what the device would call itself; the owner changes it
    link: link, // from readPairingLink(text), or null
  ),
);
client.start();
```

- `CredentialStore` is an interface that the app implements over the device's safe storage: one key,
  and one token. `writeToken` returns only once the token would survive a loss of power, because the
  link that gave it is spent. `MemoryCredentialStore` is for tests.
- `readPairingLink` reads a link that was scanned or pasted, and gives the service and the code. It
  takes HTTPS only, or this computer's own name.
- `client.slices.door` says what to show before the space: `entry` is `EntryNaming` (ask for a name,
  then `client.enter(name)`), `EntryPairing`, `EntryPaired`, `EntryAlreadyIn` (then `client.goOn()`)
  or `EntryBarred` (with `why`). When it is null, show the space once `hasSpace` is true.
- A link for another device is in `client.slices.link` after `client.askForLink()`. `linkAt` gives its
  text, and `qrSquare(text)` the rows of its QR code, true for dark. Leave `qrMargin` white around it.
- Call `client.tryAgain()` when the app comes back to the front. Call `client.stop()` when it ends.

## Read the state

A screen listens to a **slice**: one part of the state, which tells its listeners only when that part
changed. An event of one conversation wakes no listener of another, and a piece of a streaming answer
wakes only the row of its message.

| Slice | What it gives |
| --- | --- |
| `door`, `connection`, `space`, `isComputerAway`, `isSpaceFull`, `abilities` | the frame of the app |
| `home`, `homeRow(id)` | the groups with their order, and one row |
| `waiting`, `requests(channel)`, `request(id)` | what waits for the owner, and one request |
| `talk(channel)`, `conversation(channel)`, `message(channel, id)` | the head, the order of the rows, and one row |
| `outgoing(channel)`, `ended(channel)`, `silentSinceOf(channel)` | texts on their way, ended requests, a silent bot |
| `bots`, `bot(id)`, `writer(id)`, `channels` | who is there |
| `away`, `notices`, `devices`, `link`, `deviceRemoval(id)`, `aftermathOfRemoval` | notices and devices |
| `draft`, `making`, `edit`, `settings(id)`, `saving(id)`, `pause(id)`, `botRemoval(id)`, `folders`, `channelDraft`, `channelAct(id)` | what the owner makes and changes |
| `select(key, read)` | a part that is not in this list |

A slice has the members of Flutter's `ValueListenable`. This is the whole widget:

```dart
class SliceBuilder<T> extends StatefulWidget {
  const SliceBuilder({super.key, required this.slice, required this.builder});
  final Slice<T> slice;
  final Widget Function(BuildContext context, T value) builder;
  @override
  State<SliceBuilder<T>> createState() => _SliceBuilderState<T>();
}

class _SliceBuilderState<T> extends State<SliceBuilder<T>> {
  void _changed() => setState(() {});
  @override
  void initState() {
    super.initState();
    widget.slice.addListener(_changed);
  }
  @override
  void didUpdateWidget(SliceBuilder<T> old) {
    super.didUpdateWidget(old);
    if (old.slice == widget.slice) return;
    old.slice.removeListener(_changed);
    widget.slice.addListener(_changed);
  }
  @override
  void dispose() {
    widget.slice.removeListener(_changed);
    super.dispose();
  }
  @override
  Widget build(BuildContext context) => widget.builder(context, widget.slice.value);
}
```

Two slices of the same part are equal, so a `build` may ask for one each time. `client.state` is all of
it, now, for code that runs once. Never change a list or a map of it.

What is on screen has to be said, because the client reads only that. Each of these returns its release:

```dart
final release = client.show(channelId); // also showRequest, showFolder, showNotices
// in dispose:
release();
```

## Send a command

A command is a method: `postMessage`, `answer`, `markRead`, `readOlder`, `setPaused`, and so on. It
returns at once. What came of it is in the state as an `ActStatus`: `Sending`, `Accepted`,
`Failed(reason)`, and for some also `Unsure` (the connection ended before the answer).

```dart
client.postMessage(channelId, text);
// slices.outgoing(channelId) → OutgoingText(id, text, status)
client.retry(textId); // or dismiss(textId), or takeBack(textId)

client.answer(requestId, PlainChoice.approveOnce, pressedAt: client.clock());
client.answer(requestId, const OwnNote('Use the other folder'));
```

A message, a refusal, a new bot and a new channel wait for a connection, and go again under the same
id, so none is lost and none is doubled. A removal, a pause and an edit do not wait: they fail at once.
`answer` returns false when it was not taken. For one second after an answer, no other request takes
one, because its button may have moved under the finger.

## Test a screen

`package:foldbots_client/testing.dart` has `FakeClient`: the real client over a connection that goes
nowhere. No timer of it runs by itself, and each change reaches the listeners at once.

```dart
final client = FakeClient(
  aState(
    bots: [aBot('ada')],
    channels: [aChannel('c1', bots: ['ada'])],
    messages: [aMessage('m1', channel: 'c1', bot: 'ada', text: 'Hi')],
  ),
);
client.put(client.state.copyWith(status: ConnectionStatus.offline)); // what may be null: (value,)
client.event(MessageCreated(message: aMessage('m2', channel: 'c1')));

client.postMessage(const ChannelId('c1'), 'Hello');
expect(client.commandsOf<PostMessage>().single.text, 'Hello');
client.accept(client.idOf<PostMessage>()); // or reject(id, reason), or reply(id, reply)
client.tick(1000); // time passes only here
```

## Checks

```bash
mise run client-dart     # format, analyzer, tests, and the browser's part in headless Chromium
mise run client-central  # this client against the real central service, over a restart and a kill
dart compile exe tool/measure.dart -o /tmp/measure && /tmp/measure  # time and memory with 5,000 messages
```
