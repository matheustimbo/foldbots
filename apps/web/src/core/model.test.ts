// @vitest-environment node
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
  DeviceLinkCode,
  DeviceLinkId,
  MessageId,
  PersonId,
  RoutineId,
  TaskId,
  Timestamp,
  decodeCommandEnvelope,
  decodeServiceFrame,
  encodeCommandRejection,
  type Bot,
  type BotRequest,
  type Channel,
  type Command,
  type Device,
  type DeviceLinkEnding,
  type Event,
  type Message,
  type Reply,
  type RequestSummary,
  type StateRead,
} from "@foldbots/client-contract";
import { describe, expect, it } from "vitest";
import { noteLink, noteMade, recorded, recordedNames, sequences } from "../../mock/sequences.ts";
import { aftermath } from "./devices.ts";
import { ENDED_HELD, MESSAGES_HELD, disconnected, endedBefore, endedLines, initialState, linkTimeOver, newcomers, received, refused, sent, shownHistory, shutOut, type ClientState, type LinkEnding } from "./model.ts";

const ofTasks = import.meta.glob<string>("../../../../crates/client-contract/golden/v7/*_task*.json", { query: "?raw", import: "default", eager: true });
const ofRoutines = import.meta.glob<string>("../../../../crates/client-contract/golden/v8/*_{routine,run}*.json", { query: "?raw", import: "default", eager: true });
const ofFiles = import.meta.glob<string>("../../../../crates/client-contract/golden/v9/*_message_files*.json", { query: "?raw", import: "default", eager: true });
/** The recorded frames whose names start so: those of tasks are of version 7, those of routines of version 8, those of files of version 9. */
const frames = (prefix: string, of = ofTasks): [name: string, text: string][] =>
  Object.entries(of).flatMap(([path, text]) => {
    const name = path.slice(path.lastIndexOf("/") + 1);
    return name.startsWith(prefix) ? [[name, text] satisfies [string, string]] : [];
  });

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
      "update_at_the_computer.json",
      "update_changes_while_away.json",
      "update_fails_and_nothing_changed.json",
      "update_goes_back.json",
      "update_offer_gone.json",
      "update_two_devices.json",
    ]);
    expect(Object.keys(sequences)).toHaveLength(recordedNames.length);
  });

  it.each(Object.entries(sequences))("%s ends in its recorded state", (_, { steps, expected }) => {
    let state = initialState;
    let ignored = 0;
    const commands: Record<string, string> = {};
    const links: Record<string, string> = {};
    const made: Record<string, string> = {};
    for (const { step, envelope, state: held } of steps) {
      if (step === "holds") expect(recorded(state)).toMatchObject(held ?? {});
      else if (step === "send") state = sent(state, decodeCommandEnvelope(JSON.stringify(envelope)));
      else if (step === "disconnect") state = disconnected(state);
      else if (step === "receive") {
        const frame = decodeServiceFrame(JSON.stringify(envelope));
        const next = received(state, frame);
        if ("commandId" in frame) commands[frame.commandId] = outcome(frame.reply);
        else if (next === state) ignored++;
        state = next;
      }
      noteLink(links, state);
      noteMade(made, state);
    }
    // The time that passes with nothing said is the client's, not the state's: socket.test.ts plays it.
    const { liveness } = expected;
    expect({ ...recorded(state), ignored, commands, liveness, links, made }).toEqual(expected);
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

  it("changes nothing but the position for a task, whatever it holds", () => {
    const before = page(live(), [message("m-1")]);
    const tasks = frames("evt_task_changed");
    expect(tasks.map(([name]) => name)).toContain("evt_task_changed_unknown.json");
    for (const [name, text] of tasks) {
      const frame = decodeServiceFrame(text);
      if (!("event" in frame)) throw new Error(`${name} is no event`);
      expect(frame.event.type).toBe("taskChanged");
      expect(event(before, frame.event), name).toEqual({ ...before, position: 11n });
    }
  });

  it("holds nothing of a read of tasks, which is answered", () => {
    const before = page(live(), [message("m-1")]);
    for (const [name, text] of [...frames("rpl_tasks_read"), ...frames("rpl_task_read")]) {
      const frame = decodeServiceFrame(text);
      if (!("reply" in frame)) throw new Error(`${name} is no reply`);
      const asked: Command = frame.reply.type === "taskRead" ? { type: "readTask", taskId: TaskId("t-1") } : { type: "readTasks", ended: false };
      expect(ask(before, asked, frame.reply), name).toEqual(before);
    }
  });

  it("changes nothing but the position for a routine and its runs, whatever they hold", () => {
    const before = page(live(), [message("m-1")]);
    const told = [...frames("evt_routine", ofRoutines), ...frames("evt_run", ofRoutines)];
    const kinds = new Set<string>();
    for (const [name, text] of told) {
      const frame = decodeServiceFrame(text);
      if (!("event" in frame)) throw new Error(`${name} is no event`);
      kinds.add(frame.event.type);
      expect(event(before, frame.event), name).toEqual({ ...before, position: 11n });
    }
    expect([...kinds].sort()).toEqual(["routineChanged", "routineRemoved", "routineRunChanged"]);
  });

  it("holds nothing of what a command on routines answers", () => {
    const before = page(live(), [message("m-1")]);
    const routineId = RoutineId("r-1");
    const kinds = new Set<string>();
    for (const [name, text] of frames("rpl_routine", ofRoutines)) {
      const frame = decodeServiceFrame(text);
      if (!("reply" in frame)) throw new Error(`${name} is no reply`);
      const { reply } = frame;
      kinds.add(reply.type);
      const asked: Command =
        reply.type === "routinesRead"
          ? { type: "readRoutines" }
          : reply.type === "routineRunsRead"
            ? { type: "readRoutineRuns", routineId }
            : { type: "createRoutine", plan: { name: "Resumo", text: "Resuma.", botId: BENTO, channelId: DM, schedule: { kind: "$unknown", raw: { kind: "monthly" } } } };
      expect(ask(before, asked, reply), name).toEqual(before);
    }
    expect([...kinds].sort()).toEqual(["routineCreated", "routineRunsRead", "routinesRead"]);
  });

  it("changes nothing but the position for the files of a message, and holds nothing of a read of them", () => {
    const before = page(live(), [message("m-1")]);
    const [told, answered] = [frames("evt_message_files", ofFiles), frames("rpl_message_files", ofFiles)];
    expect([told.length > 5, answered.length > 0]).toEqual([true, true]);
    for (const [name, text] of told) {
      const frame = decodeServiceFrame(text);
      if (!("event" in frame)) throw new Error(`${name} is no event`);
      expect(event(before, frame.event), name).toEqual({ ...before, position: 11n });
    }
    for (const [name, text] of answered) {
      const frame = decodeServiceFrame(text);
      if (!("reply" in frame)) throw new Error(`${name} is no reply`);
      expect(ask(before, { type: "readMessageFiles", channelId: DM, messageId: MessageId("m-1") }, frame.reply), name).toEqual(before);
    }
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

describe("the owner's devices", () => {
  const me = ClientId("me");
  const device = (clientId: string, addedBy?: string, noticed = true): Device => ({
    clientId: ClientId(clientId),
    name: clientId.toUpperCase(),
    addedAt: Timestamp("2026-12-01T10:00:00Z"),
    lastSeenAt: Timestamp("2026-12-01T10:00:00Z"),
    way: "network",
    noticed,
    ...(addedBy === undefined ? {} : { addedBy: ClientId(addedBy) }),
  });
  const LIST = [device("me"), device("a"), device("b", "a"), device("c", "a")];
  const at = Timestamp("2026-12-01T12:00:00Z");
  let made = 0;
  const order = (state: ClientState, command: Command) => {
    const commandId = CommandId(`device-command-${String(++made).padStart(8, "0")}`);
    return { commandId, state: sent(state, { commandId, command }) };
  };
  const reply = (state: ClientState, commandId: CommandId, said: Reply, clock = 0) => received(state, { commandId, at, reply: said }, clock);
  const read = (state: ClientState, devices: readonly Device[] | undefined, openLinkId?: string): ClientState => {
    const { commandId, state: asking } = order(state, { type: "readState" });
    return reply(asking, commandId, {
      type: "stateRead", position: (state.position ?? 0n) + 1n, space: { name: "Lume" }, owner: PersonId("p"), bots: [], channels: [], requests: [], away: null,
      ...(devices === undefined ? {} : { devices }), ...(openLinkId === undefined ? {} : { openLinkId: DeviceLinkId(openLinkId) }),
    });
  };
  const happens = (state: ClientState, event: Event) => received(state, { seq: (state.position ?? 0n) + 1n, at, event });
  const changed = (state: ClientState, devices: readonly Device[]) => happens(state, { type: "devicesChanged", devices });
  const start = (devices: readonly Device[] = LIST) => read({ ...initialState, clientId: me }, devices);
  const older = () => read({ ...initialState, clientId: me }, undefined);
  const remove = (state: ClientState, id: string) => order(state, { type: "removeDevice", clientId: ClientId(id) });

  it("are none when the service is older than them", () => {
    expect(older().devices).toBeNull();
    expect(newcomers(older())).toEqual([]);
  });

  it("that came in and were not seen are new, this one apart, and one the owner just dismissed", () => {
    const state = start([device("me", undefined, false), device("a", "me", false), device("b", "me", false), device("c")]);
    expect(newcomers(state).map((d) => d.clientId)).toEqual(["a", "b"]);
    const { commandId, state: noticing } = order(state, { type: "noticeDevice", clientId: ClientId("a") });
    expect(newcomers(noticing).map((d) => d.clientId)).toEqual(["b"]);
    expect(newcomers(reply(noticing, commandId, { type: "commandRejected", reason: "invalid" })).map((d) => d.clientId)).toEqual(["a", "b"]);
  });

  describe("a removal", () => {
    it("notes who came in by the device before it leaves, and shows them once it left", () => {
      const { commandId, state: asked } = remove(start(), "a");
      expect(asked.removals.get(ClientId("a"))).toEqual({ status: "sending" });
      expect(asked.removed).toEqual([{ clientId: "a", name: "A", letIn: ["b", "c"], looked: false }]);
      const answered = reply(asked, commandId, { type: "devicesRemoved", clientIds: [ClientId("a")] });
      expect(answered.removals.get(ClientId("a"))).toEqual({ status: "accepted" });
      const left = changed(answered, [device("me"), device("b"), device("c")]);
      expect([left.removals.size, aftermath(left.devices ?? [], left.removed, me)?.left.map((l) => l.device.clientId)]).toEqual([0, ["b", "c"]]);
      // One leaves by another device, and the other too: nobody is left to look at.
      expect(changed(left, [device("me"), device("c")]).removed).toHaveLength(1);
      expect(changed(left, [device("me")]).removed).toEqual([]);
    });

    it("notes nothing that stays when the event comes before the answer", () => {
      const { commandId, state: asked } = remove(start(), "a");
      const left = changed(asked, [device("me"), device("b"), device("c")]);
      expect(left.removals.size).toBe(0);
      expect(reply(left, commandId, { type: "devicesRemoved", clientIds: [ClientId("a")] })).toMatchObject({ removals: new Map(), removed: [{ clientId: "a" }] });
    });

    it("that the service refuses says so, and forgets what it noted", () => {
      const { commandId, state: asked } = remove(start(), "a");
      const failed = reply(asked, commandId, { type: "commandRejected", reason: "invalid" });
      expect([failed.removals.get(ClientId("a")), failed.removed]).toEqual([{ status: "failed", refusal: "invalid" }, []]);
    });

    it("whose answer never came is never sent again, and is told by the next list", () => {
      const asked = disconnected(remove(start(), "a").state);
      expect([asked.pending.size, asked.removals.get(ClientId("a"))]).toEqual([0, { status: "unsure" }]);
      const still = read(asked, LIST);
      expect([still.removals.get(ClientId("a")), still.removed]).toEqual([{ status: "failed", refusal: "noAnswer" }, []]);
      const gone = read(asked, [device("me"), device("b"), device("c")]);
      expect([gone.removals.size, gone.removed.length]).toEqual([0, 1]);
    });

    it("that another tab asked for keeps its note here while the list changes", () => {
      const noted = { ...start(), removed: [{ clientId: ClientId("a"), name: "A", letIn: [ClientId("b")], looked: false }] };
      const { devices } = noted;
      if (devices === null) throw new Error("no devices");
      const more = changed(noted, [...devices, device("new", "me")]);
      expect(more.removed).toEqual(noted.removed);
      expect(changed(more, devices.filter((d) => d.clientId !== "a")).removed).toEqual(noted.removed);
    });

    it("noted before the app closed is told by the first list", () => {
      const noted = { ...initialState, clientId: me, removed: [{ clientId: ClientId("a"), name: "A", letIn: [ClientId("b")], looked: false }] };
      expect(read(noted, LIST).removed).toEqual([]);
      expect(read(noted, [device("me"), device("b")]).removed).toHaveLength(1);
    });
  });

  describe("a link", () => {
    const CODE = "SECRETSECRETSECRETSECR";
    const link = { type: "deviceLinkMade", linkId: DeviceLinkId("link"), code: DeviceLinkCode(CODE), endsAt: Timestamp("2026-12-01T12:05:00Z") } as const;
    const open = (state = start()) => {
      const { commandId, state: asked } = order(state, { type: "makeDeviceLink" });
      expect(asked.link).toEqual({ step: "making", commandId });
      return reply(asked, commandId, { ...link, address: "https://home.example" }, 1000);
    };
    const ended = (state: ClientState, ending: DeviceLinkEnding, linkId = "link") => happens(state, { type: "deviceLinkEnded", linkId: DeviceLinkId(linkId), ending });
    const holdsCode = (state: ClientState) => JSON.stringify(state.link).includes(CODE);

    it("is open for as long as the service says, by the client's clock", () => {
      expect(open().link).toMatchObject({ step: "open", linkId: "link", code: CODE, address: "https://home.example", endsAt: 1000 + 5 * 60_000 });
    });

    it("that nobody waits for any more is not kept", () => {
      const { commandId, state: asked } = order(start(), { type: "makeDeviceLink" });
      expect(reply({ ...asked, link: null }, commandId, link).link).toBeNull();
    });

    it.each<[DeviceLinkEnding, LinkEnding]>([
      [{ how: "used", clientId: ClientId("new") }, { how: "used", clientId: ClientId("new"), again: false }],
      [{ how: "used", clientId: ClientId("b") }, { how: "used", clientId: ClientId("b"), again: true }],
      [{ how: "expired" }, { how: "expired" }],
      [{ how: "cancelled" }, { how: "cancelled" }],
      [{ how: "replaced" }, { how: "replaced" }],
      [{ how: "$unknown", raw: { how: "later" } }, { how: "over" }],
    ])("that ends as %j drops its code, and says how", (said, ending) => {
      const state = ended(open(), said);
      expect(state.link).toEqual({ step: "ended", linkId: "link", ending, at });
      expect([holdsCode(open()), holdsCode(state)]).toEqual([true, false]);
    });

    it("of another device ends nothing here", () => {
      expect(ended(open(), { how: "expired" }, "other").link).toMatchObject({ step: "open" });
    });

    it("whose time is over by this clock is of no use, and how it ended is told later", () => {
      const late = linkTimeOver(open());
      expect([late.link, holdsCode(late)]).toEqual([{ step: "ended", linkId: "link", ending: { how: "timeOver" }, at: null }, false]);
      expect(ended(late, { how: "expired" }).link).toMatchObject({ ending: { how: "expired" } });
    });

    it("that a state read does not name is over, and no more is said of it", () => {
      const away = disconnected(open());
      expect(away.link).toMatchObject({ step: "open" });
      expect(read(away, LIST, "link").link).toMatchObject({ step: "open" });
      expect(read(away, [...LIST, device("new", "me")]).link).toEqual({ step: "ended", linkId: "link", ending: { how: "over" }, at: null });
    });

    it("the owner cancels is open until the service says that it is not", () => {
      const cancel = () => order(open(), { type: "endDeviceLink", linkId: DeviceLinkId("link") });
      const { commandId, state } = cancel();
      expect([state.link, holdsCode(state)]).toMatchObject([{ step: "open", cancel: "asked" }, true]);
      const over = { step: "ended", linkId: "link", ending: { how: "cancelledHere" } };
      const answered = reply(state, commandId, { type: "commandAccepted", alreadyApplied: false });
      expect([answered.link, holdsCode(answered)]).toMatchObject([over, false]);
      // The event comes before the answer, or after it.
      for (const first of [state, answered]) expect(ended(first, { how: "cancelled" }).link).toEqual({ ...over, at });
      expect(ended(state, { how: "used", clientId: ClientId("new") }).link).toMatchObject({ ending: { how: "used" } });
      expect(refused(state, commandId, "busy").link).toMatchObject({ step: "open", code: CODE, cancel: "busy" });
      expect(reply(state, commandId, { type: "commandRejected", reason: "notFound" }).link).toMatchObject({ step: "ended", ending: { how: "over" } });
    });

    it("whose cancelling got no answer is told by the next state, and nothing waits to be sent", () => {
      const away = disconnected(order(open(), { type: "endDeviceLink", linkId: DeviceLinkId("link") }).state);
      expect([away.pending.size, away.link]).toMatchObject([0, { step: "open", cancel: "asked" }]);
      expect(read(away, LIST, "link").link).toMatchObject({ step: "open", cancel: "noAnswer" });
      expect(read(away, LIST).link).toMatchObject({ step: "ended", ending: { how: "over" } });
    });

    it("that could not be made says why", () => {
      const { commandId, state: asked } = order(start(), { type: "makeDeviceLink" });
      expect(reply(asked, commandId, { type: "commandRejected", reason: "tooManyDevices" }).link).toEqual({ step: "failed", refusal: "tooManyDevices" });
      expect(disconnected(asked)).toMatchObject({ link: { step: "failed", refusal: "noAnswer" }, pending: new Map() });
    });

    it("goes with everything else when this device is shut out", () => {
      expect(shutOut("deviceRemoved", false, null)).toMatchObject({ link: null, devices: null, removed: [] });
    });
  });
});
