# The Flutter app

`apps/app` is FoldBots for the web, Android, iOS, macOS, Linux and Windows. The React app (`apps/web`) is its
specification: the look, every word, and the behaviour. Where this page and the React app differ on what the
owner sees, the React app wins.

To port a screen, read this page and the React screen.

## Commands

| Command | What it does |
|---|---|
| `mise run app-check` | Format, lints with no warning, the generated tokens, every test. One runs in Chrome or Chromium. The test files share a few isolates, to be compiled fewer times; `CI=1` gives each its own, as CI does |
| `mise run app-web` | The release web build, with the fonts for every other alphabet, its compressed files and its size budget. `scripts/first-bot.sh` builds the page of the owner's test in the same way, with a Flutter that mise brings |
| `mise run app-central` | The web build served by the real `crates/central`, in Chrome or Chromium: pairing, a conversation, a request, a removed device, a newer version, and a browser that came in by the React page |
| `mise run app-tokens` | Writes `lib/theme/tokens.g.dart` anew after a change in `design/` |
| `flutter run -t test/demo/main.dart` | The app with made-up bots. `--dart-define=scene=many` has 500 of them |
| `tool/pair_loop.sh <program>` | A desktop build of `test/demo/pair_loop.dart`: comes in by a link, opens again, is removed, has nothing left |
| `tool/mac_trial.sh` | On a Mac: builds the app from this checkout and puts it at `~/Applications/FoldBots.app`, to try it. With `--beside`, next to the one there. With `--swap`, builds nothing and puts that one in its place |
| `tool/mac_follow.sh on` | On a Mac: keeps that app at the newest commit of `main` whose CI passed. See [below](#a-mac-app-that-updates-itself) |
| `tool/iphone_trial.sh` | On a Mac: builds the app and puts it on the owner's paired iPhone. Needs their Apple team |
| `tool/store_build.sh ios\|mac <file.tar.gz>` | On a Mac: the release for iOS or for the Mac that nobody signed. CI makes it, and signs and sends it elsewhere: [docs/testflight.md](testflight.md) |
| `tool/mac_trial_check.sh` | On a Mac: the cases of the two above, with stand-ins for Flutter, the signing and the iPhone |
| `tool/mac_follow_check.sh` | The cases of `tool/mac_follow.sh`, on Linux too, with stand-ins for launchd, GitHub, the signing and the build. `mise run app-check` runs it |
| `tool/keyring.sh` | Linux only: the safe place against a real keyring of its own, open and locked, and against none. With a command, runs it there |
| `dart run tool/shots.dart <build> <folder> '#/' ...` | Pictures of a web build at four widths in three themes. `SIZES=320x568,1060x780` takes other windows |

Flutter is the version in `.fvmrc`. The scripts take it from PATH, from fvm, or from `FOLDBOTS_FLUTTER`, and
refuse any other. Run the commands that are not of `mise` in `apps/app`.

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

The client is `packages/foldbots_client`; its README says what it knows and does. `platform/service_web.dart` and
`platform/service_native.dart` open it. The web takes the service's address from the page that the service gave.
The other platforms take it from the link that lets the device in, which the owner pastes or types
(`screens/way_in/`). Without TLS they say nothing to another computer, so `http://` works with this computer's own
names alone: `localhost`, `*.localhost`, `127.x.x.x` and `[::1]`. From an Android
emulator the computer is another one: run `adb reverse tcp:<port> tcp:<port>` and name `localhost`, or use HTTPS.
For a try, `dart run test/pair_service.dart` is a service that is made up, and prints a link to it.

A link says where it leads before anything is asked there, and only the owner's press goes on. Keep it so for any other
way that a link may come: it fills the field, and no more.

One device may be paired with one service and then with another. What the client keeps is under the name of its service:
the credential in the client's store, and what `service_native.dart` gives it to keep on the device. In a browser the
address of the page keeps them apart.

A device that was in and gets no answer has a button for another link. The page that it opens is over the app, which goes on
trying behind it, and to open or leave it changes nothing. When a link leads to another address:

- The address and the login of before stay until the space of the new service came and its login is in the safe place. Until
  then the way back is on the page, and leads to the service of before. Then the old login is erased, in one place of
  the code, which asks for both. The old service lists the old device until the owner removes it there.
- `foldbots.moving` in `kept.json` names both services from before the link is used. An app that was killed goes on from it:
  with the new service if its login was kept, as the link is spent, with the way back still there; and with the old one if
  not.
- What the owner filled in for a bot or a channel comes along. What was asked and had no answer comes as not done, and is
  sent to nobody: no service says that it is the same one as before.

### The safe place

Outside the web, the device's key and its token are one text for each service, in the safe place of the system
(`platform/safe/`). The address of the service is no secret, and is in `kept.json`. A build that is no release has a name of
its own in the safe place and a folder of its own for that file: it never touches what the owner's app keeps.

| System | Where | File |
|---|---|---|
| iOS | The Keychain, this device only, never in iCloud | `ios/Runner/SafePlace.swift` |
| macOS | A release: the data protection keychain, which only a build signed by a team has. Any other build: the login keychain, under a name for trials | `macos/Runner/SafePlace.swift` |
| Android | A file that a key of the Keystore encrypts, out of the backups | `SafePlace.kt` |
| Linux | The Secret Service, by libsecret when the system has it | `platform/safe/secret_service.dart` |
| Windows | None yet | |

A release for macOS needs more than a team's signature to have its place: an application identifier or a keychain access
group in its entitlements, and a provisioning profile that allows it. The one that goes to TestFlight gets the identifier when
it is signed (`scripts/testflight-profile.py`), and the signing looks for it in the finished package. It is not in the
project, for it names the team: a release that is built by hand keeps nothing and says so.

On Linux any program of the same user can read the token from a keyring that is unlocked. The keyring keeps it from other
users and from whoever takes the disk, and from nobody else.

Each file says which attributes it sets and why. The rules that they share:

- A place that does not open is never taken for an empty one. The app says so, erases nothing, and offers to try again.
- With no safe place the app says so before the link is used, keeps nothing on the disk, and asks for a link at each start.
  Whenever a login is in memory alone, the owner is told.
- A device that was removed, or whose login ended, leaves nothing in the place.
- An error has a number and never a text of what was kept.

`test/platform/safe_contract.dart` holds every place to the same cases. `flutter run -t test/demo/safe_check.dart` runs them
on a device. An iOS simulator has a Keychain only for a build that is signed to run there, which `flutter build ios
--simulator` does with no team. With `--no-codesign` the app says that it has no safe place.

### Trying it on a Mac and an iPhone

After each merge the app goes to the owner's iPhone, iPad and Mac through TestFlight: [docs/testflight.md](testflight.md). What
follows is for a checkout that is not in `main`.

To try the Mac app with a real service, `git pull` and run `apps/app/tool/mac_trial.sh`. It makes a profile build. The app
that is there stays until the new one is built, and one that is running is not replaced: quit it first. `--beside` leaves
that one alone and puts the new one at `FoldBots new.app`, which the next plain run takes away. `tool/iphone_trial.sh` puts
a release build on the iPhone that is paired with the Mac.

Your Apple team signs both when `~/.config/foldbots/apple-team` has its id, in one line, with mode 600. The id never goes in
the project, and the scripts never guess one, say it, or install what another team signed. With no such file the Mac app is
signed ad hoc, and there is no iPhone app.

One run goes at a time. A lock whose process is gone is taken over, and an app that was being replaced is put back.
What a build or the iPhone says may name your certificate and your devices, so it goes to
`~/Library/Logs/FoldBots/`, which only you read, and the scripts say only that it failed.

The login keychain gives an item to the program that made it, and tells programs apart by their signature. One that a
development certificate signed is known by its identifier, its team and the name on the certificate, so the next version
reads the same login. An ad hoc build is known by its hash, so each one with a change is another program, and so is the first with a team. The app has the
system ask nothing: a login that a build may not read shows as "Não deu para abrir", and trying again does not help. Quit
the app, delete the item `dev.foldbots.app.trial` in Keychain Access, and use a new link. The scripts never read or change
what the keychain keeps for the app; `codesign` uses the key of the certificate, for which macOS may ask.

### A Mac app that updates itself

Run `apps/app/tool/mac_follow.sh on` one time, in a checkout of `main`, as the person who is signed in at the Mac's screen. It
needs fvm. From then on each commit of `main` whose CI passed is built on that Mac and put at `~/Applications/FoldBots.app`,
with nothing to do. It lives beside the app of TestFlight in `/Applications`: another app, with another login.

| Command | What it does |
|---|---|
| `foldbots-mac status` | What is installed, what waits and why, the last look, the last failure and its log |
| `foldbots-mac now` | Looks at once. It tries again what failed, and undoes `back` or an app put there by hand |
| `foldbots-mac back` | Puts the app of before back. It stays until a commit newer than the ones already built |
| `foldbots-mac off` | Stops it. The app and its login stay, and it says how to delete the rest |

They work over ssh too: launchd does the work, in the session of the screen, where the certificate can sign. There the
command has to be written whole: `ssh <mac> '~/.local/bin/foldbots-mac status'`.

- **When.** It looks every 5 minutes. It takes the newest commit that passed and jumps over those before it. A commit that
  does not change the Mac app (`scripts/ci-areas.sh`) builds nothing. The first build takes some minutes, more when it has to install Flutter.
- **While the app is open** it is never ended nor replaced. The new one waits beside it, at `FoldBots new.app`, and takes its
  place when you quit.
- **When a build fails** the app that works stays, and macOS shows one notification for that commit. It is tried three
  times, an hour apart, and then waits for a newer commit or for `now`. A build that takes more than 45
  minutes is ended, and has failed. Under 10 GB free, nothing is built.
- **With no network** it looks again later, and does not count that as a failure. Nor does it count a Flutter that could not be
  installed, which it tries each hour. A build that loses the network in the middle has failed. What keeps an update back for
  six hours, other than the open app, is told once.
- **By hand.** An app that `tool/mac_trial.sh` put there stays until the next new commit.

All that it keeps is in `~/.foldbots-mac`: a clone of its own, one app of before, its state and its log. It uses no token
and none of your git settings, and builds nothing but commits of `main` of this repository. After `off`, delete that folder when you want.
The script brings itself up to date too, but not the file of its LaunchAgent: after a change of that, run `on` again.

### Not ported yet

1. A safe place on Windows: the Credential Manager, this computer only.
2. A link read from a QR code by the camera. It needs the camera, its permission and a page of its own on each phone. It
   fills the field, as a pasted link does.
3. A link that opens the app: a scheme or an address of its own, on each system. Any page can open one, so it only fills
   the field too.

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
- The functions of the client that read a state (`talkIn`, `directBot`, `homeRows`, `shownHistory`, `offers`) take
  the state that `Select` gives. The client's own `slices` hold names as the service sent them: do not show those.
- To do something, call the client: `ClientScope.of(context).client.markRead(...)`.
- What a screen holds and did not send yet, it says with `ClientScope.of(context).holdsUnsent(...)`.
- Names in the state are already safe to show (`store/display.dart`). Inside a sentence, wrap one in `isolate`.
  Show one alone with `Said`.

## Layout

| Width | `context.shellWidth` | What stands there |
|---|---|---|
| below 600 | `phone` | The list, or one page over it |
| from 600 | `halves` | The list and the page, half each |
| from 840 | `side` | The same, with more room around the page |
| from 1200 | `three` | The same, and the profile beside an open conversation. Below this it opens over the conversation |

The places are in a drawer in a window below 744, and the button at the left of the list opens it. From 744 they are a bar
at the side (`context.hasRail`): their icons, and from 840 their names too when the owner opens it (`RailStore`, which
this device keeps). It lies over nothing: the rest gets narrower, and `context.shellWidth` counts the room that the names
take. The React app has the drawer at every width.

The shell keeps a page, and the list, over a phone's keyboard (`AboveKeyboard`). What is in them finds no `viewInsets`,
and makes no room of its own.

**What a height decides must not change which widgets are around a field.** A keyboard that comes makes the page low, and a
field that is made anew closes the keyboard that it just opened: the owner sees none at all. Build the same widgets at each
height, or give the field a `GlobalKey`. `test/shell/keyboard_test.dart` goes through the pages with a field in the window
of an iPad on its side, where the keyboard leaves the least room.

The page is the same widget at every width, so a window that changes keeps what was written in it. Read the
width with `context.shellWidth`, and `.beside` for "the list is next to this".

## Motion

`Motion` in `theme/motion.dart` has every time and curve, by what moves. A motion says what happened: a page opens out of
the row that was pressed, the face of its bot goes along, a message rises from the field, and an answered request folds
into the answer. With less motion asked for, `Motion.of(context, time)` is zero, and what was moving is where it goes at
once. Nothing waits for a motion to end: a press works while it runs.

| Use | For |
|---|---|
| `CarryPoint` around an `Avatar` | A face that goes along to another page, with the `FacePlace` where it stands. The shell says which face goes for which route (`_faceOf`) |
| `Moved`, `Drawing` | A thing that moves, shrinks or fades with a clock. They only paint again: nothing is built or laid out |
| `Folded` | What opens and closes in its place |
| `TalkMotionScope` | What a conversation moves: the message on its way up, and the answered request |
| `Glass` | A button or a field that floats over what scrolls. While it moves it is only a tint, because a blur is read again at each frame |
| `Fades` | The edge under which the list goes out of sight |

To look at one, build the demo with `--dart-define=slow=10`: it takes ten times as long.

## Routes

`routes/route.dart` has every place (`FixedRoute`, `TalkRoute` and the others), with the hash the React app gives it. To go somewhere:

```dart
RouterScope.of(context).go(TalkRoute(channelId), beside: context.shellWidth.beside);
RouterScope.of(context).up();
```

What opens over a page, such as a menu, goes inside `Closes(onClose: ...)`. Escape and the device's back then
close it before they leave the page.

On iOS a page also goes back under the finger (`shell/swipe_back.dart`), starting within 62 px of its left edge. The shell does
it for every page whose header has a `BackArrow`, as `PageFrame` does, and the drag ends in what a press on that arrow does:
a page writes nothing for it. An arrow that does not leave brings the page back to its place. While a finger drags, the page
below is built, and the owner only looks at it (`ui/peek.dart`): it takes no focus, sends nothing to the service and says
nothing aloud. What a page does because the owner came to it goes through `onceHere`, which waits until it is the page.
`swipe_back_test.dart` goes through every page there is and looks. No other system has the drag, and the web build leaves it
out.

`routes/allowed.dart` says where the app can be with what this service has: an address that asks for what is not there
shows the page above it. The shell applies it, so a page is built only when it can be there.

### What goes on above the pages

A page is gone when the owner leaves it. What still has to happen then goes in the watch of its folder
(`ChannelWatch`, `BotWatch`, `NotMineWatch`, `TalkWatch`, `LinkWatch`, `TaskWatch`), which `shell/over_pages.dart` puts around the
shell once and for as long as the space is open. A watch listens to the client and the router, and builds only its
child. On the web a page is fetched late, and the owner may leave before it is there: what has to be ended when they do
is ended by the watch, unless the page itself is what began it.

What a page remembers after it is gone, and the service does not keep, is in `store/memory.dart`: write a class in
the page's folder and ask for it with `PageMemory.of(context).one(MyClass.new)`. It goes with the space.
`OpenDevice.of(context).value = clientId` before going to the page of the devices opens that device's row.

`NoticesStrip` is the strip of what another device did. The list has it, and a conversation that has the whole screen
puts it over itself. The shell reads it aloud.

## Tasks

The React app has no tasks. Their pages follow a drawing of their own, and their words are in `words/tasks_pt_br.dart`.
A service that does not offer the ability `tasks` shows none of it: no route, no strip, no line and no row.

- `screens/tasks/` has the list (`#/tarefas`), one task (`#/tarefas/<id>`) and `TaskCancel`, which asks before it
  cancels. `TaskLook` in `task_facts.dart` is the one place that reads a state, a reason or an outcome. One that this
  build does not know says only that the task is stopped, or that it ended.
- `TaskStrip` is over the field of a conversation. `strip_rows.dart` says what it shows: one task, with its steps, or a
  `StripRow` for each thing that goes on. A `StripRow` names no task, so something else that a bot goes on with gets a
  row there too.
  The field comes first: the strip has the room that the header, the notes and the field leave, closes with less than a
  row of it, and is not there when its own line does not fit.
- "Perguntar o que houve" writes in the field and sends nothing. In a channel it chooses that bot in the line of who
  answers. It leaves an answer that the owner writes to a request as it is.
- A step is drawn by its own `doneAt`, never by how the task ended.
- `TalkMemory.asks` is a text that another page has the owner ask. The conversation puts it in its field and does not
  send it.
- `scene=tasks` and `scene=tasks-ended` of `test/demo/main.dart` have every state.

## Routines

The React app has no routines either. They follow the same rules as the tasks: a drawing of their own, words in
`words/routines_pt_br.dart`, and nothing of them with a service that does not offer the ability `routines`.

- `screens/routines/` has the list (`#/rotinas`), one routine (`#/rotinas/<id>`), and the form of a new one
  (`#/nova-rotina`) and of one that is there (`#/rotinas/<id>/editar`). `routine_facts.dart` is the one place that reads
  a state, a reason or a run. One that this build does not know gets no reason, and never the word "active".
- The open run is `openRunOf(routine)`, never `lastRun` alone. While there is one the page does not offer to run it.
- `RoutineDrafts` holds what the owner wrote, by routine, and the revision they saw. When another device writes
  meanwhile, the form shows both and saves nothing until the owner chooses. To keep their own puts the fields they
  touched over what is there now, and shows it before it is saved. A form left with no change begins anew. It says to
  `UnsavedPage`, which any page with changes of its own may use, what would be lost: `AsksBeforeLeaving` then asks
  before the owner goes.
- The app has no table of time zones. How far this device's clock is from a zone comes from a `nextAt` read here
  against the hour and the days of its plan (`aheadOf`). Without one, the form says no next time, nor does it when a run
  by hand hides whether the routine began today (`beganToday`).
- `RoutineWatch` stands beside the pages. It says what came of what was asked, and leads to a routine that was made.
- `scene=routines` and `scene=routines-first` of `test/demo/main.dart` have every state.

## How to add a screen

1. Give it a folder, `lib/screens/<name>/`, with `<name>_screen.dart`. Its route takes a line in `routes/route.dart`,
   and one in `screens/table.dart`, which does not compile without it.
2. Start from `PageFrame`: the header with the way back, what scrolls, and the foot.
3. Take every sentence from `t` (`words/words.dart`). All of `pt-BR.ts` is there. A sentence that is not in the
   React app is not yours to invent: say so in your report.
4. Take every colour, text style and measure from the theme: `context.fold.color`, `context.fold.talk(paint)`,
   `TextStyles`, `Sizes`, `Motion`.
5. Put its tests in `test/screens/<name>_test.dart`. `test/app_kit.dart` has `showApp`, which shows the whole app
   at a width, a route and a text size, and `rebuiltBy`, which says what an event rebuilt. The service is a
   `FakeClient` (`package:foldbots_client/testing.dart`): `put` gives it a state, and `commandsOf<PostMessage>()` has
   what was asked of it. `test/kit.dart` makes up bots and conversations. `showApp` has every part in already, so a page
   is there in the first frame.
6. Look at it with `test/demo/main.dart` on a phone, an emulator and a browser, beside the React app's picture.

The test must show that:

- it works at the four widths, and at 200% text with nothing cut (`showApp(..., textScale: 2)`);
- an event it does not show rebuilds nothing of it (`rebuiltBy`);
- each control has the words the React app gives a screen reader (`find.bySemanticsLabel`);
- Escape and the device's back do what they do in the React app.

### Shared controls

| Use | For |
|---|---|
| `Press` | Every button. It has the focus ring, the keyboard, the ground under the pointer and the semantics: of a button, or of a tab with `kind` |
| `IconButtonOf` | A button that is only a picture |
| `BackArrow` | The way back in a header that is not `PageFrame`'s. On iOS a drag of the page finds it |
| `PageFrame` | A page over the list, or beside it, scrolling inside a `CoveredScrollView` so focused fields and `ensureVisible` clear the floating header and foot. With `top` it has two columns where there is room, and `PageFrame.hasTwoColumns` says so to what is in it |
| `ConnectionBanner` | That the service is away. `Spine` and `PageFrame` have it already. `ConnectionBanner.bare` is the same with no sheet, as under the name of a conversation |
| `NoticeSheet` | Anything else the app says above a list or a page |
| `Strip` | What another device did, over the list, with its answers |
| `PaperCard` | A letter of the app's own, with its head, its sentence and what is under it |
| `AnswerButton` in `Answers` | What a card, a letter or a page's foot offers. They share the width, and go to a next line |
| `LineField` | A line that the owner writes: its name, how much fits, what is wrong |
| `SheetRows` with `SheetRow` | A sheet of rows, with a line between each two. `PlateRow` has a picture, a name and what is said of it. Inside a card, `SheetRows.inCard` |
| `Fold` | A row of a `SheetRows` that opens on what is under it |
| `Picks` | One choice among a few, each with what it means |
| `Radios` with `RadioPress` | One choice with a look of its own, such as a colour |
| `CheckPress` | What is checked or not, with a look of its own. In a sheet, a `SheetRow` with `checked` |
| `MainButton`, `QuietButton` | What a page is for, and the other way out of it, at its foot or in its header. `MainFace` and `QuietFace` are their looks alone, for an `AskPress` |
| `CountDown` with `TimeRing` | What is left of the time of a link |
| `Trouble` | What went wrong, inside a card or a page |
| `CopyBox` | A text to take elsewhere |
| `Dots` | Something goes on. In a button they take the colour of its words |
| `MessageText` | The text of a message. A bot's is read as Markdown |
| `ShownPicture` | A picture in a message, a bot's or the owner's: on its way, there, or why it cannot be. A press opens it large, and only there one that moves does. It is not Flutter's `Image`, whose cache would keep the bytes |
| `SelectableWords` | Around a conversation: its text can be selected and copied |
| `RingScope`, `showsRing(focusNode)` | The focus ring, for who goes by the keyboard. The app has the scope, and `Press` asks already |
| `ScrollBox` | What may be wider than its place |
| `PicIcon` | The icons of `Icon.tsx` |
| `Avatar` | A bot's face, alive. `Avatar.still` is the small one beside a name. A look that no bot has yet goes to `Foldie(look: lookOf(look))` |
| `ChannelFaces` | A channel, by the faces of its bots in the box of one |
| `Sign`, `Ring` | What a bot needs or does, in a word with a paper tag or a ring |
| `BotReactions.of(context)` | Plays a reaction on every face of a bot, or holds one while something lasts |
| `Motion.isReduced(context)` | Whether the owner asked for less motion. Ask here, never `MediaQuery` |
| `Said` | A name or a text that somebody else chose |
| `Now` | A time that moves on, with the functions of `words/time.dart` |
| `Aloud` | What a screen reader says and nobody sees |
| `Toaster.of(context).say(...)` | What was just done, in passing |

`--dart-define=scene=controls` shows them on one page.

### What cannot be taken back

What does not come back when pressed asks twice, or is a press on a button that was still. Never make one of your
own: `test/ui/confirm_test.dart` and `test/ui/still_test.dart` hold the rule.

| Use | For |
|---|---|
| `MenuLayer.of(context).open` | A small menu of `MenuRow`s in a `SheetRows.bare`, which grows out of its button. What it holds goes in `shell/menus.dart`, a late part |
| `Confirm` | One button that asks, and does it on the second press. `of` is all of what it is about: the bot and what is asked, not only a name. `loses` says whether something would be lost now; when not, one press does it |
| `Confirm.link` | The same inside a sentence |
| `Confirm.custom` | The same with a look of its own |
| `Asking` with `AskPress` | A question that the page shows in its own place |
| `StillPress` | One press, which counts only when the button was in its place for a second |

A press counts by when it began, on the clock of the frames, so a busy app that hears of it late does not take it for
an answer. What moves the button, or changes what it is about, starts again.

### Text that a bot wrote

`text/marks.dart` reads it and `ui/bot_text.dart` draws it. A bot is a confined program, and this text is where it
could reach out:

- Nothing of it is loaded by its address. `![words](https://…)` is a link. One that names a file is what the bot
  shows: the service has it as a file of the message, with the words left where it stood, and `ui/shown_picture.dart`
  draws it there from the bytes that the service gives this device. A file that the service does not have is said in
  words, never as Markdown.
- A link shows its whole address, as `webAddress` gives it, and opens only when it is pressed. One that leads into
  the app itself is no link.
- Each piece keeps its direction to itself, so that no letter reorders the app's words.

The reader follows `apps/web/src/ui/marks.ts`. After a change there, run `node test/text/marks.mjs` and make the tests
pass. `node test/text/addresses.mjs` does the same for addresses. While a message is being written, only its last two blocks
are read and built again.

### Pictures that the owner sends

The button beside the field gives pictures of the device: on an iPhone or iPad the photo library or a file, on a Mac and in a
browser a file. A Mac and a browser take them from the clipboard too, and a browser when they are dropped on the page. The
React app sends none.

- **`Pictures.swift`** does it on iOS and macOS, for both `Runner` projects, and `lib/platform/pictures_web.dart` in a browser. Each
  bounds the bytes and the pixels before it decodes, draws the picture on new ground, and writes a JPEG of at
  most 512 KiB. So neither the place where a photo was taken nor anything else that its file says leaves the device, and HEIC
  is no more. An animated picture loses its movement. `test/platform/device_web_test.dart` shows it in Chrome for a photo
  with a place in it. `tool/pictures_check.sh` shows it for `Pictures.swift`, for a JPEG and a HEIC, on a Mac: CI runs it for a pull
  request that touches either. The iPhone runs the same code, and no test runs it there.
- **It asks for no right to the photo library.** The system's own picker runs outside the app and gives only what the owner chose, so
  `Info.plist` has no words for it. The Mac app has `com.apple.security.files.user-selected.read-only`, for the files they
  choose.
- **A picture that never comes**, as one in the cloud, is waited for two minutes. The text can be sent while a browser asks for
  the file, because not every browser says that the owner chose none.
- **What was not sent yet** waits in `TalkMemory`, by conversation, beside the text: 32 pictures of all conversations, 16 MiB. The service gets the pictures as the owner presses to
  send, one after another, and the message once it has all. One that fails leaves all of it in the field.

### In a list, never

- Build all the rows: use a lazy list, with a stable key for each row.
- Read the whole list from a row. A row gets an id and reads itself with `Select`.
- Use `Opacity`, a clip that needs a layer, or a shadow. Paint the colour that you want to see.
- Animate through `build`. Animate a painter with `repaint:`, inside a `RepaintBoundary`.
- Measure with `IntrinsicHeight` or `IntrinsicWidth`.

## The web

- The build is WebAssembly, with the JavaScript that Flutter emits for browsers without it. The engine and the
  fonts are in the build. Nothing is asked of another host.
- The first load has the shell, the door and the list. Every other screen is a `Part` in `screens/table.dart`, a
  deferred import. Nothing that the first load reaches may import it another way, and a test holds that; one late part may
  import another. So is a letter or a field that the first load does
  not need: Flutter's text field alone is 67 KB. `Deferred` shows a part, and asks for it again while there is no
  connection. Once the list is on screen the shell fetches what one press from it shows (`besideTheList`).
- Flutter 3.50.1 can put a hash in the names of the files (`--web-content-hash`), but refuses to do so with
  deferred parts. So no name has a hash today, and the service has every file asked for again: a file that did
  not change costs an answer with no body.
- **A page that is open when a newer version comes runs no part of it.** The build knows the SHA-256 of each part,
  the service's `ETag` has the one of what it sends, and `web/flutter_bootstrap.js` refuses a part where they
  differ. `Deferred` then says that there is no connection, until the page is loaded again. A tag of another form
  is a proxy's own, and the part is taken. The JavaScript fallback has no such check.
- `tool/compress.mjs` writes the brotli and gzip forms of each file beside it, which `mise run app-web` runs after the
  build. A build without them works, and sends 3 times the bytes.
- `crates/central` reads what the page needs from the build and puts it in the policy: `'wasm-unsafe-eval'`, the
  manifest, and a nonce for the styles that Flutter makes. It writes the nonce in the `foldbots-nonce` element of
  `web/index.html`. The policy forbids a `base` element, so the page has none, and works only at the root.
- Flutter's engine disables a text field whose `Semantics` does not say `enabled: true`, once a screen reader is
  on. `test/ui/fields_test.dart` holds that ours say it.

### The keyboard of an iPad and an iPhone

The tests have the keyboard's room and not the keyboard. To see it in Safari, on a Mac:

1. `flutter build web --release --wasm --no-web-resources-cdn --enable-wasm-deferred-loading -t test/demo/main.dart -o <folder>`,
   and serve the folder on a free port of `127.0.0.1`, with `application/wasm` for `.wasm`.
2. Make a simulator with `xcrun simctl create`, and turn off I/O > Keyboard > Connect Hardware Keyboard: with it on, no
   keyboard comes to any field.
3. Open `http://localhost:<port>/#/novo-bot` in its Safari with a second tab open, on its side, and tap `Nome`. The
   keyboard comes and stays, and the field is over it. Then the same upright, and in the other pages with a field.

### Letters the fonts do not have

The bundled fonts have the letters of Latin alphabets. For any other, the emoji included, Flutter's web engine
asks Google's servers for a font unless it is told otherwise. `web/flutter_bootstrap.js` points it at
`fallback-fonts/` of the build. `tool/web.sh` puts there every font that this Flutter can ask for, from
`tool/fallback_fonts.txt`: 727 parts of the Noto fonts, 36 MB on the disk. A browser fetches only the parts whose
letters are on screen, and keeps them. The emoji are ten of the parts, most
of some 130 KB and the largest of 710.

- **All of them are there, and not a choice.** After ten fonts that do not come, the engine stops looking until the
  page is loaded again, and then an emoji shows as nothing.
- The list has the SHA-256 of each. They are downloaded once, into `.cache/fallback-fonts` of the repository, and a
  font that is not the listed one fails the build. For another Flutter, write the list anew:
  `cd apps/app && source tool/flutter.sh && node tool/fallback_fonts.mjs --pin`.
- They are under the SIL Open Font License, which goes with them (`fallback-fonts/OFL.txt`).

The other platforms use the fonts of the system.

## Budgets

`apps/app/perf/` has the budgets, the numbers measured, and how each was taken.
