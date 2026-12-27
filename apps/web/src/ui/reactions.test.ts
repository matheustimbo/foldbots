// @vitest-environment node
import { BotId, BotRequestId, ChannelId, ClaimedSummary, ClientId, CommandId, MessageId, Timestamp, type Author, type Channel, type RequestAnswer, type Resolution } from "@foldbots/client-contract";
import { describe, expect, it, vi } from "vitest";
import { initialState, type ClientState, type Outgoing } from "../core/model.ts";
import { botReactions, reactionsBetween } from "./reactions.ts";

const NILO = BotId("bot-nilo");
const LOLA = BotId("bot-lola");
const CHANNEL = ChannelId("nilo-dm");
const OTHER = ChannelId("lola-dm");
const AT = Timestamp("2026-12-21T10:00:00Z");

const channel = (channelId: ChannelId, author: Author, newest: string): Channel => ({
  channelId,
  name: null,
  botIds: [channelId === CHANNEL ? NILO : LOLA],
  unread: 0,
  readUpTo: null,
  lastMessage: { messageId: MessageId(newest), author, sentAt: AT, text: "oi" },
});
const nilo: Author = { kind: "bot", botId: NILO };
const lola: Author = { kind: "bot", botId: LOLA };
const live: ClientState = { ...initialState, status: "live", space: { name: "Lume" }, channels: [channel(CHANNEL, nilo, "m-1"), channel(OTHER, lola, "m-2")] };

describe("what a bot's face reacts to", () => {
  it("a new message from the bot, once whole: its channel's newest changes", () => {
    expect(reactionsBetween(live, { ...live, channels: [channel(CHANNEL, nilo, "m-1"), channel(OTHER, lola, "m-3")] })).toEqual([{ botId: LOLA, reaction: "hasNews" }]);
  });

  it("not the owner's own message, nor the same newest message again", () => {
    const owner: Author = { kind: "person", personId: "person-me" as never };
    expect(reactionsBetween(live, { ...live, channels: [channel(CHANNEL, owner, "m-3"), channel(OTHER, lola, "m-2")] })).toEqual([]);
    expect(reactionsBetween(live, { ...live, channels: live.channels.map((c) => ({ ...c, unread: 3 })) })).toEqual([]);
  });

  it("not what the first state read brings, nor a channel that just appeared", () => {
    expect(reactionsBetween(initialState, live)).toEqual([]);
    expect(reactionsBetween({ ...live, channels: [] }, live)).toEqual([]);
  });

  const ended = (resolution: Resolution | null): ClientState => ({
    ...live,
    ended: [{ request: { requestId: BotRequestId("req-1"), botId: NILO, channelId: CHANNEL, openedAt: AT, title: "", summary: ClaimedSummary("") }, resolution, after: null }],
  });
  const answers: [RequestAnswer, string | null][] = [
    ["approveOnce", "approved"],
    ["approveForSession", "approved"],
    ["reply", "approved"],
    ["deny", "declined"],
    ["denyWithNote", "declined"],
    ["cancelTask", "declined"],
    ["dismiss", "declined"],
    [{ raw: "snooze" }, null],
  ];
  it.each(answers)("the owner's answer %o, from any client or the engine", (answer, reaction) => {
    const expected = reaction === null ? [] : [{ botId: NILO, reaction }];
    expect(reactionsBetween(live, ended({ by: "client", clientId: ClientId("any"), answer }))).toEqual(expected);
    expect(reactionsBetween(live, ended({ by: "engine", answer }))).toEqual(expected);
  });

  it("not a request that ended with no answer, nor one that ended before", () => {
    for (const resolution of [null, { by: "expired" }, { by: "withdrawn" }, { by: "taskCancelled" }, { by: "$unknown", raw: {} }] satisfies (Resolution | null)[]) {
      expect(reactionsBetween(live, ended(resolution))).toEqual([]);
    }
    const before = ended({ by: "engine", answer: "deny" });
    expect(reactionsBetween(before, { ...before, ended: [...before.ended] })).toEqual([]);
  });
});

describe("what a bot's face reacts to in the owner's own messages", () => {
  const withOutgoing = (text: string, delivery: Pick<Extract<Outgoing, { status: "failed" }>, "status" | "refusal"> | { status: "sending" | "accepted" }): ClientState => ({
    ...live,
    outgoing: [{ commandId: CommandId("command-9"), textId: CommandId("command-9"), channelId: CHANNEL, text, ...delivery }],
  });

  it("the service accepting it: received, or thanked when it thanks", () => {
    const sending = (text: string) => withOutgoing(text, { status: "sending" });
    expect(reactionsBetween(sending("Pode seguir"), live)).toEqual([{ botId: NILO, reaction: "received" }]);
    expect(reactionsBetween(sending("Valeu!"), withOutgoing("Valeu!", { status: "accepted" }))).toEqual([{ botId: NILO, reaction: "thanked" }]);
    // The service's own copy arrives after the acceptance: the bot took it once.
    expect(reactionsBetween(withOutgoing("Valeu!", { status: "accepted" }), live)).toEqual([]);
  });

  it("not one still on its way, refused, or dropped after a refusal", () => {
    const before = withOutgoing("oi", { status: "sending" });
    expect(reactionsBetween(live, before)).toEqual([]);
    expect(reactionsBetween(before, { ...before, outgoing: [...before.outgoing] })).toEqual([]);
    const refused = withOutgoing("oi", { status: "failed", refusal: "invalid" });
    expect(reactionsBetween(before, refused)).toEqual([]);
    expect(reactionsBetween(refused, live)).toEqual([]);
  });
});

describe("the bots' reactions", () => {
  it("reach every face of the bot they are for, and no other", () => {
    const reactions = botReactions();
    const bento = vi.fn();
    const coral = vi.fn();
    const stop = reactions.subscribe(NILO, { react: bento, changed: () => {} });
    reactions.subscribe(LOLA, { react: coral, changed: () => {} });
    reactions.play(NILO, "approved");
    expect(bento).toHaveBeenCalledWith("approved");
    expect(coral).not.toHaveBeenCalled();
    stop();
    reactions.play(NILO, "hasNews");
    expect(bento).toHaveBeenCalledTimes(1);
  });

  it("hold a condition for one bot until it is dropped, and tell its faces each time it changes", () => {
    const reactions = botReactions();
    const nilo = vi.fn();
    const lola = vi.fn();
    reactions.subscribe(NILO, { react: () => {}, changed: nilo });
    reactions.subscribe(LOLA, { react: () => {}, changed: lola });
    expect(reactions.held(NILO)).toEqual([]);
    reactions.hold(NILO, "typing", true);
    reactions.hold(NILO, "typing", true);
    expect(reactions.held(NILO)).toEqual(["typing"]);
    expect(nilo).toHaveBeenCalledTimes(1);
    expect(reactions.held(LOLA)).toEqual([]);
    reactions.hold(NILO, "typing", false);
    expect(reactions.held(NILO)).toEqual([]);
    expect(nilo).toHaveBeenCalledTimes(2);
    expect(lola).not.toHaveBeenCalled();
  });
});
