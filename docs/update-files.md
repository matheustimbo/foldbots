# The two files of an update

The updater is a process of `scripts/first-bot.sh` that brings a newer version of FoldBots when a file asks for it. This page is the whole interface between it and the central service (`foldbots-server`). The service writes `asked` and reads `state`. It runs no program, and it never reads `logs/update.log`.

They are files, and not a socket, because the answer must be there while both ends are down. The old service, the new service, and the script typed over SSH all read the same `state`.

| File | Who writes it | What it says |
|---|---|---|
| `<test folder>/update/asked` | The central service alone | One order |
| `<test folder>/update/state` | `scripts/first-bot.sh` alone: the updater, and `update` and `back` typed on the computer | What the updater knows, and how far an update is |

`<test folder>` is `~/foldbots-test` by default. The folder `update` has mode 0700 and is there before the service starts. Everything else in it is private to the script.

## Rules for both files

- The text is ASCII but for the sentences in `state`, which are UTF-8. Each line is `key=value` and ends with one line feed. There are no comments, no quotes, no escapes, no blank lines, and no spaces around `=`. A value goes to the end of its line, and can hold `=`.
- The first line is `format=1`.
- Each file is a plain file with mode 0600 that belongs to the owner's user, and it has one name.
- **Write a new file and rename it.** The service writes `update/asked.new`, flushes it, and renames it to `update/asked`. The script does the same with `update/state.new`. So a reader sees a whole file, old or new, and never locks anything.
- A commit is 40 to 64 lowercase hexadecimal digits.
- A time is in UTC with whole seconds, in the shape `2026-12-23T14:20:00Z`. It is a `Timestamp` of the client contract as it stands.

## `asked`

```text
format=1
number=17
word=start
offer=4f0c1e6b5a7d8c9b0a1f2e3d4c5b6a7980716253
```

| Line | Key | Value |
|---|---|---|
| 1 | `format` | `1` |
| 2 | `number` | The order's own number: 1 to 999999999999999999, with no zero in front |
| 3 | `word` | `look`, `start`, or `leave` |
| 4 | `offer` | The `offer` of `state`, copied. It is there with `start` and `leave`, and it is absent with `look` |

The lines come in this order, and there is no other line. The file has at most 256 bytes.

| Word | What it asks |
|---|---|
| `look` | Look for a newer version now |
| `start` | Bring the offer all the way: fetch it, build it, and change to it as soon as it is whole. It waits for no bot |
| `leave` | Leave the update that brings the offer. That is possible while it is fetched and built |

### The number

- **A new order takes a number greater than `order` in `state`, and greater than every number the service gave before.** Read `state` when you give one, and do not count from the service's own store alone. After `back`, that store is an older copy, and its count is behind.
- The updater takes an order whose number is greater than `order` in `state`. It does nothing with any other, so the service can write the same order again after any stop.
- `asked` holds one order. A new one takes the place of the one before, which is lost if the updater had not read it yet. Wait until `order` in `state` is the number you wrote before you write another. The one exception is `leave`, which you can write at any time.

### What the updater ignores

The updater does nothing, and leaves `state` as it is, when `asked`:

- is a link, a folder, or anything else but a plain file
- belongs to another user, has another mode than 0600, or has a second name (a hard link)
- has more than 256 bytes
- has another shape than the one above: another `format`, an unknown word, an unknown or a missing line, a line out of order
- has a number that is not greater than `order`

It never puts a field of `asked` in a command. It compares `offer` with the commit in its own `state`, and works with its own.

An order that has the right shape and a new number always gets an answer in `state`, also when nothing is done. See [`answer`](#the-answer-to-an-order).

## `state`

```text
format=1
phase=building
since=2026-12-28T17:20:31Z
order=17
answer=taken
running=3
running_commit=9d3b0c2a1f4e5d6c7b8a99887766554433221100
running_made=2026-12-23T19:40:02Z
looked=2026-12-28T17:19:55Z
offer=4f0c1e6b5a7d8c9b0a1f2e3d4c5b6a7980716253
offer_made=2026-12-28T11:02:44Z
change1=O FoldBots agora se atualiza por um botão em Ajustes.
change2=A lista de conversas abre mais rápido.
more_changes=0
```

`phase`, `since`, `order` and `running` are always there. A line with nothing to say is absent. The lines come in no promised order. The file has at most 8,192 bytes.

| Key | Value | Contract version 6 |
|---|---|---|
| `format` | `1` | |
| `phase` | What is being done now. See [the phases](#the-phases) | `phase` |
| `since` | When this phase began | `since` |
| `order` | The number of the last order that got an answer. `0` before the first | |
| `answer` | [What became of that order](#the-answer-to-an-order). Absent before the first | |
| `running` | The number of the version that runs, 0 to 999. A number can come again with another commit, so tell versions apart by this and `running_commit` together | `running.versionId` |
| `running_commit` | Its commit. Absent when it is not known | `running.versionId` |
| `running_made` | When its commit was made. Absent when it is not known | `running.madeAt` |
| `looked` | When the last look ended. Absent when there was none | `look.at` |
| `look_failed` | `yes` when the last look got no answer. The offer from before stays. Absent otherwise | `look.failed` |
| `offer` | The commit of the newer version there is. Absent when none is known | `offer.offerId` |
| `offer_made` | When that commit was made. There whenever `offer` is | `offer.madeAt` |
| `change1`, `change2`, `change3` | What changed, a sentence each, from the newest. Absent when nothing of it shows | `offer.changes` |
| `more_changes` | How many sentences there are beyond those, 0 to 999. There whenever `offer` is | `offer.moreChanges` |
| `needs_computer` | [Why this offer is brought on the computer](#an-offer-that-needs-the-computer), and not from the app. Absent when the app can bring it | `offer.needsComputer` |
| `failures` | How many updates to this offer ended badly, 1 to 999. Absent when none did | |
| `last_offer` | The commit that the last update was to. Absent when there was no update, when it was left, and while one is under way | `last.offerId` |
| `last_result` | [How it ended](#how-an-update-ended). There whenever `last_offer` is | `last.result` |
| `last_problem` | [Why it failed](#how-an-update-ended). There when `last_result` is `failed`, and absent otherwise | `last.problem` |
| `last_at` | When it ended. There whenever `last_offer` is | `last.at` |

The values of the fixed words are the words of the contract, so the service copies them. The contract says that a version's id and an offer's id are no commit. Give each an id of the service's own, and keep the commit out of every frame.

`state` never holds a path, an address, or a line of a log.

### What the service does with what it does not know

| It finds | It does |
|---|---|
| No `state`, or a `format` other than `1` | Behaves as if there were no updater |
| A key it does not know | Ignores that line. A later version can add keys without a new `format` |
| A `phase` it does not know | Takes it for one more step of an update under way |
| An `answer` it does not know | Takes it for `busy` |
| Another word it does not know | Passes it on. The sets of the contract are open |
| A line it needs that is missing, or a value of another shape | Keeps what it last read, and reads again a second later |

### Whether the updater is there

The updater touches `state` every ten seconds, whether or not something changed. When the file's modification time is more than one minute old, no updater is there to answer. `scripts/first-bot.sh start` brings it back.

### The phases

| `phase` | What happens | `leave` |
|---|---|---|
| `idle` | Nothing | |
| `looking` | The updater asks for the newest version | |
| `fetching` | It gets the offer and checks it. Everything works | Possible |
| `building` | It builds the offer and puts it beside the version that runs. Everything works | Possible |
| `changing` | It stops the services, copies the conversations, and starts the new version, or the one from before again | Not possible |

An update is under way from `fetching` to `changing`. While `phase` is `changing`, the three lines about the version that runs can still be about the one from before.

### The answer to an order

`order` and `answer` change together, in one write.

| `answer` | What it says | To which words |
|---|---|---|
| `taken` | It is being done, or it is done. For `leave`: no update is open any more, or none was | All |
| `offerGone` | The commit is not the one in `offer` | `start`, `leave` |
| `needsComputer` | The offer has `needs_computer` | `start` |
| `updateOpen` | An update is under way already, from the app or from the computer | `look`, `start` |
| `tooLate` | The change began, so the update goes on to its end | `leave` |
| `tooSoon` | The last look ended less than a minute ago. What it found is in `state` | `look` |
| `busy` | A command typed on the computer is at work, and it is no update under way. Give the order again later, with a new number | `look`, `start` |

An answer comes within some two seconds, and within ten when a command is at work. It can take minutes after an update that was killed, until what it began ends. While `phase` is `changing`, the service itself is away.

### An offer that needs the computer

| `needs_computer` | Why |
|---|---|
| `failedThreeTimes` | Three updates to this commit ended badly |
| `needsAnswer` | This version asks what only `setup` asks |
| `historyChanged` | The followed branch does not lead from the version that runs to this commit. It can be an older one, when the branch went back |

In each case the owner runs `scripts/first-bot.sh update` on the computer, which says what to do. A newer commit is a new offer, and begins without this.

### How an update ended

| `last_result` | What it says |
|---|---|
| `updated` | The new version runs |
| `failed` | It ended before the change. Nothing stopped, and nothing changed |
| `wentBack` | The change began and did not come to its end. The version from before runs again, and no conversation was lost |

| `last_problem` | What it says |
|---|---|
| `noRoom` | The disk has too little room |
| `networkLost` | The version could not be fetched |
| `cannotBuild` | The version could not be built |
| `interrupted` | The computer went off, the updater was ended, or the owner typed `stop` |
| `historyChanged` | The followed branch does not lead from the version that runs to the offer |
| `needsComputer` | The new version asks what only `setup` asks |

An update that was left has no result: `phase` goes back to `idle`, and the offer stays. The same holds for `update` typed on the computer and ended there with Ctrl-C.

After `back`, or after a `setup`, another version runs than the one that `state` spoke of. The offer and the result go, and a new look finds them again.

## The order of one update

This is an update that goes well, with the service away in the middle.

| | `asked` | `state` | The service |
|---|---|---|---|
| 1 | `16 look` | `phase=idle`, `order=15` | Runs |
| 2 | | `phase=looking`, `order=16`, `answer=taken` | Runs |
| 3 | | `phase=idle`, `looked`, `offer` and what belongs to it | Runs, and shows the offer |
| 4 | `17 start`, with that offer | | Writes its wish and its notice in its own store first, and then `asked` |
| 5 | | `phase=fetching`, `order=17`, `answer=taken`, and no `last_` line | Runs |
| 6 | | `phase=building` | Runs |
| 7 | | `phase=changing` | Runs for a moment, and is told to stop |
| 8 | | `phase=changing` | **Away.** The old one ended. Its store is copied after its end |
| 9 | | `phase=changing` | The new one starts, on the copy. It reads `changing`, and reads again each second |
| 10 | | `phase=idle`, the new `running`, no `offer`, `last_result=updated` | Runs, and tells how it ended |

- **It fails in 5 or 6.** `state` goes to `phase=idle` with `last_result=failed` and its problem. The service never stops.
- **It is left in 5 or 6.** The service writes `18 leave`. `state` goes to `phase=idle` with `order=18` and `answer=taken`.
- **`leave` comes in 7 or later.** `state` says `order=18`, `answer=tooLate`, and goes on with `changing`.
- **The new version does not start in 9.** The old service starts again on its own store. It reads `changing`, and then `phase=idle` with `last_result=wentBack`.
- **The service stops between its store and `asked` in 4.** When it starts, it compares the number of its wish with `order`. If its own is greater, it writes the same order again.
- **The update is killed, and the updater lives.** The updater sees it within some seconds. Before the change it writes `failed` and `interrupted`. In the change it first starts what `current` names, and then writes `updated` or `wentBack`, by the version that runs.
- **Everything is killed.** `state` stays as it was. `scripts/first-bot.sh start` starts a whole version, and then writes the same as the updater would.

`state` ends with `phase=idle` only after the version it speaks of runs. If neither version starts, it stays `changing`, and no service runs. The updater tries again every five minutes.

The service reads `state` once a second while an order of its own has no answer, and while `phase` is anything but `idle`. An update typed on the computer changes `state` too, so read it also when a client reads the state and before you give an order.

## What changed: `apps/web/changes.pt-BR.json`

The sentences come from this file of the offered commit. The updater reads it as data and never runs anything of it. Whoever changes something that the owner notices adds one sentence, in the same change.

```json
[
  "O FoldBots agora se atualiza por um botão em Ajustes.",
  "A lista de conversas abre mais rápido."
]
```

- It is one JSON array of strings, with the newest first. It is UTF-8 and has at most 65,536 bytes. Delete the oldest ones when it gets long.
- A sentence has 1 to 200 characters. It holds no control character and no line break, and it does not begin or end with a space.
- The only escapes are `\"` and `\\`. Write every other character as itself.
- A sentence holds no path and no address: no `://`, no `www.`, and no `/` but right after a letter or a digit, as in `e/ou`.

The updater shows the sentences that the file of the running commit does not have, compared letter by letter. So a sentence that is corrected later shows once more. A sentence that is in the file twice shows once.

When the file is missing, is too long, is no JSON, or breaks one of these rules, the offer has no sentence and `more_changes=0`. That is not a failure. When the file of the running commit is missing or broken, all of the offered one's are new.
