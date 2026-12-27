# FoldBots web app

The owner's web client: React 19, TypeScript, Vite. It shows what the service says and sends the
owner's commands. Every rule lives in the service.

```bash
mise run web-check      # token tests, unit and component tests, build with tsc and eslint, bundle check
pnpm --filter @foldbots/web dev   # on the in-memory mock service (query below)
mise run web-central    # the production build in headless Chromium against the real central service
mise run web-capture /abs/out/dir # the visual check in headless Chromium (default /usr/bin/chromium)
```

| Path | What it holds |
|---|---|
| `src/core/` | The client core, free of React, on version 8 of the client contract. It also works with a service on version 3, 4, 5, 6 or 7, and with one on version 2, which says less (below). `model.ts` is the pure state: it takes each command sent and each frame received, and replays `crates/client-contract/sequences/` to their recorded ends. `client.ts` connects, sends, and reads again: hello, the state, then the events, with a bounded number of reads after a loss. It gives up a service that says nothing within the contract's bound. `entry.ts` is how this device gets in: it reads the link out of the address, asks the service's door, and judges what it answers. `bots.ts` is the draft of a bot, what is wrong with it and the command it becomes, `folders.ts` the folders of the service's computer, `edit-bot.ts` what the owner changes of a bot, what of it waits while the bot works and the command it becomes, `offers.ts` which commands the service does, and `notices.ts` those that tell of a bot in a folder of the owner's. `devices.ts` orders the owner's devices, notes one before it leaves, and says what kind of device a name names. `update.ts` is what is known of an update, and the one place that reads what the contract says of it. `qr.ts` draws the code of a link. `transport.ts` is the seam: the text of one frame at a time. `socket.ts` is the transport to a real service, `address.ts` where that service is, `key.ts` who this client is to it. `channels.ts` is the draft of a channel, what still misses and the command it becomes |
| `src/ui/` | The screens. `App.tsx` is the shell and the layout of each width, `Home.tsx` the list in its groups (`groups.ts`), `Conversation.tsx` the log and the field, `Letter.tsx` what a bot needs of the owner, `Panel.tsx` the third column, `EmptySide.tsx` what stands beside the list with nothing open. `Settings.tsx`, `Devices.tsx` and `AddDevice.tsx` are the fifth place, and `EntryPage.tsx` the door of a device that is not in: all but the first are made of the cards in `Card.tsx`. `Update.tsx` is the page of updates, `Band.tsx` what is over everything while the version changes, `new-page.ts` how the page loads itself again after, and `update-news.ts` what is said in passing. `NewBot.tsx` makes a bot, with `GuidedBot.tsx` for the first and `QuickBot.tsx` for the next, and `BotFace.tsx` and `BotFolder.tsx` are the pages that both open, as does `EditBot.tsx`, the page that changes, pauses and removes a bot: `editing.ts` is what the shell keeps of it. `RowMenu.tsx` is the menu of a row of the home, over `Menu.tsx`, and `BotStands.tsx` what stands in the conversation of a bot that does nothing: in a pause, with no folder, or with no sign of it. `FirstBot.tsx` is the home with no bot and a conversation with nothing in it, `CreateMenu.tsx` what the plus button opens, `Notices.tsx` the strip over the list, for a device that came in or a bot in a folder, and `NotMine.tsx` what to do when it was not the owner. `route.ts` is where the page is, in the address. `second-press.ts` is the rule for what asks for a second press, `removing.ts` the removal of a device by it, `arming.ts` the same rule for a button that is there once, and `left.ts` counts a time down. `memory.ts` is what the page remembers while it is open. `draft.ts` is the text in the field and where it goes. `seen.ts` knows whether the whole of a request was on screen, `device.ts` is the name this device gives itself, `fonts.ts` holds its text back until its fonts are here, `confirming.ts` is the rule for what cannot be taken back, and `Confirm.tsx` the button that follows it. `still.ts` is the rule for one tap that cannot be taken back. `lock.ts` is the second in which no letter answers, and `scroll.ts` tells the owner's scroll from the app's. A bot's face is a Foldie from `packages/foldies`: `face.ts` turns the contract's look and activity into it, `reactions.ts` holds what its faces react to. `RequestDetail.tsx` and `Questions.tsx` show the whole of a request, by kind. `words.ts` has a sentence for each activity, refusal, way a request ends and reason a message stopped, and the question of each kind of request. `text.tsx` holds what makes chosen text safe to show: cleaned names, bidi isolation, wrapping, and characters written out. `ChannelPage.tsx` makes, changes and removes a channel, and `channel-page.ts` is what the app does around it |
| `src/i18n/` | Every string, in one catalogue per language |
| `src/theme/` | `tokens.css` is generated from `design/tokens.json` by `design/tokens2css.mjs`, with the bots' colours from `packages/foldies/data/geometry.json`: do not edit it. `app.css` is the layout. `look.css` is the page "Aparência" and `channel.css` that of a channel. `theme.ts` follows the device or keeps the theme the owner fixed, and `public/theme.js` shows it before the first paint |
| `mock/` | The in-memory service, its door (`door.ts`) and its scenarios, behind the same seams and the same decoders as the socket, and a WebSocket server in Node (`socket-server.mjs`) for the tests that need a real one. Tests and `--mode mock` only: a production build fails when a module of it ships (`vite.config.ts`), and `scripts/check-bundle.mjs` fails on any of its strings in the build |

On the mock, `?scenario=ordinary` shows the ordinary return, `?scenario=requests` one request of
each kind and a channel with two bots, `?scenario=busy` many conversations of every kind and channels of two
to six bots, `?scenario=pair` two requests of one bot, `?scenario=hostile`
bots that choose hostile text (an unbroken run, a very long request, a bidi override, invisible
characters in names), `?full` a full space, `?offline` a lost connection, and `?refuse=<reason>` makes the service refuse the owner's first message or
answer (`busy`, `invalid`, ...). `?entry=<name>` is how the device stands at the door: `notPaired`,
`deviceRemoved`, `deviceExpired`, `removedLater`, `older` and `unreachable`, and at `/pair?entry=<name>#` with 22 times
the letter C after it, `link`, `linkPending`, `alreadyIn`, `linkUsed`, `linkExpired`, `linkUnknown`,
`tooManyDevices`, `tooManyAttempts` and `notKept`. The page has the service at `window.mock.service`, its door at `window.mock.door`, and `window.mock.request`
to build one: `scripts/moving.mjs` makes requests arrive and end with them while it clicks. `?devices=<set>` is a list of the owner's
devices (`one`, `four`, `twelve`, `deep`, `new`, `threeNew`), `?this=<key>` which of them this browser is (`mock/devices.ts`), and
`?lasts=<seconds>` how long a link is open, `?address=<url>` where it leads. `scripts/designed.mjs` has the address of each state of the devices' design.
`?scenario=empty` is a space where no bot was ever made. `?version=<n>` is the contract version of the service, and
`?abilities=<one>,<another>` what it does of version 5. `?placed=<1 to 3>` has bots that another device put in folders of the owner's,
`?moved=<1 or 2>` the first of them in as many more, `?filled=<bots|conversations>` as many as there can be, and `?long`
the longest names. `scripts/making.mjs` has the address of each state of the design of making a bot,
and `scripts/channels.mjs` those of a channel's pages.
`?paused=<bots>`, `?removed=<bots>`, `?folderGone=<bots>`, `?inFile=<bots>`, `?idle=<bots>` and `?waiting=<bots>` have bots so, by the
names of their ids (`vega,iris`): the last with as many messages waiting as there can be. `?computerAway` has the computer off, and
`?asked=<minutes>` a bot that gave no sign since the owner wrote. `scripts/editing.mjs` has the address of each state of the design of
editing a bot.
`?update=<name>` is what a service on version 6 says of updates (`updateNames` in `mock/update.ts`), and `&pace=<ms>` how long
each part of one takes: `?update=offer&pace=4000` is a whole update, in which the page does load itself again. Without a pace,
`window.mock.service.updater` moves it on. `scripts/updating.mjs` has the address of each state of its design.

## Layout and themes

| Window | What it shows |
|---|---|
| up to 599 px | the list or one conversation, with the places at the foot of the list |
| 600 to 839 px | the list and the conversation, in two equal halves; nothing crosses the middle |
| 840 to 1199 px | the places at the side, the list, and the conversation |
| from 1200 px | the same, and a third column on who the owner talks to |

The conversation open beside the list always has its row there, also under the name of a closed group.
A window that changes size keeps the open conversation and the text in its field. Where the log is
under 360 px high, as at 200% zoom, a letter scrolls with the conversation and has no scroll of its own.

There are three themes: dark, blue and light. In "Ajustes", under "Aparência", the owner fixes one of them, or lets
the app follow the device: then it is light or dark as the device is, changes with it at once, and the owner chooses
which of the two darks. Both choices are of this browser alone, in `localStorage` (`foldbots.theme`,
`foldbots.dark`), and its open tabs change together. The page says its theme in `data-theme`, which the stylesheet
goes by, and `color-scheme: only light` or `only dark`, in a `meta` and in the stylesheet, so a browser that darkens
pages by itself leaves it alone.

Figtree, Bricolage Grotesque and Geist Mono come with the build, from the `@fontsource` packages. All three are
under the SIL Open Font License 1.1. Its text for each is in `public/licenses/`, and goes into the build.

## What the owner sees of the bots

The list only points at a request. The owner opens the conversation, where the request is a letter: the
question, all of what it asks, and the answers, of equal weight. Only an option the bot recommends stands out,
and an approval never does. A letter with one question of one choice sends the option that is pressed. When the question may stay
without an answer, it is a form with a button that sends it, blank too. A refused answer leaves in the letter what the owner filled in.
So does a letter the owner leaves
and comes back to while the page is open. An answered letter shrinks to a line, and the answer follows as the owner's message. The words of an answer
are the page's own memory: after a reload the app knows only which answer it was.

What the owner writes in the field goes to one place, which a line above the field names: everyone, as a
message, or one request, as its answer. Without the line it is a message.

- Only the owner points the field at a request, with "Responder com suas palavras" in its letter. One case is
  given: a conversation that opens with a single request, one that takes words, starts pointed at it. A request
  that comes later never takes the field, and a second one gives it back to messages while it is empty.
- The place is settled when the owner goes to the field, before the first letter, and is kept with the text, for each
  conversation. Nothing that arrives, ends, changes or is read meanwhile moves it. An empty field that they leave is
  settled no more. After anything is sent, the field is back to messages.
- When the request is gone, or asks another thing by now, the line says why and the text stays. If the owner sends it all the same, nothing
  goes, and only then, for that same request, is there a button that sends it as a message. "Escrever uma mensagem" keeps its place and its
  meaning: a button that publishes never comes by itself where another one was.
- A request the owner chose is kept when they leave the conversation, with nothing written too.
- Words never approve. A request to do something has no such button, and a text beside it is a message.

**What cannot be taken back asks first** (`confirming.ts`). The first press only changes the control: the act with a
question mark, in the colour of what stopped, in the same place and the same room. The second press does it, if it

- began a second or more after the last one (`ANSWER_GUARD_MS`), by when it was made and not by when a busy page heard of it,
- is a new one: a held key, or a finger that went down too soon, is not,
- is on the same control, which has not moved on screen since by a pixel, whatever moved it,
- and is still about the same request, asking the same thing, with the same note.

Otherwise it is a first press again. The question goes away by itself after six seconds, when the control moves, when
the owner presses, writes or goes anywhere else, and with Escape, which then does nothing more. Pointer, Enter and Space
follow the one rule, and a screen reader is told what will happen. One hook has it all, so an act is either under it or not:

| Asks first | One press |
|---|---|
| "Negar", "Negar e enviar o recado", "Cancelar a tarefa", "Dispensar a pergunta" | Approving, and every answer: an option, a form, the owner's words |
| "Descartar", for a message that was not sent: its text is nowhere else | Sending, sending again, "Enviar como mensagem" |
| "Recarregar", in a page too old for its service: what was written and not sent lives in the page | Reading a page or a request again |
| "Dispensar o aviso", of what happened while the owner was away: no device shows it again | Opening, closing, going back, "Escrever uma mensagem" |
| | "Negar com um recado" and "Voltar às respostas": they open and close the note, and what is written in it stays |
| | "Limpar a escolha", which the owner makes again |

**The owner's devices have the same rule with no question for some of it** (`still.ts`). "Fui eu", "Manter" and "Cancelar o
link" take one press, and none can be taken back; the second press of "Remover" waits as long as nothing moves. A press on them counts
only when it began a least time after the button was on screen, in the same place and about the same device: a second,
or half of one for "Confirmar". Whatever moves the button, or puts another device under it, starts that time again.
When the button that asks "Confirmar" moves, the question is taken back: what was "Cancelar" a moment ago may be under it. A
press that does not count is shown: the button is faint until one does, and the page says that the screen has just changed.

The confirmation does not cover what takes one press. Three things keep an answer from being under a finger that was on its way to another:

1. **A request that arrives while the conversation is open is closed**: one line with who asks and what, and
   "Abrir". Its answers are not on the page, and nothing of it is read, until the owner opens it. That holds with nothing
   else open too: one rule, with no clock in it. What was there when the conversation opened is open.
2. **An open letter in view keeps its place in the window**, whatever arrives, grows or ends around it (`useLog`): the one
   with the focus, or else the last one with its answers in view. Where there is nothing to scroll, blank space over the
   column or under it holds the letter, for as long as it is needed. What arrives out of sight is said by a sign under
   the log. The notices of the connection and of a full space take no room from the log.
3. **For a second after any letter arrives, opens, leaves, shrinks or moves, also when the sign took the owner to it**,
   no button or option of any letter does anything, by pointer or keyboard (`lock.ts`). The owner's own scroll starts no second.
   They are dimmed and `aria-disabled` meanwhile, and a press says why nothing happened, over the header, where it moves
   and hides nothing of a request. The client holds the same second after an answer, against an answer of any kind to
   another request, and that is said there too. One second is longer than the slowest double click a system can be set to
   (900 ms), and shorter than it takes to read what another request asks. `ANSWER_GUARD_MS` in `client.ts` is the one
   number.

`scripts/moving.mjs` clicks where a button was, at once and later than that second, in long and short conversations.
`scripts/wrong-taps.mjs` taps twice at one point, the second time later than any lock, while the first changes the screen:
nothing that cannot be taken back may come of it. Its cases come from a fixed list of seeds.
`scripts/confirms.mjs` does each of those acts on purpose, by two presses, with the focus where Safari puts it: a button
that is pressed there gets none. It also dismisses the shortest notice of what happened at many widths and font sizes.

`scripts/stray-taps.mjs` does the same on the screens of the devices, where what is under the finger becomes another device: the notice
that gives way to the next, the list that moves down, the card that shrinks. It also checks that "Cancelar" is in view as it comes.

A bot is named by what it does (`job`), and then by its name. Without a job, by its name.

A bot's name shows with every character a reader may not see (controls, bidi overrides and isolates,
zero widths, separators, fillers and blanks) replaced by a space, then trimmed, so it cannot reorder
the app's sentence or hide part of itself. Two names that differ only in those characters show the
same, as two equal names do. The list is `src/ui/invisible.ts`, which `scripts/invisible.mjs` writes
from the table `mise run unicode-tables` checks. An emoji keeps its joiners. A name with nothing
visible left shows as "Bot sem nome". A message keeps its text as sent, isolated in its own
direction.

What a bot writes in a conversation is read as Markdown, by `src/ui/marks.ts`, and drawn by
`src/ui/BotText.tsx`. What the owner writes stays as typed. A bot is confined and the owner's browser is
not, so this text gets no way out and no way to pass for the app:

- Showing a message fetches nothing. A picture is its words and its address. The page also asks the browser
  not to look up the hosts of links (`x-dns-prefetch-control`, in `index.html`). A browser with no window does
  no such lookup, so no test here can show that this last guard works, only that it is there.
- No HTML passes: the reader gives data, and React draws it. A tag is its characters.
- A link has no `href`. With one, a browser connects to the host the bot chose as soon as the owner presses the
  link, or scrolls with a finger on it. It is a link to a screen reader and to the keyboard, and opens on a click,
  a tap or Enter, in a tab that knows nothing of the app. What the owner loses: the middle click, dragging it to
  another tab, and "copy link address" or "open in a new window" in the browser's menu. The address is text, so it
  can be selected and copied.
- A link leads to `http:` or `https:` and shows the whole address the browser goes to beside its words. An address
  with a name before its host (`https://bank.example@other.example`) or in IPv6 is no link. Neither is one of the
  app's own host or of this computer (`localhost`, `127.*`, `0.0.0.0`), at any port.
- The address stands alone when the words hold another one, read without the characters nobody sees: a scheme,
  `www`, or a host with a path. The name of a host alone, as `bank.example`, stays, because `install.sh` looks the
  same.
- The address is on screen whenever the words are. A table with a link does not scroll: cells that do not fit go in
  the line below. Words longer than 60 letters (a wide letter counts as two) are text, and only the address after
  them is the link. A line with nothing a reader sees is a blank line, however many there are.
- Each piece of formatted text is isolated. A U+2069 with nothing of its own to close is left out, because it
  would close the app's isolate. Every character that ends a paragraph for the order of text (U+000D, U+001C to
  U+001E, U+0085, U+2029) is read as a line break, because it would end the isolates too.
- The time, and why a message stopped, are outside the element that holds what the bot wrote.
- The time to read a text follows its length. Quotes and lists nest four deep and a list counts to 999: past that
  the marks are text, so the text keeps room to be read on a phone and at 200% zoom.
- The list of conversations shows the words of a bot's last message on one line, without marks and never as a link.

`mise run web-capture` is part of what proves these rules, and `mise run web-check` alone is not enough: only a
browser can say where an address is on screen, what connects to a host, and in what order text stands
(`scripts/formatted.mjs`).

It reads bold, italic, struck text, code, lists, headings, quotes, rules, links and tables. A heading is a
stronger paragraph, so who goes through the page by its headings finds only the app's. A single line break is a
line break, a number in a list is the one the bot wrote, a line under a list with no indent ends it, and the name
of a language after a fence is left out. Footnotes, titles of links, HTML entities and a heading underlined with
`===` stay as their characters. While a message is being written, an open mark counts as closed, a mark at the
very end waits for the next piece, a line that starts with `|` is already the head of a table, and an address is
no link until its end is there.

A command, a path, and every line a bot says of a request show whole. Each character that could hide
or reorder the rest is written out, such as `\u{202E}`; in a command or a path, also the joiners
inside an emoji and every space but the common one. What the service knows (the command, the files)
stands apart from what the bot says, which is under the bot's name. An approval waits until the
whole request was read by this client on this connection, and every part of it was on screen since:
inside the window, and not cut by anything that scrolls around it. Text drawn again in another font has
its lines elsewhere, and would have to be read again, so a request shows once its fonts are here, or after
3 seconds without them. A kind of
request this build does not know can only be refused.

## The owner's devices

"Ajustes" is the fifth place, at `#/ajustes`. Its devices are at `#/ajustes/aparelhos`, and the link for another one at
`#/ajustes/aparelhos/adicionar`. A service older than version 4 tells no devices, and then there is no row for them.

- **Two orders.** By last use, this device first, or each under the one that let it in. The choice stays in `localStorage`
  (`foldbots.deviceOrder`). One whose author was removed starts a branch, as one with no author. From the fifth in a chain on, a row moves no further right and says in words who let it in.
- **The contract does not say what kind of device one is.** The name does, by its first word that names a kind. With none, the icon is neutral.
- **A removal takes two presses on the same button**, the second at least half a second after the question was on screen.
  It says before the first what happens to the devices that came in by that one. Escape, "Cancelar", the other order and a list that moves take the
  question back. It never waits for a connection: with none it fails at once and says that nothing was removed.
- **The service passes the devices that one let in to its author, so the app notes them before it removes it**, and shows
  them in a card afterwards. This device is never in the card. The note is in `localStorage` (`foldbots.removedDevices`), and
  the tabs of the browser share it. It goes once the owner looked at them.
- **"Entrou por um aparelho removido" is said on every device**, of one whose author left the list, by whoever's hand or for 90
  days without use. The service says it (`authorRemoved`, version 5), and what this browser noted counts only for a device of
  which it says nothing: every one of an older service, and one that was in the list before the service kept it, until the
  one above it leaves. For such a device the note stays as long as it is in the list, and with no note the app still reads
  "Por" and the one above, which may have inherited it. `authorOf` in `devices.ts` is the one place that says who let a device in.
- **The code of a link is a secret.** It is in the client's memory while the link is open, and is drawn and copied from there. It is in no
  address of the app, in nothing the browser keeps, and in no log. The owner may leave the page and come back to the
  same link while it is open. It is forgotten when the link ends, is cancelled, or runs out by this client's clock. No
  link is made by an address: only by the button.
- **"Link cancelado" is said when the service said so.** Until then the link lets a device in, so it stays on screen with its
  time running. With no connection, or when the service does not do it, the page says that the link was not cancelled and
  why. A cancelling is not sent later. An address that only this computer opens, or one too long for a code, has no code to
  point a camera at.
- **A device that came in** is said over the list, and over the conversation on a phone, until the owner says that they
  know it, on any device. "Não fui eu" opens that device in the list.

## Making a bot

The plus button has "Novo bot", at `#/novo-bot`, when the service is on version 5 and says that it makes bots. The first bot
of all is made one question at a time. From the second on one page has every field, and starts with how the last bot works.

- **The draft and the request asked for are kept** in `localStorage` (`foldbots.newBot`), so a reload loses neither. A request whose
  answer was lost goes again with the same id, and the service makes one bot, not two. While it is on its way the page stays as it was asked for.
- **A request with no answer goes only to a service that this device is still in.** One address can lead to two computers, one after the
  other, as the end of a tunnel does. A device that is refused lets go of the bot or the channel it asked for, with a link or
  without, before it uses the link. The draft is still there when the link lets the device in, because it goes only by a press.
- **What was asked of one computer is never sent to another at the same address.** Each service has its own id for this browser, which is kept
  beside the request: the id of the service whose space was on the screen. When the space comes from a service with another id, as in a tab
  left open while a second one paired, all that has no answer ends before anything goes: a text comes back to the owner as not sent, and the draft stays. A request that an older version of the app
  kept has no id: it is of the first service that takes it, and gets the id of that one before it goes.
- **The tabs of one browser share what is kept** (`kept.ts`). A tab erases only what it wrote itself or loaded with, and opening the page
  writes nothing. A bot or a channel that another tab asked for and has no answer yet is never written over. Of two drafts, the last one
  typed is kept. So of two requests in two tabs only the first is kept, and while it waits the other tab's draft is in its memory alone.
- **Nothing is made up about folders.** The list is the service's, a page at a time, and a folder says why it cannot be used. The name of a new
  folder is a guess until the service answers with the one it made.
- **What the service does not offer** shows as locked, with why. Without the ability to use a folder that exists, only a new one is offered.
- **A bot in a folder of the owner's is told on every other device**, one bot at a time or all those of one device together, until
  the owner dismisses it on a device that did not put it there. "Não fui eu" opens what to do. A bot that was put in more
  than one folder offers to show the others. These notices and those of devices that came in are one queue:
  the devices first, with those of an update by the hour of each, then the folders, and last what this device cannot dismiss.
- **A service older than version 5** makes no bot: the plus button stays as it was, the addresses of these pages lead home, and an empty space reads as it did.

## Editing a bot

The page that edits a bot opens from the pencil of its conversation and from the menu of its row: held for 480 ms, by the
right button, the menu key or Shift+F10. It holds only what the owner changed, so the rest follows the service. "Salvar" sends
that in one command, all or nothing, and leaving without it loses the changes and says so.

- While the bot works, its folder, its strength and how it acts have a lock, with "Pausar agora". The rest changes at once.
- Another folder makes the bot forget, and a removal is for good. Each says what goes and what stays, and asks for a second press
  that counts 500 ms after the question was on screen. Anything the question says that changes withdraws it, and so does the bot
  starting to work, the button moving, Escape and "Cancelar".
- A bot in a pause keeps what the owner writes until "Retomar". When no more messages can wait, the text stays in the field.
- A bot that was removed stays in the list, to be read. The state has the newest, and the list reads the older ones.
- A bot written in a file on the computer has no pencil and no "Editar". It is still talked to and paused.
- Two minutes after the owner wrote with no sign of the bot, the conversation says that it did not answer and what to look at. The
  contract has no word for it: a bot that takes long, one with nothing to say and one whose login ended look the same.

Each part is there only where the service says it does it: `editBots`, `changeFolder`, `pauseBots`, `removeBots`. With none, and with
a service on version 4, there is no pencil and no menu, and an address of these pages leads to the list.

## Making a channel

"Novo canal" in the plus button opens `#/novo-canal`, and a channel is changed or removed at `#/c/<channel>/editar`, when the
service is on version 5 and lists the `channels` ability. A channel has a name of its own in the space and two to eight bots.

- **The request asked for is kept** in `localStorage` (`foldbots.newChannel`) until its answer comes. One whose answer was lost
  goes again with the same id, and is one channel. When the service no longer knows the id and finds the name taken, the channel
  of that name with those bots is the one it made. What was only filled in is kept nowhere: leaving the page loses it, and the app says so.
- **An edit says only what changed**, and the rest follows other devices while the page is open. A channel that was left with
  one bot, or none, can still get another name.
- **A removal takes two presses on the same button**, under the rule of a device's (`still.ts`). It never waits for a connection.
  When the connection ends before the answer, the next list of channels says whether it happened.
- **Bots and channels are at most a hundred together**, in all the spaces. The page says so before the form.
- **A change or a new channel that waits for its answer is sent again** to a version 5 service that lists no `channels` any more,
  on purpose, as a new bot is: the service answers `notOffered`, or what it had answered before. One of version 4 is sent nothing.
- **Without the ability** the menu stays as it was, those addresses lead home, and an empty channel reads as it did.

## Updating FoldBots

"Atualização" is a row of the settings, between "Aparelhos" and "Aparência", and a page at `#/ajustes/atualizacao`. It is there when
the service is on version 6 and says that it updates (`updates`). Without that there is no row, the address leads to the
settings, and nothing is looked for. No command of version 6 goes to an older service. A notice that an update left is shown without the ability too, as the contract has it.

- **The app looks when the page opens, once a minute at most**, and never by itself after. The page does not look while it has
  to say how the last update ended, that it was left, or that a new version runs: the answer would take that away unread. This
  browser keeps in `localStorage` (`foldbots.seenUpdates`) which of them the owner saw, so each holds the look back once.
- **Two presses on the same button begin it**, as in a removal, the second at least half a second after the question was on
  screen. Another version that comes out between the two takes the question back. A start whose answer was lost goes again with the
  same id, for a minute. Later than that it does not: bots would stop when nobody looks any more.
- **"Cancelar a atualização" names the update that is on screen**, on whichever device began it. The page says "Cancelando…" until the service
  says that it is over, and then who left it, when that was another device. An answer that comes after the change says that it was too late.
- **That an update did not begin is said only of what the state shows.** A start that lost its answer goes again for a minute. After it, the
  state is read first, and an update in it that was not there at the press takes the place of the refusal, also of one already on screen.
- **What a change does to a bot at work is said, and not what comes after.** The bot stops in the middle. It may go on by itself or
  not, by how the engine is set, so no sentence promises either.
- **While the version changes** a band is over whatever is open, in place of "Sem conexão. Tentando de novo…", and only when the
  last thing the service said was that it changes. The owner reads and writes on. What they send stays in the field. After twelve minutes the band says what to run at the computer.
- **The page loads itself again** when the service is back on another version than the one the page came with: by itself
  when nothing is lost, and else once the owner sent it. A message counts as sent when the service took it. "Recarregar" asks first, unless all was copied.
  `hasUnsent` in `memory.ts` alone says whether anything is lost. A field whose text lives in its component tells of it by `useTyped`, and
  `update.test.tsx` counts the fields of every file, so a new one that is left out fails there. A search holds nothing back.
  This tab keeps in `sessionStorage` (`foldbots.updated`) that it did, to say so once.
- **The other devices are told who began it**, in the queue of the notices, by the hour of each. The device that began it sees no
  notice of its own, and says on any page when its update failed, until the owner reads why. "1 de 2" counts only what is known to come: `waiting` can count notices of this device.

### What changed, for the owner

`changes.pt-BR.json` holds what the owner notices from one version to the next. Whoever changes something that the owner sees adds
one sentence at the top, in the same change. Nothing in the app reads it: the updater shows the sentences of the new version that the
running version does not have, compared letter by letter.

```json
["Em Ajustes, Aparelhos mostra quem pode abrir o FoldBots."]
```

It is one JSON array of strings, the newest first. The rules of a sentence are in `docs/update-files.md` ("What changed"), and the
updater holds them: a file that breaks one offers a version with no sentence at all. `src/core/changes.test.ts` checks the ones a
program can tell here. A change the owner does not notice adds nothing.

## The service's address

Nothing is built in. The app takes the first that says something:

1. `<meta name="foldbots-service" content="…">` in the page, which whoever serves the page fills in.
   The central service serves the build itself when its configuration names the folder (`web`), and
   writes its own path there.
2. `VITE_FOLDBOTS_SERVICE_URL` at build time.

It is a `ws:` or `wss:` address, an `http:` or `https:` one, or a path on the page's own host
(`/service`). With none, the app says that this installation has no address, and connects to nothing.

## Who the client is

The contract says it (`crates/client-contract/src/connection.rs`): the app offers a key as a
WebSocket subprotocol, and the service gives that key one `clientId` on every connection. The app
draws the key the first time it opens in a browser and keeps it in IndexedDB, where a tab finds the key or keeps
its own in one step, and the others wait. `localStorage` has no such step, and the browser's locks do not give it one: under a
lock a tab may still read there what another replaced. A key an older build kept in `localStorage` goes on. The tabs of one
browser are one client, and the service takes 8 connections of one client. A browser that keeps
nothing is a new client on each load, which no service lets in for good: the page says
that it does not keep its key, and leaves the link unused, or it would be spent on a page. A browser that does not
answer counts as one that keeps nothing after 15 seconds, in which the page says that it connects. The time a page stands
still, as on a phone put away, does not count. The key is an identity and not a login. The login is a cookie that
the service gives the browser when the owner authorises it, which no script can read
(`crates/client-contract/src/entry.rs`). Without it the connection is refused with HTTP 401.

What the cookie needs beside it depends on the address the page was opened by:

| The page was opened | The cookie | The key |
|---|---|---|
| On the computer, by `http://127.0.0.1` or `localhost` | Goes to every program with a page there | Must be the one the cookie was given for. A browser that lost it needs a new link |
| On another device, by the service's outside address (`https:`) | `Secure`, and that host's alone | Says nothing of who it is. A browser that lost it, as Safari does to a page not used for a week, makes a new one and stays the same device |

The page does the same in both: it offers its key and never learns which it was. It opens its socket over `wss:` when it
was opened over `https:`.

**Before it connects, the page asks the service whether this device is in** (`POST /session`): on each load, and
again after a connection that failed before it opened. A browser says nothing of a refused upgrade, and this does. After a
connection that was open and broke, it connects first and asks only if that fails. So a device removed while its network was
gone tries once, is refused, asks, and stops.

| The answer | What the page takes it for |
|---|---|
| 204 | The device is in. It connects |
| 401 with a reason | The device is not in, and the reason says why: never authorised, removed, or 90 days without use. It opens no connection and asks no more. A reason it does not know is "never authorised" |
| 404 | A service from before this question. It connects, as it always did |
| Anything else, a 401 with no reason too, or no answer | It cannot tell. It connects, and what the connection hears is what the page says. It never asks for a new link |

An address `/pair#<code>` is a link that authorises one device, once. The page takes the code out of the address
and of the history entry before it does anything else, and holds it in memory until the service answered. The code is sent
in the body of one request, `POST /pair`, and again only when no answer came, or one that says nothing of the link, or when the browser was left without a good credential (below). A browser that is in already does not use the link, and says so until the owner goes on. A code that is not whole is sent to no one, and the page says that the link is cut; of one the service does not know it says that the link is good no more. Before a link is used, the owner names the device: the page suggests
the browser and the system, and nothing is sent until "Entrar". While
the page cannot tell whether it is, it waits and keeps the link. Tabs that open links at once take turns, by the
browser's own lock (`navigator.locks`), which a browser gives only on `https:` and on the computer itself.

Once the link let the device in, the page asks `/session` again before it says so. Without turns the browser may be left
with the older of two credentials, which is good no more: the page then uses the link again, and the service gives the same
key a new one. After four times it says that the browser keeps nothing.

`POST /session` sets the cookie again, so that it lasts. The service does not set one it replaced: a question that brings the
old cookie, and waited behind a pairing in another tab or came up to 20 seconds after it, gets HTTP 503 and no cookie, and the
page connects with the new one. That is for the tab with no link, which asks without waiting for its turn. One that comes later
still is told "never authorised", and its page has asked again by then: it waits 15 seconds for an answer. One order is left to
the turns alone: an answer that left the service before the pairing, and reaches the browser after it, puts the
old cookie back. The page that used the link then hears 503 for those 20 seconds, and uses it again after them.

A tab that was open while another got the new credential loses its connection as at a stop of the service, and comes back by
itself.

**Where the code stays all the same.** The browser writes the address down before the page runs: in its history and in the
files it restores a session from. Its log of times (`performance`, the `navigation` entry) keeps it until the next load.
No page can erase any of these. A code that was used lets no one else in. One that was not, because this browser was in
already or keeps no key, lets in whoever reads it there, until the link is over.

When the service ends the connection because the device was removed, or answers 401, the page drops all it held of
the space, from memory, the screen and the address, and connects no more until it is loaded again. What was written
and not sent goes with it, and the page says so.

The service takes a page it served itself, and no other. It
answers with a content policy that lets nothing inline run and nothing load from another origin: a
`<style>` or `<script>` element with text in it, a `style` attribute in markup, and a `data:` address do
not work there. `mise run web-central` holds the app to it. React's `style` property does work. It tells a ninth tab
why it closes, and that has its sentence. A page from another origin gets HTTP 403, another port of the same computer
included, and in the owner's own browser too. So a build that something else serves reaches no service: `web` is the way.
A service that is
down, a network that is gone and an upgrade refused with an HTTP status look the same to a page, by
the browser's own rule, and show the same sentence: the app cannot reach the service.

## A service on version 2

The app says hello with version 6, and a version 2 service takes it. From then on the app shows
what that service tells: a message that stopped gives no reason, a request is headed by general
words, how a request ended is known only for those that ended while the page was open, and nothing
says the space is full. The app never asks it for the requests that ended, and sends it no `ping`:
that service would remember each one among the client's commands. So the app learns that the network
went silent only from a command that gets no answer.

## A slow network

A page hears of a frame only when all of it arrived. While a long one is on its way, nothing tells it
from silence, and no code in a page can. So a connection given up for silence doubles the wait of the
next, from 15 seconds after a ping to 240, and does not start the waits between connections over. The
first ping answered in time takes both back. A frame that needs more than about 250 seconds never
arrives, which for the largest is a line under 9 kB a second; the app then asks for it less and less
often, up to every 30 seconds after each try. The price is on a network that died: after four
connections in a row given up for silence, the app takes up to 250 seconds to notice the fifth. A
command without an answer is borne for as long at most, whatever else arrives. Until then the page
looks connected: no banner says that nothing comes. What the owner sends meanwhile says that it is
being sent, and goes again on the next connection.

## A full space

While the service says the space is full, it refuses the owner's messages as it does the bots'. The
list says so, or the open conversation, after its last message, with the way out: a larger bound in the service's configuration
(`storedBytes`), and a restart. That takes no message. A refused message stays in the conversation
with its whole text, until the owner sends it again or drops it. It lives in the page, as every
message not sent does, so a reload loses it.
