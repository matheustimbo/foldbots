// The pure model against the contract: every recorded sequence replayed to its recorded end, and
// the rules a sequence does not reach.
import {
  ApprovalToken,
  BotId,
  BotRequestId,
  ChannelId,
  ClaimedSummary,
  ClientId,
  CommandId,
  CommandLine,
  MessageId,
  PersonId,
  Timestamp,
  decodeCommandEnvelope,
  decodeServiceFrame,
  encodeCommandRejection,
  type Bot,
  type BotRequest,
  type Channel,
  type Command,
  type Event,
  type Message,
  type Reply,
  type RequestSummary,
  type StateRead,
} from "@foldbots/client-contract";
import { describe, expect, it } from "vitest";
import { notYetPlayed, recorded, recordedNames, sequences } from "../../mock/sequences.ts";
import { ENDED_HELD, MESSAGES_HELD, disconnected, endedBefore, endedLines, initialState, received, refused, sent, shownHistory, type ClientState } from "./model.ts";

const outcome = (reply: Reply): string =>
  reply.type === "commandAccepted" ? (reply.alreadyApplied ? "alreadyApplied" : "accepted") : reply.type === "commandRejected" ? `rejected ${encodeCommandRejection(reply.reason)}` : "answered";

describe("the recorded sequences", () => {
  it("are all here", () => {
    expect(recordedNames).toEqual([
      "approve_with_token.json",
      "bot_made_again.json",
      "bot_removed_while_read.json",
      "device_chain.json",
      "ended_older_than_page.json",
      "failed_message.json",
      "lost_piece.json",
      "notice_seen_late.json",
      "notices_of_removed_bots.json",
      "older_page_after_state.json",
      "reconnect_mid_stream.json",
      "request_place.json",
      "silent_peer.json",
    ]);
    expect(Object.keys(sequences)).toHaveLength(recordedNames.length - notYetPlayed.length);
  });

  it.each(Object.entries(sequences))("%s ends in its recorded state", (_, { steps, expected }) => {
    let state = initialState;
    let ignored = 0;
    const commands: Record<string, string> = {};
    for (const { step, envelope } of steps) {
      if (step === "send") state = sent(state, decodeCommandEnvelope(JSON.stringify(envelope)));
      else if (step === "disconnect") state = disconnected(state);
      else if (step === "receive") {
        const frame = decodeServiceFrame(JSON.stringify(envelope));
        const next = received(state, frame);
        if ("commandId" in frame) commands[frame.commandId] = outcome(frame.reply);
        else if (next === state) ignored++;
        state = next;
      }
    }
    // The time that passes with nothing said is the client's, not the state's: socket.test.ts plays it.
    // The devices and their links are of version 4, the removed bots, the notices, and what a command
    // made of version 5, and this app holds none of them yet.
    const { liveness, devices, links, removedBots, notices, made } = expected;
    expect({ ...recorded(state), ignored, commands, liveness, devices, links, removedBots, notices, made }).toEqual(expected);
    // Every command had its final answer, so nothing is left waiting for one.
    expect([...state.pending.keys()]).toEqual([]);
  });
});

const AT = Timestamp("2026-12-21T10:00:00Z");
const OWNER = PersonId("p-owner");
const BENTO = BotId("bot-bento");
const DM = ChannelId("ch-bento");
const OTHER = ChannelId("ch-coral");
const ASK = BotRequestId("req-1");
const ME = ClientId("client-me");

const bot = (over: Partial<Bot> = {}): Bot => ({
  botId: BENTO,
  name: "Bento",
  role: "",
  look: { shape: "cat", color: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" },
  pinned: false,
  activity: "idle",
  ...over,
});
const channel = (over: Partial<Channel> = {}): Channel => ({ channelId: DM, name: null, botIds: [BENTO], unread: 0, readUpTo: null, lastMessage: null, ...over });
const message = (id: string, over: Partial<Message> = {}): Message => ({
  messageId: MessageId(id),
  channelId: DM,
  author: { kind: "bot", botId: BENTO },
  sentAt: AT,
  text: id,
  attachments: [],
  state: "complete",
  ...over,
});
const summary: RequestSummary = { requestId: ASK, botId: BENTO, channelId: DM, openedAt: AT, title: "Posso rodar este comando?", summary: ClaimedSummary("Posso enviar?") };
const whole: BotRequest = { ...summary, machine: "torre", reason: null, detail: { kind: "runCommand", command: CommandLine("git push"), directory: null, destination: [] }, approvals: ["approveOnce"], refusals: ["deny"] };
const stateRead = (over: Partial<StateRead> = {}): StateRead => ({ type: "stateRead", position: 10n, space: { name: "Lume" }, owner: OWNER, bots: [bot()], channels: [channel()], requests: [], away: null, ...over });

let ids = 0;
/** Sends `command` and gives it `reply`. */
const ask = (state: ClientState, command: Command, reply: Reply): ClientState => {
  const commandId = CommandId(`command-${++ids}`);
  return received(sent(state, { commandId, command }), { commandId, at: AT, reply });
};
const event = (state: ClientState, value: Event, seq = (state.position ?? 0n) + 1n): ClientState => received(state, { seq, at: AT, event: value });
const live = (over: Partial<StateRead> = {}): ClientState => ask(ask(initialState, { type: "hello", contractVersion: 2 }, { type: "welcome", contractVersion: 2, oldestContractVersion: 2, clientId: ME }), { type: "readState" }, stateRead(over));
const page = (state: ClientState, messages: readonly Message[], hasOlder = false, before?: string) =>
  ask(state, { type: "readMessages", channelId: DM, ...(before === undefined ? {} : { before: MessageId(before) }) }, { type: "messagesRead", position: state.position ?? 0n, channelId: DM, messages, hasOlder });
const held = (state: ClientState) => state.histories.get(DM)?.messages.map((m) => m.messageId);

describe("events", () => {
  it("counts a piece's place in code points, not UTF-16 units", () => {
    let state = page(live(), [message("m-1", { text: "👩\u200D💻", state: "writing" })]);
    state = event(state, { type: "messageAppended", messageId: MessageId("m-1"), channelId: DM, offset: 3, text: " oi" });
    expect(state.owed.pages.size).toBe(0);
    state = event(state, { type: "messageFinished", messageId: MessageId("m-1"), channelId: DM, length: 6 });
    expect(state.histories.get(DM)?.messages[0]).toMatchObject({ text: "👩\u200D💻 oi", state: "complete" });
  });

  it("changes nothing but the position for a kind it does not know, and for version 1 kinds", () => {
    const before = page(live(), [message("m-1")]);
    const unknown = event(before, { type: "$unknown", raw: { type: "botWaved" } });
    expect(unknown).toEqual({ ...before, position: 11n });
    expect(event(before, { type: "messageDelta", messageId: MessageId("m-1"), delta: "?" })).toEqual({ ...before, position: 11n });
  });

  it("owes the state for a bot, a channel or a request it should hold and does not", () => {
    const ghost = BotId("bot-ghost");
    for (const lost of [
      { type: "botActivityChanged", botId: ghost, activity: "idle" },
      { type: "messageCreated", message: message("m-1", { channelId: OTHER }) },
      { type: "messageCreated", message: message("m-1", { author: { kind: "bot", botId: ghost } }) },
      { type: "messageAppended", messageId: MessageId("m-1"), channelId: OTHER, offset: 0, text: "" },
      { type: "messageFinished", messageId: MessageId("m-1"), channelId: OTHER, length: 0 },
      { type: "unreadChanged", channelId: OTHER, unread: 1, readUpTo: null },
      { type: "channelPreviewChanged", channelId: OTHER, preview: { messageId: MessageId("m-1"), author: { kind: "bot", botId: BENTO }, sentAt: AT, text: "" } },
      { type: "botRequestOpened", request: { ...summary, botId: ghost } },
      { type: "botRequestResolved", requestId: ASK, channelId: DM, resolution: { by: "expired" } },
    ] satisfies Event[]) {
      expect(event(live(), lost).owed.state, lost.type).toBe(true);
    }
    expect(event(live(), { type: "botChanged", bot: bot({ botId: ghost }) }).owed.state).toBe(false);
  });

  it("keeps why a message failed, and takes one whose reason the service did not say", () => {
    const writing = page(live(), [message("m-1", { text: "oi", state: "writing" })]);
    const failed = (over: object) => event(writing, { type: "messageFailed", messageId: MessageId("m-1"), channelId: DM, length: 2, ...over }).histories.get(DM)?.messages[0];
    expect(failed({ reason: "spaceFull" })).toMatchObject({ state: "failed", failure: "spaceFull" });
    expect(failed({ reason: { raw: "tired" } })).toMatchObject({ state: "failed", failure: { raw: "tired" } });
    expect(failed({})).not.toHaveProperty("failure");
  });

  it("knows whether the space is full from the state and from the event, and not from an older service", () => {
    expect(live().spaceFull).toBeNull();
    expect(live({ spaceFull: false }).spaceFull).toBe(false);
    expect(event(live({ spaceFull: false }), { type: "spaceFullChanged", full: true }).spaceFull).toBe(true);
  });

  it("ignores a message's events when it holds the channel but not the message", () => {
    const state = event(page(live(), []), { type: "messageAppended", messageId: MessageId("m-old"), channelId: DM, offset: 9, text: "?" });
    expect(state.owed).toEqual({ state: false, pages: new Set() });
  });

  it("dismisses only the notice the event names", () => {
    const state = live({ away: { since: AT, counts: [], dismissed: false } });
    expect(event(state, { type: "awayDismissed", since: Timestamp("2026-12-20T10:00:00Z") }).away?.dismissed).toBe(false);
    expect(event(state, { type: "awayDismissed", since: AT }).away?.dismissed).toBe(true);
  });

  it("puts a channel first when its preview changes, whatever the preview's time says", () => {
    const preview = (sentAt: string) => ({ messageId: MessageId("m"), author: { kind: "bot" as const, botId: BENTO }, sentAt: Timestamp(sentAt), text: "" });
    const state = live({
      channels: [channel({ lastMessage: preview("2026-12-21T09:00:00Z") }), channel({ channelId: OTHER, lastMessage: preview("2026-12-21T09:00:00.5Z") })],
    });
    expect(state.recent).toEqual([OTHER, DM]);
    expect(event(state, { type: "channelPreviewChanged", channelId: DM, preview: preview("2020-01-01T00:00:00Z") }).recent).toEqual([DM, OTHER]);
  });

  it("holds a bounded history however many messages arrive, and says older ones exist", () => {
    let state = page(live(), []);
    for (let i = 0; i < MESSAGES_HELD + 50; i++) state = event(state, { type: "messageCreated", message: message(`m-${i}`) });
    expect(held(state)).toHaveLength(MESSAGES_HELD);
    expect(held(state)?.at(-1)).toBe(`m-${MESSAGES_HELD + 49}`);
    expect(state.histories.get(DM)?.hasOlder).toBe(true);
  });
});

describe("history pages", () => {
  it("shows what was on screen while the pages a state read dropped are read again", () => {
    let state = page(page(live(), [message("m-3"), message("m-4")], true), [message("m-1"), message("m-2")], false, "m-3");
    const shown = () => shownHistory(state, DM)?.messages.map((m) => m.messageId);
    state = ask(state, { type: "readState" }, stateRead({ position: 20n }));
    expect(held(state)).toBeUndefined();
    expect(shown()).toEqual(["m-1", "m-2", "m-3", "m-4"]);
    // The newest page meets what was shown: the rest stays above it until it is read again.
    state = page(state, [message("m-4"), message("m-5")], true);
    expect(held(state)).toEqual(["m-4", "m-5"]);
    expect(shown()).toEqual(["m-1", "m-2", "m-3", "m-4", "m-5"]);
    state = page(state, [message("m-1"), message("m-2"), message("m-3")], false, "m-4");
    expect(state.faded.size).toBe(0);
    expect(shown()).toEqual(["m-1", "m-2", "m-3", "m-4", "m-5"]);
  });

  it("drops what was on screen when the newest page does not meet it", () => {
    let state = ask(page(live(), [message("m-1")]), { type: "readState" }, stateRead({ position: 40n }));
    state = page(state, [message("m-30"), message("m-31")], true);
    expect(shownHistory(state, DM)?.messages.map((m) => m.messageId)).toEqual(["m-30", "m-31"]);
  });

  it("tells why a page was not read, until it is asked again", () => {
    const state = ask(live(), { type: "readMessages", channelId: DM }, { type: "commandRejected", reason: "notFound" });
    expect(state.pageRefusals.get(DM)).toBe("notFound");
    expect(sent(state, { commandId: CommandId("again"), command: { type: "readMessages", channelId: DM } }).pageRefusals.size).toBe(0);
    // A reply of a kind this build does not know answers the read, and brings no page.
    expect(ask(live(), { type: "readMessages", channelId: DM }, { type: "$unknown", raw: { type: "x" } }).pageRefusals.get(DM)).toBe("unknownReply");
  });

  it("drops a page of a channel it did not ask for", () => {
    const state = ask(live({ channels: [channel(), channel({ channelId: OTHER })] }), { type: "readMessages", channelId: DM }, { type: "messagesRead", position: 10n, channelId: OTHER, messages: [], hasOlder: false });
    expect(state.histories.size).toBe(0);
  });
});

describe("the owner's own messages", () => {
  const POST = CommandId("post-1");
  const post = (state: ClientState) => sent(state, { commandId: POST, command: { type: "postMessage", channelId: DM, text: "oi", attachments: [] } });
  const mine = message("m-9", { author: { kind: "person", personId: OWNER }, text: "oi", commandId: POST });
  const accept = (state: ClientState) => received(state, { commandId: POST, at: AT, reply: { type: "commandAccepted", alreadyApplied: false } });

  it("replaces the echo with the message that names its command, before or after the reply", () => {
    const start = post(page(live(), []));
    expect(start.outgoing).toEqual([{ commandId: POST, textId: POST, channelId: DM, text: "oi", status: "sending" }]);
    const eventFirst = event(start, { type: "messageCreated", message: mine });
    expect(eventFirst.outgoing).toEqual([]);
    expect(accept(eventFirst).outgoing).toEqual([]);
    const replyFirst = accept(start);
    expect(replyFirst.outgoing).toMatchObject([{ status: "accepted" }]);
    expect(event(replyFirst, { type: "messageCreated", message: mine }).outgoing).toEqual([]);
  });

  it("keeps the echo through another message with the same text", () => {
    const other = event(post(page(live(), [])), { type: "messageCreated", message: { ...mine, commandId: CommandId("post-of-another-client") } });
    expect(other.outgoing).toHaveLength(1);
  });

  it("drops an accepted echo once a newest page read after it arrives, and keeps one still on its way", () => {
    expect(page(accept(post(live())), [mine]).outgoing).toEqual([]);
    // Sixteen newer messages pushed it off the page: the page was read after it was accepted, so it is history.
    expect(page(accept(post(live())), [message("m-50")], true).outgoing).toEqual([]);
    expect(page(post(live()), [message("m-1")]).outgoing).toHaveLength(1);
    expect(page(post(live()), [mine]).outgoing).toEqual([]);
  });

  it("shows a refused one with its reason, and holds a busy one until the caller gives up", () => {
    const reject = (reason: "invalid" | "busy") => received(post(live()), { commandId: POST, at: AT, reply: { type: "commandRejected", reason } });
    expect(reject("invalid").outgoing).toMatchObject([{ status: "failed", refusal: "invalid" }]);
    expect(reject("busy").outgoing).toMatchObject([{ status: "sending" }]);
    expect(reject("busy").pending.has(POST)).toBe(true);
    expect(refused(reject("busy"), POST, "busy").outgoing).toMatchObject([{ status: "failed", refusal: "busy" }]);
  });
});

describe("requests", () => {
  const token = ApprovalToken("UmVhZE9uZVdlYjFSZXFQdXNoMQ");
  const read = (state: ClientState, request = whole) => ask(state, { type: "readRequest", requestId: ASK }, { type: "requestRead", request, approvalToken: token });
  const waiting = () => live({ requests: [summary] });
  const ends = (state: ClientState, by: ClientId) => event(state, { type: "botRequestResolved", requestId: ASK, channelId: DM, resolution: { by: "client", clientId: by, answer: "approveOnce" } });

  it("holds the whole request with its token until it ends, and says how it ended and where", () => {
    const state = read(page(waiting(), [message("m-1")]));
    expect(state.details.get(ASK)?.approvalToken).toBe(token);
    const done = ends(state, ME);
    expect(done.requests).toEqual([]);
    expect(done.details.size).toBe(0);
    expect(done.ended).toEqual([{ request: summary, resolution: { by: "client", clientId: ME, answer: "approveOnce" }, after: "m-1" }]);
  });

  it("drops a whole request it did not ask for, or that ended meanwhile", () => {
    expect(read(waiting(), { ...whole, requestId: BotRequestId("req-2") }).details.size).toBe(0);
    expect(read(live()).details.size).toBe(0);
  });

  describe("their lines in the log", () => {
    const opened = (minute: number) => Timestamp(`2026-12-21T10:${String(minute).padStart(2, "0")}:00Z`);
    const old = (id: string, minute: number, after?: string | null): RequestSummary => ({
      ...summary,
      requestId: BotRequestId(id),
      openedAt: opened(minute),
      ...(after === undefined ? {} : { place: { after: after === null ? null : MessageId(after) } }),
    });
    const endedPage = (state: ClientState, requests: readonly RequestSummary[], hasOlder = false, before?: string) =>
      ask(
        state,
        { type: "readEndedRequests", channelId: DM, ...(before === undefined ? {} : { before: BotRequestId(before) }) },
        { type: "endedRequestsRead", position: 10n, channelId: DM, requests: requests.map((request) => ({ request, resolution: { by: "expired" } })), hasOlder },
      );
    const lines = (state: ClientState) => Object.fromEntries([...endedLines(state, DM)].map(([after, all]) => [String(after), all.map((e) => e.request.requestId)]));
    const messages = [message("m-1", { sentAt: opened(10) }), message("m-2", { sentAt: opened(20) })];

    it("stand where the bot asked, in the order it asked", () => {
      const state = endedPage(page(live(), messages), [old("a", 5, null), old("b", 12, "m-1"), old("c", 13, "m-1"), old("d", 30, "m-2"), old("e", 40, "m-1")]);
      // The last one's times say otherwise: a clock may be wrong, and the place is not.
      expect(lines(state)).toEqual({ null: ["a"], "m-1": ["b", "c", "e"], "m-2": ["d"] });
    });

    it("wait for the page of messages they stand among", () => {
      const state = endedPage(page(live(), messages, true), [old("a", 5, "m-0"), old("b", 12, "m-1")]);
      expect(lines(state)).toEqual({ "m-1": ["b"] });
      expect(lines(page(state, [message("m-0", { sentAt: opened(1) })], false, "m-1"))).toEqual({ "m-0": ["a"], "m-1": ["b"] });
    });

    it("go by the times when the service does not know the place", () => {
      expect(lines(endedPage(page(live(), messages), [old("a", 5), old("b", 12)]))).toEqual({ null: ["a"], "m-1": ["b"] });
      expect(lines(endedPage(page(live(), messages, true), [old("a", 5)]))).toEqual({});
    });

    it("take in one that ends now, once, whether or not a page holds them", () => {
      const waits = live({ requests: [old("b", 12, "m-1")] });
      const end: Event = { type: "botRequestResolved", requestId: BotRequestId("b"), channelId: DM, resolution: { by: "withdrawn" } };
      const without = event(page(waits, messages), end);
      expect(lines(without)).toEqual({ "m-1": ["b"] });
      const both = event(endedPage(page(waits, messages), [old("a", 11, "m-1"), old("c", 13, "m-1")]), end);
      expect(lines(both)).toEqual({ "m-1": ["a", "b", "c"] });
      expect([...endedLines(both, DM).values()].flat().map((e) => e.watched)).toEqual([false, true, false]);
      expect(lines(endedPage(without, [old("b", 12, "m-1")]))).toEqual({ "m-1": ["b"] });
    });

    it("stay through a state read until they are read again, and then say how one missed ended", () => {
      const waits = live({ requests: [old("b", 12, "m-1")] });
      const shown = endedPage(page(waits, messages), [old("a", 11, "m-1")]);
      const again = ask(shown, { type: "readState" }, stateRead({ position: 12n }));
      expect(lines(again)).toEqual({ "m-1": ["a", "b"] });
      const read = endedPage(page(again, messages), [old("a", 11, "m-1"), old("b", 12, "m-1")]);
      expect(endedLines(read, DM).get(MessageId("m-1"))?.map((e) => e.resolution)).toEqual([{ by: "expired" }, { by: "expired" }]);
    });

    it("keep one that ends now out of a page it is older than, which then comes with the older page", () => {
      const waits = live({ requests: [old("a", 5, "m-1"), old("d", 30, "m-1")] });
      const end = (id: string): Event => ({ type: "botRequestResolved", requestId: BotRequestId(id), channelId: DM, resolution: { by: "withdrawn" } });
      const partial = endedPage(page(waits, messages), [old("c", 20, "m-1")], true);
      const both = event(event(partial, end("a")), end("d"));
      // The page goes back from where it was: what lies between is not skipped.
      expect(both.endedPages.get(DM)).toMatchObject({ requests: [{ request: { requestId: "c" } }, { request: { requestId: "d" } }], hasOlder: true });
      expect(endedBefore(both, DM)).toBe("c");
      // What this client saw end shows all the while, and once.
      expect(lines(both)).toEqual({ "m-1": ["a", "c", "d"] });
      expect(lines(endedPage(both, [old("a", 5, "m-1"), old("b", 12, "m-1")], false, "c"))).toEqual({ "m-1": ["a", "b", "c", "d"] });
      // A page that has them all takes in one of any age.
      const whole = event(endedPage(page(waits, messages), [old("c", 20, "m-1")]), end("a"));
      expect(whole.endedPages.get(DM)?.requests.map((e) => e.request.requestId)).toEqual(["a", "c"]);
    });

    it("are read back to the first one once no older message is left, whatever their times", () => {
      // They ended before the first message, and before the first page of them.
      const before = endedPage(page(live(), messages), [old("b", 5, null)], true);
      expect(endedBefore(before, DM)).toBe("b");
      expect(endedBefore(endedPage(before, [old("a", 4, null)], false, "b"), DM)).toBeUndefined();
      // A channel with no message.
      const empty = endedPage(page(live(), []), [old("b", 5, null)], true);
      expect(endedBefore(empty, DM)).toBe("b");
      // Not before the messages were read, nor while older ones may come.
      expect(endedBefore(endedPage(live(), [old("b", 5, null)], true), DM)).toBeUndefined();
      expect(endedBefore(endedPage(page(live(), messages, true), [old("b", 5, null)], true), DM)).toBeUndefined();
    });

    it("are read further back only while they may stand among the messages held", () => {
      const state = endedPage(page(live(), messages, true), [old("b", 12, "m-1")], true);
      expect(endedBefore(state, DM)).toBe("b");
      const more = endedPage(state, [old("a", 5, "m-0")], true, "b");
      expect(endedBefore(more, DM)).toBeUndefined();
      expect(endedBefore(page(more, [message("m-0", { sentAt: opened(1) })], false, "m-1"), DM)).toBe("a");
      // A page that brings nothing new ends it, whatever it says.
      expect(endedBefore(endedPage(state, [], true, "b"), DM)).toBeUndefined();
      expect(endedBefore(endedPage(state, [old("b", 12, "m-1")], true, "b"), DM)).toBeUndefined();
      // So does a refusal.
      expect(endedBefore(ask(state, { type: "readEndedRequests", channelId: DM, before: BotRequestId("b") }, { type: "commandRejected", reason: "notFound" }), DM)).toBeUndefined();
    });
  });

  it("says a request ended, and not how, when a state read no longer lists it", () => {
    const state = ask(waiting(), { type: "readState" }, stateRead({ position: 12n }));
    expect(state.ended).toMatchObject([{ request: { requestId: ASK }, resolution: null }]);
  });

  it("remembers the newest ended requests, and no more, whether events or a state read ended them", () => {
    expect(ENDED_HELD).toBe(30);
    const many = Array.from({ length: ENDED_HELD + 5 }, (_, i) => ({ ...summary, requestId: BotRequestId(`req-${i}`) }));
    const last = many.slice(-ENDED_HELD).map((r) => r.requestId);
    const ended = (state: ClientState) => state.ended.map((e) => e.request.requestId);
    let state = live({ requests: many });
    for (const { requestId } of many) state = event(state, { type: "botRequestResolved", requestId, channelId: DM, resolution: { by: "expired" } });
    expect(ended(state)).toEqual(last);
    expect(ended(ask(live({ requests: many }), { type: "readState" }, stateRead({ position: 12n })))).toEqual(last);
  });

  it("reads a request again after an approval the service cannot tie to a read", () => {
    const answer: Command = { type: "answerBotRequest", requestId: ASK, reply: { answer: "approveOnce", approvalToken: token } };
    const state = ask(read(waiting()), answer, { type: "commandRejected", reason: "notShown" });
    expect(state.answers.get(ASK)).toMatchObject({ status: "failed", refusal: "notShown" });
    expect(state.details.size).toBe(0);
    expect(ask(read(waiting()), answer, { type: "commandRejected", reason: "invalid" }).details.size).toBe(1);
  });
});

describe("a lost connection", () => {
  it("forgets the reads it was waiting for, and keeps the owner's commands in order", () => {
    let state = live({ requests: [summary] });
    const commands: Command[] = [
      { type: "readMessages", channelId: DM },
      { type: "postMessage", channelId: DM, text: "um", attachments: [] },
      { type: "readRequest", requestId: ASK },
      { type: "markRead", channelId: DM, upTo: MessageId("m-1") },
      { type: "readState" },
    ];
    commands.forEach((command, i) => (state = sent(state, { commandId: CommandId(`c-${i}`), command })));
    expect([...disconnected(state).pending.values()].map((c) => c.type)).toEqual(["postMessage", "markRead"]);
  });

  it("applies nothing twice when the new connection repeats an event", () => {
    const state = event(page(live(), []), { type: "messageCreated", message: message("m-1") }, 15n);
    const back = disconnected(state);
    expect(event(back, { type: "messageCreated", message: message("m-1") }, 15n)).toBe(back);
  });
});
