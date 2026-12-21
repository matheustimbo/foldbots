// The client rules of the stream, as a client applies them, over the generated TypeScript. The
// rules are on EventEnvelope in crates/client-contract/src/event.rs. replay.mjs runs the
// recorded sequences through `replay`. Mirrors tool/replay.dart.

import {
  decodeCommandEnvelope,
  decodeEventEnvelope,
  encodeBotActivity,
  encodeMessageState,
  type Message,
} from "../src/index.ts";

interface HeldMessage {
  messageId: string;
  text: string;
  state: string;
}

interface HeldChannel {
  unread: number;
  readUpTo: string | null;
  lastMessageId: string | null;
  /** The history the client holds, oldest first. Null until a page arrives. */
  page: HeldMessage[] | null;
}

export interface ReplayState {
  /** The last `seq` applied, as a decimal string. */
  position: string;
  /** Events ignored because their `seq` was at or below the position. */
  ignored: number;
  bots: Record<string, string>;
  channels: Record<string, HeldChannel>;
  requests: string[];
}

const held = (m: Message): HeldMessage => ({ messageId: m.messageId, text: m.text, state: encodeMessageState(m.state) });

export function replay(steps: readonly unknown[]): ReplayState {
  let position = -1n;
  const state: ReplayState = { position: "", ignored: 0, bots: {}, channels: {}, requests: [] };
  // The `before` of each readMessages sent, by command id: a page either replaces the newest
  // history or goes in front of what the client holds.
  const reads = new Map<string, string | undefined>();
  const message = (id: string): HeldMessage | undefined => {
    for (const channel of Object.values(state.channels)) {
      const found = channel.page?.find((m) => m.messageId === id);
      if (found) return found;
    }
    return undefined;
  };

  for (const raw of steps) {
    const step = raw as { step: string; envelope?: unknown };
    if (step.step === "send") {
      const { commandId, command } = decodeCommandEnvelope(step.envelope);
      if (command.type === "readMessages") reads.set(commandId, command.before);
      continue;
    }
    if (step.step !== "receive") continue; // connect and disconnect change nothing held
    const { seq, event } = decodeEventEnvelope(step.envelope);
    if (event.type === "stateRead") {
      position = seq;
      state.bots = Object.fromEntries(event.bots.map((b) => [b.botId, encodeBotActivity(b.activity)]));
      state.channels = Object.fromEntries(
        event.channels.map((c) => [
          c.channelId,
          { unread: c.unread, readUpTo: c.readUpTo, lastMessageId: c.lastMessage?.messageId ?? null, page: null },
        ]),
      );
      state.requests = event.requests.map((r) => r.requestId);
      continue;
    }
    if (seq <= position) {
      state.ignored++;
      continue;
    }
    position = seq;
    switch (event.type) {
      case "messagesRead": {
        const channel = state.channels[event.channelId];
        if (!channel) break;
        const page = event.messages.map(held);
        channel.page = reads.get(event.commandId) === undefined ? page : [...page, ...(channel.page ?? [])];
        break;
      }
      case "messageCreated": {
        const channel = state.channels[event.message.channelId];
        if (!channel) break;
        channel.lastMessageId = event.message.messageId;
        if (channel.page) {
          channel.page = channel.page.filter((m) => m.messageId !== event.message.messageId);
          channel.page.push(held(event.message));
        }
        break;
      }
      case "messageDelta": {
        const found = message(event.messageId);
        if (found) found.text += event.delta;
        break;
      }
      case "messageFinished":
      case "messageFailed": {
        const found = message(event.messageId);
        if (found) found.state = event.type === "messageFinished" ? "complete" : "failed";
        break;
      }
      case "unreadChanged": {
        const channel = state.channels[event.channelId];
        if (channel) Object.assign(channel, { unread: event.unread, readUpTo: event.readUpTo });
        break;
      }
      case "botChanged":
        state.bots[event.bot.botId] = encodeBotActivity(event.bot.activity);
        break;
      case "botActivityChanged":
        state.bots[event.botId] = encodeBotActivity(event.activity);
        break;
      case "botRequestOpened":
        state.requests.push(event.request.requestId);
        break;
      case "botRequestResolved":
        state.requests = state.requests.filter((id) => id !== event.requestId);
        break;
      default:
        break; // nothing the replayed state holds
    }
  }
  state.position = position.toString();
  return state;
}
