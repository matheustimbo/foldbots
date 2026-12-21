import { AuthorizationId, BotId, ChannelId, CommandId, MessageId, PersonId, TaskId, Timestamp, type MessageAdded } from "@foldbots/client-contract";
import { describe, expect, it, vi } from "vitest";
import type { TimedMessage } from "../core/gaps.ts";
import { initialState, type Answer, type ClientState } from "../core/state.ts";
import { botReactions, reactionsBetween } from "./reactions.ts";

const NILO = BotId("bot-nilo");
const LOLA = BotId("bot-lola");
const OWNER = PersonId("person-me");
const CHANNEL = ChannelId("nilo-dm");
const ASK = AuthorizationId("authorization-1");

let seq = 0n;
const said = (author: MessageAdded["author"], id: string, text = "oi"): TimedMessage => ({
  seq: ++seq,
  at: Timestamp("2026-12-21T10:00:00Z"),
  message: { type: "messageAdded", messageId: MessageId(id), channelId: CHANNEL, author, text, attachments: [], editedAt: null, reactions: {} },
});

const live: ClientState = {
  ...initialState,
  status: "live",
  space: { name: "Lume" },
  owner: OWNER,
  bots: [
    { botId: NILO, name: "Bento", role: "", color: "peach", activity: "awaitingApproval", pinned: true },
    { botId: LOLA, name: "Coral", role: "", color: "mint", activity: "working", pinned: false },
  ],
  messages: new Map([[CHANNEL, [said({ kind: "bot", botId: NILO }, "m-1")]]]),
  authorizations: [{ seq: 3n, at: Timestamp("2026-12-21T10:00:00Z"), pending: { type: "authorizationPending", authorizationId: ASK, taskId: TaskId("task-1"), botId: NILO, summary: "Posso?" } }],
};
const withMessages = (state: ClientState, ...more: TimedMessage[]): ClientState => ({
  ...state,
  messages: new Map([[CHANNEL, [...(state.messages.get(CHANNEL) ?? []), ...more]]]),
});
const answered = (state: ClientState, answer: Answer): ClientState => ({ ...state, answers: new Map([[ASK, answer]]) });
const approve = { commandId: CommandId("command-1"), decision: "approve" } as const;

describe("what a bot's face reacts to", () => {
  it("a message from the bot arriving", () => {
    expect(reactionsBetween(live, withMessages(live, said({ kind: "bot", botId: LOLA }, "m-2")))).toEqual([{ botId: LOLA, reaction: "hasNews" }]);
  });

  it("not the owner's own message, nor more text in one already there", () => {
    expect(reactionsBetween(live, withMessages(live, said({ kind: "person", personId: OWNER }, "m-2")))).toEqual([]);
    const grown = live.messages.get(CHANNEL)?.map((m) => ({ ...m, message: { ...m.message, text: "oi, tudo bem" } })) ?? [];
    expect(reactionsBetween(live, { ...live, messages: new Map([[CHANNEL, grown]]) })).toEqual([]);
  });

  it("a bot's message that a fresh state read places before ones already there", () => {
    const missed = said({ kind: "bot", botId: LOLA }, "m-0");
    const read: ClientState = { ...live, messages: new Map([[CHANNEL, [missed, ...(live.messages.get(CHANNEL) ?? [])]]]) };
    expect(reactionsBetween(live, read)).toEqual([{ botId: LOLA, reaction: "hasNews" }]);
  });

  it("reads no more of the history for a streamed delta than for a short log", () => {
    let reads = 0;
    const counted = (list: TimedMessage[]) =>
      new Proxy(list, {
        get(target, key, receiver) {
          if (typeof key === "string" && /^\d+$/.test(key)) reads++;
          return Reflect.get(target, key, receiver) as unknown;
        },
      });
    const readsForDelta = (n: number) => {
      const history = Array.from({ length: n }, (_, i) => said({ kind: "bot", botId: NILO }, `h-${n}-${i}`));
      const streamed = [...history];
      const last = streamed[n - 1];
      if (last === undefined) throw new Error("empty history");
      streamed[n - 1] = { ...last, message: { ...last.message, text: `${last.message.text} e mais` } };
      reads = 0;
      const out = reactionsBetween(
        { ...live, messages: new Map([[CHANNEL, counted(history)]]) },
        { ...live, messages: new Map([[CHANNEL, counted(streamed)]]) },
      );
      expect(out).toEqual([]);
      return reads;
    };
    expect(readsForDelta(20_000)).toBe(readsForDelta(20));
  });

  it("not what the first state read brings", () => {
    expect(reactionsBetween({ ...initialState }, live)).toEqual([]);
  });

  it("each bot once, however many of its messages arrive together", () => {
    const after = withMessages(live, said({ kind: "bot", botId: LOLA }, "m-2"), said({ kind: "bot", botId: LOLA }, "m-3"));
    expect(reactionsBetween(live, after)).toEqual([{ botId: LOLA, reaction: "hasNews" }]);
  });

  it("the service accepting the owner's answer, as approved or declined", () => {
    const sending = answered(live, { ...approve, status: "sending" });
    expect(reactionsBetween(live, sending)).toEqual([]);
    expect(reactionsBetween(sending, answered(live, { ...approve, status: "accepted" }))).toEqual([{ botId: NILO, reaction: "approved" }]);
    expect(reactionsBetween(sending, answered(live, { ...approve, decision: "deny", status: "accepted" }))).toEqual([{ botId: NILO, reaction: "declined" }]);
  });

  it("not an answer refused, nor one accepted before", () => {
    const sending = answered(live, { ...approve, status: "sending" });
    const accepted = answered(live, { ...approve, status: "accepted" });
    expect(reactionsBetween(sending, answered(live, { ...approve, status: "failed", refusal: "busy" }))).toEqual([]);
    expect(reactionsBetween(accepted, { ...accepted, seq: 9n })).toEqual([]);
  });
});

describe("what a bot's face reacts to in the owner's own messages", () => {
  const sending = (text: string, id = "command-9"): ClientState => ({
    ...live,
    channels: [{ channelId: CHANNEL, botId: NILO, unread: 0 }],
    outgoing: [{ commandId: CommandId(id), channelId: CHANNEL, text, status: "sending" }],
  });
  const settled = (state: ClientState): ClientState => ({ ...state, outgoing: [] });

  it("the service accepting it: received, or thanked when it thanks", () => {
    expect(reactionsBetween(sending("Pode seguir"), settled(sending("Pode seguir")))).toEqual([{ botId: NILO, reaction: "received" }]);
    expect(reactionsBetween(sending("Valeu!"), settled(sending("Valeu!")))).toEqual([{ botId: NILO, reaction: "thanked" }]);
  });

  it("not one still on its way, refused, or dropped after a refusal", () => {
    const before = sending("oi");
    expect(reactionsBetween(live, before)).toEqual([]);
    expect(reactionsBetween(before, { ...before, seq: 9n })).toEqual([]);
    const refused: ClientState = { ...before, outgoing: [{ commandId: CommandId("command-9"), channelId: CHANNEL, text: "oi", status: "failed", refusal: "notAllowed" }] };
    expect(reactionsBetween(before, refused)).toEqual([]);
    expect(reactionsBetween(refused, settled(refused))).toEqual([]);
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
