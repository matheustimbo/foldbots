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
- **Write a new file and rename it.** The service writes `update/asked.new`, flushes it, and renames it to `update/asked`. The script does the same with `update/state.new`. So a reader sees a whole file, old or new, and never locks anything. Check every write, the flush too, and rename only when all went well: on a full disk the old file has to stay.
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

- **A new order takes a number greater than three others:** `order` in `state`, the number in `asked`, and every number that the service's own store knows. Leave out the one in `asked` if it is so far above `order` that the updater ignores it, as below. Read both files when you give a number, and do not count from the store alone. After `back`, that store is an older copy, and its count is behind.
- **So no number is used twice.** `back` does not touch `order`: `state` belongs to the test and not to a version. `clean` deletes `state` and the service's store together, so after a new `setup` the numbers begin at 1 and nothing is left that knows the old ones.
- The updater takes an order whose number is greater than `order` in `state`. It does nothing with any other, so the service can write the same order again after any stop. For a `start` there is [one bound](#a-start-that-got-old).
- An order whose number is more than 1,000,000 above `order` is ignored. So no number uses all the others up. While `order` is `0`, any number of up to 17 digits is taken, since nobody knows how far the service has counted.
- `asked` holds one order. A new one takes the place of the one before, which is lost if the updater had not read it yet. Wait until `order` in `state` is the number you wrote before you write another. The one exception is `leave`, which you can write at any time.

### A `start` that got old

A `start` that nobody could read must not begin an update days later, when nobody expects it. Each side does its part:

- **The updater** goes by the time when `asked` was last modified. When it comes to a `start` and that time is more than ten minutes ago, or more than ten minutes ahead, it answers `busy` and begins nothing. A `look` and a `leave` can have any age.
- **The service** goes by the time when the device asked, which it keeps in its own store. Writing the same order again makes the file new, so the updater cannot see how old the wish is. The service writes a `start` again, with the same number or after `busy` with a new one, only while the wish is at most ten minutes old.
- **The service gives a wish up** when it is more than ten minutes old and its number is still greater than `order`. Then it writes a `leave` with the same offer and a new number. That takes the place of the `start` in `asked`, so nothing is left there that could begin. If the updater had just taken the `start`, the `leave` ends that update, or gets `tooLate`, and then the update goes on and the service shows it.

### What the updater ignores

The updater does nothing, and leaves `state` as it is, when `asked`:

- is a link, a folder, or anything else but a plain file
- belongs to another user, has another mode than 0600, or has a second name (a hard link)
- has more than 256 bytes
- has another shape than the one above: another `format`, an unknown word, an unknown or a missing line, a line out of order
- has a number that is not greater than `order`, or is more than 1,000,000 above it. While `order` is `0`: has 18 digits

It never puts a field of `asked` in a command. It compares `offer` with the commit in its own `state`, and works with its own.

An order that has the right shape and a new number always gets an answer in `state`, also when nothing is done. See [`answer`](#the-answer-to-an-order).

If the numbers ever get stuck all the same, the owner types this on the computer: `scripts/first-bot.sh stop`, then `rm ~/foldbots-test/update/asked ~/foldbots-test/update/state`, then `scripts/first-bot.sh start`. `order` is `0` then. The service goes on from the greatest number that it gave, so none comes twice, and the updater takes that one, however great it is, up to 17 digits.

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
run_at=2026-12-28T17:20:04Z
run_order=17
looked=2026-12-28T17:19:55Z
offer=4f0c1e6b5a7d8c9b0a1f2e3d4c5b6a7980716253
offer_made=2026-12-28T11:02:44Z
change1=O FoldBots agora se atualiza por um botão em Ajustes.
change2=A lista de conversas abre mais rápido.
more_changes=0
```

`phase`, `since`, `order`, `running` and `running_made` are always there. A line with nothing to say is absent. The lines come in no promised order. The file has at most 8,192 bytes.

| Key | Value | Contract version 6 |
|---|---|---|
| `format` | `1` | |
| `phase` | What is being done now. See [the phases](#the-phases) | `phase` |
| `since` | When this phase began | `since` |
| `order` | The number of the last order that got an answer. `0` before the first | |
| `answer` | [What became of that order](#the-answer-to-an-order). Absent before the first | |
| `running` | The number of the version that runs, 0 to 999. A number can come again with another commit, so tell versions apart by this and `running_commit` together | `running.versionId` |
| `running_commit` | Its commit. Absent when it is not known | `running.versionId` |
| `running_made` | When its commit was made. When that is not known, when it was set up | `running.madeAt` |
| `run_at` | When the update that is under way began. Absent when none is | `run.at` |
| `run_order` | The number of the order that began it. Absent, and never `0` or empty, when it was typed on the computer | Tells `run.runId` and `run.by` |
| `looked` | When the last look ended. Absent when there was none | `look.at` |
| `look_failed` | `yes` when the last look got no answer. The offer from before stays. Absent otherwise. A look that was cut off changes neither this nor `looked` | `look.failed` |
| `offer` | The commit of the newer version there is. Absent when none is known | `offer.offerId` |
| `offer_made` | When that commit was made. There whenever `offer` is | `offer.madeAt` |
| `change1` to `change5` | What changed, a sentence each, from the newest. Absent when nothing of it shows | `offer.changes` |
| `more_changes` | How many sentences there are beyond those, 0 to 999. There whenever `offer` is | `offer.moreChanges` |
| `needs_computer` | [Why this offer is brought on the computer](#an-offer-that-needs-the-computer), and not from the app. Absent when the app can bring it | `offer.needsComputer` |
| `failures` | How many updates to this offer ended badly, 1 to 999. Absent when none did | |
| `last_offer` | The commit that the last update was to. An update that was left is not one of these. It stays while another update is under way, and when that one is left. Absent when there was none | `last.offerId` |
| `last_result` | [How it ended](#how-an-update-ended). There whenever `last_offer` is | `last.result` |
| `last_problem` | [Why it failed](#how-an-update-ended). There when `last_result` is `failed`, and absent otherwise | `last.problem` |
| `last_at` | When it ended. There whenever `last_offer` is | `last.at` |
| `last_run_at` | When it began. There whenever `last_offer` is | `last.run.at` |
| `last_run_order` | The number of the order that began it. Absent, and never `0` or empty, when it was typed on the computer | Tells `last.run.runId` and `last.run.by` |
| `left_at` | When the last update ended, if it was left. Absent once an update ends another way | `left.at` |
| `left_run_at` | When it began. There whenever `left_at` is | `left.run.at` |
| `left_run_order` | The number of the order that began it. Absent, and never `0` or empty, when it was typed on the computer | Tells `left.run.runId` and `left.run.by` |
| `left_order` | The number of the order that left it. Absent, and never `0` or empty, when it was left on the computer | Tells `left.by` |

The values of the fixed words are the words of the contract, so the service copies them. The contract says that a version's id and an offer's id are no commit. Give each an id of the service's own, and keep the commit out of every frame.

`state` never holds a path, an address, or a line of a log. The one place where somebody's own words are is `change1` to `change5`, and [what is refused there](#what-changed-appswebchangespt-brjson) is what a program can tell apart.

### What the service keeps itself

`state` says what only the script can know. The rest is in the service's own store, by the number of its order:

- **Which device** began an update, and which left it. `run_order`, `last_run_order`, `left_run_order` and `left_order` say which order it was. Without one, it was done on the computer. An order whose number the store does not know was given before a `back`: say that a device did it, and not which.
- **The notices.**
- **The phase `leaving`.** Say it from the moment you write `leave` until `order` is its number. The updater ends the build in some ten seconds at most.
- **How often an update may begin.** The updater puts no bound on `start` and `leave` in turns, and an update that was left is no failure. Each turn costs the computer a fetch and the begin of a build, at the lowest priority. Choose a bound for that, by device or in all.

### What the service does with what it does not know

| It finds | It does |
|---|---|
| No `state`, or a `format` other than `1` | Behaves as if there were no updater. The updater writes a new one within some seconds, or once a whole version runs. It takes the number in `asked` as answered with `busy`, since it cannot know what became of it |
| A key it does not know | Ignores that line. A later version can add keys without a new `format` |
| A `phase` it does not know | Takes it for one more step of an update under way |
| An `answer` it does not know | Takes it for `busy` |
| Another word it does not know | Passes it on. The sets of the contract are open |
| A line it needs that is missing, or a value of another shape | Keeps what it last read, and reads again a second later |

### Whether the updater is there

The updater touches `state` every ten seconds, whether or not something changed. When the file's modification time is more than one minute old, no updater is there to answer. `scripts/first-bot.sh start` brings it back. So an order with no answer yet is one of two things: the file is fresh, and the answer comes, or it is old, and nobody is there.

The updater also looks whether everything runs. When a part of it is gone for more than 20 seconds and nobody typed `stop`, it stops the rest and starts the version that `current` names again, at most once in five minutes. `phase` is `changing` meanwhile, and there is no `run_at`.

### The phases

| `phase` | What happens | `leave` |
|---|---|---|
| `idle` | Nothing | |
| `looking` | The updater asks for the newest version | |
| `fetching` | It gets the offer and checks it. Everything works | Possible |
| `building` | It builds the offer and puts it beside the version that runs. Everything works | Possible |
| `changing` | It stops the services, copies the conversations, and starts the new version, or the one from before again. A `back` has this phase too | Not possible |

An update is under way while `run_at` is there, from `fetching` to `changing`. While `phase` is `changing`, the three lines about the version that runs can still be about the one from before.

### The answer to an order

`order` and `answer` change together, in one write.

| `answer` | What it says | To which words | What the service answers its client |
|---|---|---|---|
| `taken` | It is being done, or it is done. For `look`: also when a look was under way already. For `leave`: no update is open any more, or none was | All | `commandAccepted`. For a `leave` of an update that ended another way, by `last_`: `notFound` |
| `offerGone` | The commit is not the one in `offer`. For `leave`: another one is being brought | `start`, `leave` | `offerGone`. For `leave`: `notFound` |
| `needsComputer` | The offer has `needs_computer` | `start` | `needsComputer` |
| `updateOpen` | An update is under way already, from the app or from the computer | `look`, `start` | `updateOpen` |
| `tooLate` | The change began, so the update goes on to its end | `leave` | `updateChanging` |
| `tooSoon` | The last look ended less than a minute ago. What it found is in `state` | `look` | `commandAccepted`, with `alreadyApplied` |
| `busy` | Nothing was done, and no update is under way. A look is under way, or a command typed on the computer is at work, or the updater starts again a part that was gone (`changing` with no `run_at`), or the `start` [got old](#a-start-that-got-old). Give the order again later, with a new number | `look`, `start` | `computerUnreachable`, if it stays so |

An answer comes within some two seconds, and within ten when a command is at work or when an update is left. A look or a fetch that waits for the network holds no answer up. After an update that was killed it can take minutes, until what that one began ends or the version runs again. While `phase` is `changing`, the service itself is away.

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
| `noRoom` | The disk had too little room when that was looked at, before the build, by the version that runs or by the new one, or `state` could not be written any more. A disk that gets full in the middle can also give `cannotBuild` or `interrupted` |
| `networkLost` | The version could not be fetched |
| `cannotBuild` | The version could not be built. That is also what a network that is lost during the build gives |
| `interrupted` | The computer went off, the updater was ended, or the owner typed `stop` |
| `historyChanged` | The followed branch does not lead from the version that runs to the offer |
| `needsComputer` | The new version asks what only `setup` asks |

An update that was left has no result: `phase` goes back to `idle`, the offer stays, and the `left_` lines say so. The `last_` lines stay as they were. The same holds for `update` typed on the computer and ended there with Ctrl-C.

After `back`, or after a `setup`, another version runs than the one that `state` spoke of. The offer, its failures, `looked`, `look_failed`, and the `last_` and `left_` lines go, and a new look finds the offer again, also within the same minute. A `back` that fails takes nothing away.

## The order of one update

This is an update that goes well, with the service away in the middle.

| | `asked` | `state` | The service |
|---|---|---|---|
| 1 | `16 look` | `phase=idle`, `order=15` | Runs |
| 2 | | `phase=looking`, `order=16`, `answer=taken` | Runs |
| 3 | | `phase=idle`, `looked`, `offer` and what belongs to it | Runs, and shows the offer |
| 4 | `17 start`, with that offer | | Writes its wish and its notice in its own store first, and then `asked` |
| 5 | | `phase=fetching`, `order=17`, `answer=taken`, `run_at`, `run_order=17` | Runs |
| 6 | | `phase=building` | Runs |
| 7 | | `phase=changing` | Runs for a moment, and is told to stop |
| 8 | | `phase=changing` | **Away.** The old one ended. Its store is copied after its end |
| 9 | | `phase=changing` | The new one starts, on the copy. It reads `changing`, and reads again each second |
| 10 | | `phase=idle`, the new `running`, no `offer`, no `run_at`, `last_result=updated` | Runs, and tells how it ended |

- **It fails in 5 or 6.** `state` goes to `phase=idle` with `last_result=failed` and its problem. The service never stops.
- **It is left in 5 or 6.** The service writes `18 leave`. `state` goes to `phase=idle` with `order=18`, `answer=taken`, `left_run_order=17` and `left_order=18`, all in one write.
- **`leave` comes in 7 or later.** `state` says `order=18`, `answer=tooLate`, and goes on with `changing`.
- **The new version does not start in 9.** The old service starts again on its own store. It reads `changing`, and then `phase=idle` with `last_result=wentBack`.
- **The service stops between its store and `asked` in 4.** When it starts, it compares the number of its wish with `order`. If its own is greater, it writes the same order again, or gives it up when it [got old](#a-start-that-got-old).
- **The update is killed, and the updater lives.** The updater sees it within some seconds. Before the change it writes `failed` and `interrupted`. In the change it first starts what `current` names, and then writes `updated` or `wentBack`, by the version that runs.
- **Everything is killed.** `state` stays as it was. `scripts/first-bot.sh start` starts a whole version, and then writes the same as the updater would.

`state` ends with `phase=idle` only after the version it speaks of runs. If neither version starts, it stays `changing`, and no service runs. The updater tries again after half a minute, and then after longer and longer, ten minutes at most. It does not try again when T3 Code found a Claude Code or a Codex outside the bot's walls, or did not say clearly that it found none, since each start would run that program again. Then `phase` stays `changing` until the owner types `scripts/first-bot.sh start`.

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
- A sentence has 1 to 200 characters. It does not begin or end with a space.
- The file holds no control character but spaces, tabs and line breaks between the sentences, and no character that cannot be seen or that turns the direction of the text. That takes out the joiners and selectors of some emoji too.
- The only escapes are `\"` and `\\`. Write every other character as itself.
- A sentence holds no path and no address, as far as a program can tell: no `://`, no `www.`, no `@`, and no dot with a letter right after it, as in `exemplo.com` or `main.rs`. A `/` comes right after a letter or a digit, as in `e/ou`, and once in a word, but for a date in digits.
- What a program cannot tell is up to whoever reviews the sentence: an address in words, one in numbers alone, or a letter of another alphabet that looks like a dot or a slash.

The updater shows the sentences that the file of the running commit does not have, compared letter by letter. So a sentence that is corrected later shows once more. A sentence that is in the file twice shows once.

When the file is missing, is too long, is no JSON, or breaks one of these rules, the offer has no sentence and `more_changes=0`. That is not a failure. When the file of the running commit is missing or broken, all of the offered one's are new.
