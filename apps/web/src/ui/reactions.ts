// What a bot's faces react to. One bot may show several faces at once (its row, the conversation's
// header, the panel); each plays what is meant for its bot.
import type { BotId, RequestAnswer } from "@foldbots/client-contract";
import { isThanks } from "@foldbots/foldies";
import type { Modifier, Reaction } from "@foldbots/foldies/description";
import { createContext, useContext, useEffect, useRef } from "react";
import type { ClientState } from "../core/model.ts";

export interface FaceListener {
  readonly react: (reaction: Reaction) => void;
  /** The conditions held for the bot changed: read them again with `held`. */
  readonly changed: () => void;
}

export interface BotReactions {
  /** Plays a one-off reaction on every face of the bot. */
  play(botId: BotId, reaction: Reaction): void;
  /** Holds or drops a condition, such as the owner typing to the bot, on every face of the bot. */
  hold(botId: BotId, modifier: Modifier, on: boolean): void;
  /** What is held for the bot. The same array until it changes. */
  held(botId: BotId): readonly Modifier[];
  subscribe(botId: BotId, listener: FaceListener): () => void;
}

const nothingHeld: readonly Modifier[] = [];

export function botReactions(): BotReactions {
  const listeners = new Map<BotId, Set<FaceListener>>();
  const holds = new Map<BotId, readonly Modifier[]>();
  const each = (botId: BotId, call: (listener: FaceListener) => void) => {
    for (const listener of listeners.get(botId) ?? []) call(listener);
  };
  return {
    play(botId, reaction) {
      each(botId, (l) => l.react(reaction));
    },
    hold(botId, modifier, on) {
      const was = holds.get(botId) ?? nothingHeld;
      if (was.includes(modifier) === on) return;
      const now = on ? [...was, modifier] : was.filter((m) => m !== modifier);
      if (now.length > 0) holds.set(botId, now);
      else holds.delete(botId);
      each(botId, (l) => l.changed());
    },
    held: (botId) => holds.get(botId) ?? nothingHeld,
    subscribe(botId, listener) {
      const set = listeners.get(botId) ?? new Set();
      listeners.set(botId, set.add(listener));
      return () => {
        set.delete(listener);
        if (set.size === 0 && listeners.get(botId) === set) listeners.delete(botId);
      };
    },
  };
}

/** The page's reactions. Tests pass their own. */
export const BotReactionsContext = createContext<BotReactions>(botReactions());

/**
 * What the faces react to between two states: a new message from a bot as its channel's newest
 * (`hasNews`), the service accepting the owner's message to the bot (`received`, or `thanked` when
 * it thanks), and a request of the bot ending with the owner's answer, from this client, another,
 * or the engine (`approved` or `declined`). Each bot reacts once to each, however many arrive
 * together. The first state read brings nothing new.
 */
export function reactionsBetween(before: ClientState, after: ClientState): { botId: BotId; reaction: Reaction }[] {
  if (before.space === null) return [];
  const out = new Map<string, { botId: BotId; reaction: Reaction }>();
  const add = (botId: BotId, reaction: Reaction) => out.set(`${botId} ${reaction}`, { botId, reaction });

  if (before.channels !== after.channels) {
    const was = new Map(before.channels.map((c) => [c.channelId, c.lastMessage?.messageId]));
    for (const { channelId, lastMessage } of after.channels) {
      if (lastMessage?.author.kind === "bot" && was.has(channelId) && was.get(channelId) !== lastMessage.messageId) add(lastMessage.author.botId, "hasNews");
    }
  }

  // A message leaves "sending" for "accepted", or for the service's own copy of it. Refused, it stays as failed.
  if (before.outgoing !== after.outgoing) {
    for (const sent of before.outgoing) {
      if (sent.status !== "sending") continue;
      const now = after.outgoing.find((o) => o.commandId === sent.commandId);
      if (now !== undefined && now.status !== "accepted") continue;
      for (const botId of after.channels.find((c) => c.channelId === sent.channelId)?.botIds ?? []) add(botId, isThanks(sent.text) ? "thanked" : "received");
    }
  }

  if (before.ended !== after.ended) {
    for (const ended of after.ended) {
      const { resolution, request } = ended;
      if (before.ended.some((e) => e.request.requestId === request.requestId && e.resolution === resolution)) continue;
      if (resolution?.by === "client" || resolution?.by === "engine") {
        const reaction = answerReaction(resolution.answer);
        if (reaction !== null) add(request.botId, reaction);
      }
    }
  }
  return [...out.values()];
}

function answerReaction(answer: RequestAnswer): Reaction | null {
  switch (answer) {
    case "approveOnce":
    case "approveForSession":
    case "reply":
      return "approved";
    case "deny":
    case "denyWithNote":
    case "cancelTask":
    case "dismiss":
      return "declined";
    default:
      return null; // an answer this build does not know: neither is claimed
  }
}

/** Plays on the faces what each new state brings. */
export function useStateReactions(state: ClientState): void {
  const reactions = useContext(BotReactionsContext);
  const before = useRef(state);
  useEffect(() => {
    for (const { botId, reaction } of reactionsBetween(before.current, state)) reactions.play(botId, reaction);
    before.current = state;
  }, [reactions, state]);
}
