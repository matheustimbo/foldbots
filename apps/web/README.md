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
| `src/core/` | The client core, free of React, on version 4 of the client contract, of which it shows neither the devices nor their links yet. It works with a service on version 3, which is what there is, and also with a service on version 2, which says less (below). `model.ts` is the pure state: it takes each command sent and each frame received, and replays `crates/client-contract/sequences/` to their recorded ends. `client.ts` connects, sends, and reads again: hello, the state, then the events, with a bounded number of reads after a loss. It gives up a service that says nothing within the contract's bound. `transport.ts` is the seam: the text of one frame at a time. `socket.ts` is the transport to a real service, `address.ts` where that service is, `key.ts` who this client is to it |
| `src/ui/` | The screens. `seen.ts` knows whether the whole of a request was on screen. A bot's face is a Foldie from `packages/foldies`: `face.ts` turns the contract's look and activity into it, `reactions.ts` holds what its faces react to. `RequestDetail.tsx` and `Questions.tsx` show the whole of a request, by kind. `words.ts` has a sentence for each activity, refusal, way a request ends and reason a message stopped, and the heading of each kind of request. `text.tsx` holds what makes chosen text safe to show: cleaned names, bidi isolation, wrapping, and characters written out |
| `src/i18n/` | Every string, in one catalogue per language |
| `src/theme/tokens.css` | Generated from `design/tokens.json` by `design/tokens2css.mjs`. Do not edit |
| `mock/` | The in-memory service and its scenarios, behind the same seam and the same decoders as the socket, and a WebSocket server in Node (`socket-server.mjs`) for the tests that need a real one. Tests and `--mode mock` only: a production build fails when a module of it ships (`vite.config.ts`), and `scripts/check-bundle.mjs` fails on any of its strings in the build |

On the mock, `?scenario=ordinary` shows the ordinary return, `?scenario=requests` one request of
each kind and a channel with two bots, `?scenario=pair` two requests of one bot, `?scenario=hostile`
bots that choose hostile text (an unbroken run, a very long request, a bidi override, invisible
characters in names), and `?refuse=<reason>` makes the service refuse the owner's first message or
answer (`busy`, `invalid`, ...).

A bot's name shows with every character a reader may not see (controls, bidi overrides and isolates,
zero widths, separators, fillers and blanks) replaced by a space, then trimmed, so it cannot reorder
the app's sentence or hide part of itself. Two names that differ only in those characters show the
same, as two equal names do. The list is `src/ui/invisible.ts`, which `scripts/invisible.mjs` writes
from the table `mise run unicode-tables` checks. An emoji keeps its joiners. A name with nothing
visible left shows as "Bot sem nome". A message keeps its text as sent, isolated in its own
direction.

A command, a path, and every line a bot says of a request show whole. Each character that could hide
or reorder the rest is written out, such as `\u{202E}`; in a command or a path, also the joiners
inside an emoji and every space but the common one. What the service knows (the command, the files)
stands apart from what the bot says, which is under the bot's name. An approval waits until the
whole request was read by this client on this connection, and every part of it was on screen since:
inside the window, and not cut by anything that scrolls around it. For a second after an answer no
other request can be approved, because the next one may have moved under the pointer. A kind of
request this build does not know can only be refused.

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
draws the key the first time it opens in a browser and keeps it in `localStorage`. The tabs of one
browser are one client, and the service takes 8 connections of one client. A browser that keeps
nothing is a new client on each load. The key is an identity and not a login: the service has none
yet.

The service takes a page it served itself, or one from an origin of its configuration (`origins`). It
answers with a content policy that lets nothing inline run and nothing load from another origin: a
`<style>` or `<script>` element with text in it, a `style` attribute in markup, and a `data:` address do
not work there. `mise run web-central` holds the app to it. React's `style` property does work. It tells a ninth tab
why it closes, and that has its sentence. A page from another origin gets HTTP 403. A service that is
down, a network that is gone and an upgrade refused with an HTTP status look the same to a page, by
the browser's own rule, and show the same sentence: the app cannot reach the service.

## A service on version 2

The app says hello with version 4, and a version 2 service takes it. From then on the app shows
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
conversation says so above the field, with the way out: a larger bound in the service's configuration
(`storedBytes`), and a restart. That takes no message. A refused message stays in the conversation
with its whole text, until the owner sends it again or drops it. It lives in the page, as every
message not sent does, so a reload loses it.
