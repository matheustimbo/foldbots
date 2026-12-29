# foldbots_client

The FoldBots client in pure Dart, with no Flutter in it: the connection to the central service, the
pairing of this device, the state, and every command of the owner. It is the port of
`apps/web/src/core`. The wire is `packages/client-contract-dart`, which this package exports again,
so a screen imports one library.

The client decides nothing. It shows what the service says and forwards what the owner asks.

## Start

```dart
final address = Uri.parse('wss://machine.example-tailnet.ts.net/service');
final credential = await DeviceCredential.open(store, address); // your CredentialStore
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

- `CredentialStore` is an interface that the app implements over the device's safe storage: for each
  service, one key and one token. Keep both under the `service` that each method gets. The two are the
  whole login, and a link may lead anywhere: what is kept for one service is never given for another.
  `writeToken` returns only once the token would survive a loss of power, because the link that gave it
  is spent. `MemoryCredentialStore` is for tests.
- A credential is for the service it was opened for. A transport or a door of another throws. For a link
  to another service, open another credential and make another client.
- **A second pairing** takes nothing from the first: the credential of the first service stays, and the
  device is in there again without a link. The app has one space today, so it remembers the address of
  the last service that let it in, and opens that one. The first service lists this device until the
  owner removes it there. What the app keeps for `removed`, `newBot`, `newChannel` and `updatesSeen` is of one service
  too: keep each under its origin, or a bot asked of the first is asked of the second.
- **Two copies of the app** on one device, as two tabs or two windows, share what is kept. `KeptText.read`
  has to give what is kept now, and not a copy of the start: by it a copy leaves alone what the other
  wrote. A draft is of the copy that typed last: only what the owner does in a copy, to type or to press,
  takes the place of what another filled in, and nothing that a copy hears of does, such as a refusal.
  What a copy asked for stays until it is answered. From
  then until its own next change after that answer, what another copy asks for or fills in is in the
  memory of that copy alone: to close it loses it. `client.losesOnClosing` says so, as does
  `leaveDraft()`, which returns false. Nothing tells of what the other copy does, so ask
  `losesOnClosing` as the app closes, and warn. Pass `watch` for `removed`, or the list of one copy takes
  the place of the other's. `read` throws when the device cannot say now what it has: null is for nothing.
- **What is kept of a command** has the `clientId` that this device had at the service it was asked of,
  because one address can lead to another service later, also while the app is open. That is the one of
  the space on screen, and not of the last connection. What was asked under another `clientId` than the
  service gives now ends as `Failed(Unheard.noAnswer)`, and is not sent. The draft of a bot stays, and so
  does the text of a message, which `takeBack` gives. A note or a reply written for a request goes when
  the state read does not have that request, as it does when a request ends.
  The two apps share the shape. A bot is `{"version":1,"draft":…,"asked":{"text":…,"clientId":…}}`, and a
  channel is `{"version":1,"asked":{"text":…,"clientId":…}}`, where `text` is the exact command. With no
  `clientId`, or for a channel the bare command, it is of an app of before, and of the service that takes
  it first: its `clientId` is written beside it, and it goes once `KeptText.written` ended and the device
  has that. It does not go, and ends as above, when
  another copy of the app wrote another one there, when it is no longer kept, or when the device does not
  take what is written.
- **Pass `entry` on every start**, with `link: null` when there is none. Only the question at the door
  finds out that this device is no longer in, says so in `slices.door`, and lets go of what `newBot`
  and `newChannel` kept. An address can lead to another computer than before, as the end of a tunnel
  does, and what was asked of the first is not for the second.
- Nothing is sent without TLS to another computer. In a browser there is no such check here, and no
  token either: the login is a cookie of the page's own origin that no script reads, the key is kept
  for each service apart, and the browser lets a page that came over HTTPS reach another
  computer over nothing else.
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
| `update`, `hasUpdates`, `presses`, `isChangingVersion`, `hasNewPage` | the version that runs, and a newer one: see [Updates](#updates) |
| `offersRoutines` | the service has routines: see [Routines](#routines) |
| `offersTasks`, `openTasks`, `endedTasks(bot?)`, `task(id)`, `tasksIn(channel)`, `taskEnds(channel)` | the tasks of the bots: see [Tasks](#tasks) |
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
final release = client.show(channelId); // also showRequest, showFolder, showNotices, showUpdate, showTask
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

client.answer(requestId, PlainChoice.approveOnce, pressedAt: pressedAt); // see below
client.answer(requestId, const OwnNote('Use the other folder'));
```

A message, a refusal, a new bot and a new channel wait for a connection, and go again under the same
id, so none is lost and none is doubled. A removal, a pause, an edit and the cancelling of a task do not wait: they fail at once.
`answer` returns false when it was not taken. For one second after an answer, no other request takes
one, because its button may have moved under the finger.

`pressedAt` is when the finger went down, on the clock of `client.clock()`. Do not pass `client.clock()`
itself: that is when the app heard of the press, and a busy app hears late. In Flutter the time of the
press is the `timeStamp` of the `PointerDownEvent` or the `KeyDownEvent`, on the engine's clock. Read
`WidgetsBinding.instance.currentSystemFrameTimeStamp` and `client.clock()` together in a frame before
the press, and pass `clock + (event.timeStamp - frame).inMilliseconds`. When the time is not known,
leave `pressedAt` out: the client then waits for the whole second and its timer.

## Tasks

A service of version 7 that offers `tasks` tells of the work a bot divided into steps. Show a word of it
only while `slices.offersTasks` is true: before that the client asks for no task, and holds none.

- **What is read.** `client.show(channelId)` reads the tasks of a conversation. A list of them holds
  `client.showOpenTasks()` and `client.showEndedTasks(of: botId)`, or of all bots with no `of`, and the page
  of one holds `client.showTask(taskId)`, which brings the owner's message that began it. Those that did
  not end are read whole. The older ended ones come with `client.readOlderTasks(of: botId)`.
- **A list** is a `TaskList`. While `isRead` is false it has what it had before the connection was lost, or
  nothing. After a `refusal`, `client.readTasksAgain()` asks again.
- **The steps and the title are the bot's words.** `stepNow` is the step the bot is at, and `waitsForOwner`
  whether the owner has to do something. A state, a reason or an outcome that this build does not know says
  only that the task is stopped, or that it ended.
- **`client.cancelTask(taskId)`** does not wait for a connection. What came of it is `task(id).value.cancel`,
  until `client.heardCancel(taskId)`.

## Routines

A service of version 8 that offers `routines` has bots work by themselves at the times the owner chose. Show a
word of it only while `slices.offersRoutines` is true: before that the client asks for none, and holds none.

- **What is read.** Every routine, always, because what another device wrote of one is told wherever the owner
  is (`RoutineWrittenNotice` in `slices.notices`, until `client.dismissRoutineNotice`). They are in
  `state.routines.list`, in the order they were created, and `state.routines[id]` is one. The page of one holds
  `client.showRoutineRuns(id)`, and its runs are in `state.routines.runs[id]`, the last one last; those before
  come with `client.readOlderRuns(id)`. After a `refusal`, `client.readRoutinesAgain()` asks again.
- **The run that waits or goes on** is `openRunOf(routine)`. It can be another than the `lastRun`. While there is
  one, `client.runRoutine(id)` does nothing.
- **What the owner asks for** is one thing at a time for each routine. What came of it is in
  `state.routines.acts[id]`, or under null for one that is created, until `client.heardRoutineAct(id)`. A new one
  waits for a connection. Everything else fails at once without one, and when its answer was lost the routine
  says what came of it.
- **A change** names the `revision` that the owner saw. When another device wrote it meanwhile it fails with
  `routineChangedMeanwhile`, and `state.routines[id]` has what that device wrote.

## Files of a message

A service of version 9 has the pictures that a bot shows as files of its message, and one of version 10 those of the owner
too.

- **Which ones.** A `Message` has only its `fileCount`. `slices.files(messageId)` has the files themselves, which the
  client reads by itself for each message that it holds. Each says where in the text it stands (`at` and `length`, in
  code points, of the words that describe it), and whether it is `coming`, `ready` or `missing`, and why.
- **The bytes** come with `client.file(fileId)`, for one that is `ready`. Two are asked for at once, and a service that is
  away or busy is asked again. It ends with the bytes, or throws a `FileTrouble`: `gone` for good, or `notNow`. The last
  64 MiB stay in memory, and `client.fileHere(fileId)` gives those with no wait.
- **They are not trusted.** The service says what kind of picture it is by its bytes, and its size in pixels: bound the
  decoding by what is drawn.

### Pictures of the owner

Offer to add one only while `offers(state, AbilityKnown.attachments)`.

- **Before it goes**, make it a picture of at most `uploadBytesMax` bytes (512 KiB) that says nothing of where it was taken.
  Drawing it anew does both. The client sends the bytes as it gets them.
- **`client.upload(bytes)`** gives an `AttachmentRef`, or throws `FileTrouble.notNow`. Keep the reference: a second try then sends
  only the pictures that did not go. It is good for a day, on this device, and for one message.
- **`client.postMessage(channelId, text, attachments: refs)`** takes up to 8, and the text may be empty. Of a text that goes as several,
  the first has them.
- **On its way**, `OutgoingText.attachments` has them, and `client.fileHere(FileId(ref.attachmentId.value))` the bytes. Then they
  are files of the message under the same ids. Its text ends with a 📷 for each: `fileCount` characters, after a line break.

## Updates

A service of version 6 can bring its own newer version. Show the page of updates, and the way to it,
only while `slices.hasUpdates` is true.

- **The page.** Hold `client.showUpdate()` while it is on screen: the computer looks for a newer version
  as it opens. `updatePage(held)`, on the value of `slices.update`, gives the one thing to say as an
  `UpdatePage`. Pass `goesOn: true` once the owner read how the last update ended and goes on from it.
  `slices.presses` has what they can ask for: `client.lookForUpdate()`, `startUpdate(offerId)` and
  `leaveUpdate(runId)`. Name the offer and the run that the owner saw. One that is no longer there does
  nothing. Before a start, `botsAtWork(bots)` says which bots would stop in the middle.
- **What came of a press** is in `held.asked`. A `Failed` has a `Rejected` with `offerGone`,
  `updateOpen`, `updateChanging` or `needsComputer`, or silence (`computerUnreachable`,
  `Unheard.noAnswer`). Say it, then call `client.forgetUpdateAsked()`.
- **Another device began an update:** an `UpdateBegunNotice` in `slices.notices`, with the name of the
  device. It leaves with `client.dismissUpdateNotice(noticeId)`. An `UpdateEndedNotice` says that the
  update of this device did not end well. It leaves once the owner saw the page of updates.
- **The change of version** takes the service away for some minutes. While `slices.isChangingVersion` is
  true, say that instead of "no connection". It stays true until the service is back, and the client
  connects again by itself. `ChangingPage.isLate` says that it takes longer than it should.
- **What the app keeps:** `updatesSeen`, a `KeptText`, holds the updates whose end the owner saw. Without
  it each is told again on the next start.

An app that the service gives, as the web build, is of the version before once the service is back. Then
`slices.hasNewPage` is true, and the app has to load itself again. When it may is for the client to say,
and to do it is for the app:

```dart
// Every second while slices.hasNewPage is true. What the owner writes is in no state, so this has to ask.
ready = client.mayLoadAgain() == LoadAgain.ready ? ready + 1 : 0;
if (ready == 2) {
  noteArrival(); // in the session storage of the tab
  reload();
}
```

While it is `LoadAgain.losesUnsent`, tell the owner that a new version waits for them to send or give up
what they wrote. Every field whose text the client does not have must be told of by
`client.holdsUnsent`, or it is lost. Hold that for as long as the app has the text, and not only while
the screen is open: a text that the app keeps in memory after its screen closed is lost too. On the
next start take the note away and pass `arrived: true`: the
page then says that the new version runs. `client.knowArrival()` ends that. An installed app does none
of this: its own version comes another way.

## What will break later

From here on this library changes by adding. These cannot grow without breaking who uses them:

- `Notice`, `UpdatePage` and the other sealed classes: a kind more breaks each `switch` that names them
  all, at compile time. That is on purpose, because it is one more thing to show.
- `CredentialStore` and `Door` are interfaces: a method more, as one that forgets a token, breaks who
  implements them.
- `DoorView`, `Conversation`, `RequestView`, `Abilities`, `HomeRow` and `EndedLine` are records: a field
  more breaks who builds one or takes it apart whole. Read their fields by name.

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
