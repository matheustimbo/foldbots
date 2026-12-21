// What a bot's faces react to. One bot may show several faces at once (its row, the conversation's
// header, the panel); each plays what is meant for its bot.
import type { BotId } from "@foldbots/client-contract";
import { isThanks } from "@foldbots/foldies";
import type { Modifier, Reaction } from "@foldbots/foldies/description";
import { createContext, useContext, useEffect, useRef } from "react";
import type { TimedMessage } from "../core/gaps.ts";
import type { ClientState } from "../core/state.ts";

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
      holds.set(botId, on ? [...was, modifier] : was.filter((m) => m !== modifier));
      each(botId, (l) => l.changed());
    },
    held: (botId) => holds.get(botId) ?? nothingHeld,
    subscribe(botId, listener) {
      const set = listeners.get(botId) ?? new Set();
      listeners.set(botId, set.add(listener));
      return () => set.delete(listener);
    },
  };
}

/** The page's reactions. Tests pass their own. */
export const BotReactionsContext = createContext<BotReactions>(botReactions());

/**
 * What the faces react to between two states: a message from a bot arriving (`hasNews`), the
 * service accepting the owner's message to the bot (`received`, or `thanked` when it thanks), and
 * the service accepting the owner's answer to a request (`approved` or `declined`). Each bot reacts
 * once to each, however many arrive together. The first state read brings nothing new.
 */
export function reactionsBetween(before: ClientState, after: ClientState): { botId: BotId; reaction: Reaction }[] {
  if (before.space === null) return [];
  const out = new Map<string, { botId: BotId; reaction: Reaction }>();
  const add = (botId: BotId, reaction: Reaction) => out.set(`${botId} ${reaction}`, { botId, reaction });

  for (const [channelId, list] of after.messages) {
    for (const { message } of added(before.messages.get(channelId), list)) {
      if (message.author.kind === "bot") add(message.author.botId, "hasNews");
    }
  }

  // A message on its way leaves the outgoing list only when the service accepts it; refused, it stays as failed.
  for (const sent of before.outgoing) {
    if (sent.status !== "sending" || after.outgoing.some((o) => o.commandId === sent.commandId)) continue;
    const botId = after.channels.find((c) => c.channelId === sent.channelId)?.botId;
    if (botId !== undefined) add(botId, isThanks(sent.text) ? "thanked" : "received");
  }

  for (const [id, answer] of after.answers) {
    if (answer.status !== "accepted" || before.answers.get(id)?.status === "accepted") continue;
    const asked = [...after.authorizations, ...before.authorizations].find((a) => a.pending.authorizationId === id);
    if (asked === undefined) continue;
    if (answer.decision === "approve") add(asked.pending.botId, "approved");
    else if (answer.decision === "deny") add(asked.pending.botId, "declined");
  }
  return [...out.values()];
}

/**
 * The messages in `after` that `before` did not hold. Events only append, and a delta keeps the
 * list's length and last message, so this reads the new tail alone; only a fresh state read that
 * reorders or replaces the list is compared id by id.
 */
function added(before: readonly TimedMessage[] | undefined, after: readonly TimedMessage[]): readonly TimedMessage[] {
  if (before === after) return [];
  const last = before?.at(-1);
  if (before === undefined || last === undefined) return after;
  if (after[before.length - 1]?.message.messageId === last.message.messageId) return after.slice(before.length);
  const known = new Set(before.map((m) => m.message.messageId));
  return after.filter((m) => !known.has(m.message.messageId));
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
