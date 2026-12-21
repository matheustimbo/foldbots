// The client rules of the stream, as a client applies them, over the generated TypeScript. The
// rules are written on EventEnvelope in crates/client-contract/src/event.rs, on the events and
// replies they name, and the replayed state on crates/client-contract/src/bin/client-contract/
// sequences.rs. replay.mjs runs the recorded sequences through `replay`.

import {
  decodeCommandEnvelope,
  decodeServiceFrame,
  encodeBotActivity,
  encodeCommandRejection,
  encodeMessageState,
  type Event,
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
  clientId: string | null;
  /** The last `seq` applied, as a decimal string. */
  position: string;
  /** Events ignored because their `seq` was at or below the position. */
  ignored: number;
  /** The reads the client owes after a lost event, sorted. */
  stale: string[];
  bots: Record<string, string>;
  channels: Record<string, HeldChannel>;
  requests: { requestId: string; detail: string | null }[];
  away: { since: string; dismissed: boolean } | null;
  /** The outcome of each command, by its id. */
  commands: Record<string, string>;
}

const held = (m: Message): HeldMessage => ({ messageId: m.messageId, text: m.text, state: encodeMessageState(m.state) });
const codePoints = (s: string): number => [...s].length;

export function replay(steps: readonly unknown[]): ReplayState {
  let position: bigint | null = null;
  const state: ReplayState = {
    clientId: null,
    position: "",
    ignored: 0,
    stale: [],
    bots: {},
    channels: {},
    requests: [],
    away: null,
    commands: {},
  };
  const stale = new Set<string>();
  // The `before` of each readMessages sent, by command id, null for the newest page: the newest
  // page replaces what the client holds; an older one goes in front of its anchor, or is dropped
  // when the client no longer holds the anchor.
  const anchors = new Map<string, string | null>();

  for (const raw of steps) {
    const step = raw as { step: string; envelope?: unknown };
    if (step.step === "send") {
      const { commandId, command } = decodeCommandEnvelope(JSON.stringify(step.envelope));
      if (command.type === "readMessages") anchors.set(commandId, command.before ?? null);
      continue;
    }
    if (step.step !== "receive") continue; // connect and disconnect change nothing held
    const frame = decodeServiceFrame(JSON.stringify(step.envelope));
    if ("commandId" in frame) {
      const { commandId, reply } = frame;
      let outcome = "answered";
      switch (reply.type) {
        case "welcome":
          state.clientId = reply.clientId;
          break;
        case "stateRead":
          position = reply.position;
          stale.clear();
          state.bots = Object.fromEntries(reply.bots.map((b) => [b.botId, encodeBotActivity(b.activity)]));
          state.channels = Object.fromEntries(
            reply.channels.map((c) => [
              c.channelId,
              { unread: c.unread, readUpTo: c.readUpTo, lastMessageId: c.lastMessage?.messageId ?? null, page: null },
            ]),
          );
          state.requests = reply.requests.map((r) => ({ requestId: r.requestId, detail: null }));
          state.away = reply.away && { since: reply.away.since, dismissed: reply.away.dismissed };
          break;
        case "messagesRead": {
          const channel = state.channels[reply.channelId];
          if (!channel) break;
          const page = reply.messages.map(held);
          const anchor = anchors.get(commandId) ?? null;
          if (anchor === null) {
            channel.page = page;
            stale.delete(`page ${reply.channelId}`);
          } else {
            const at = channel.page?.findIndex((m) => m.messageId === anchor) ?? -1;
            if (channel.page && at >= 0) channel.page = [...page, ...channel.page.slice(at)];
          }
          break;
        }
        case "requestRead": {
          const found = state.requests.find((r) => r.requestId === reply.request.requestId);
          if (found) found.detail = reply.request.detail.kind === "$unknown" ? String(reply.request.detail.raw.kind) : reply.request.detail.kind;
          break;
        }
        case "commandAccepted":
          outcome = reply.alreadyApplied ? "alreadyApplied" : "accepted";
          break;
        case "commandRejected":
          outcome = `rejected ${encodeCommandRejection(reply.reason)}`;
          break;
        default:
          break; // a reply this build does not know still answers the command
      }
      state.commands[commandId] = outcome;
      continue;
    }
    const { seq, event } = frame;
    if (position !== null && seq <= position) {
      state.ignored++;
      continue;
    }
    position = seq;
    apply(state, stale, event);
  }
  state.position = position === null ? "" : position.toString();
  state.stale = [...stale].sort();
  return state;
}

function apply(state: ReplayState, stale: Set<string>, event: Event): void {
  // An event that names a bot, channel, or request the client should hold and does not.
  const lost = () => stale.add("state");
  const message = (channelId: string, messageId: string): HeldMessage | undefined =>
    state.channels[channelId]?.page?.find((m) => m.messageId === messageId);
  const end = (channelId: string, messageId: string, length: number, to: string) => {
    const found = message(channelId, messageId);
    if (!found || found.state !== "writing") return; // a second end, or an end after a failure
    if (codePoints(found.text) === length) found.state = to;
    else stale.add(`page ${channelId}`);
  };
  switch (event.type) {
    case "messageCreated": {
      const channel = state.channels[event.message.channelId];
      if (!channel) return void lost();
      if (channel.page) {
        channel.page = channel.page.filter((m) => m.messageId !== event.message.messageId);
        channel.page.push(held(event.message));
      }
      return;
    }
    case "messageAppended": {
      if (!state.channels[event.channelId]) return void lost();
      const found = message(event.channelId, event.messageId);
      if (!found || found.state !== "writing") return;
      const length = codePoints(found.text);
      if (event.offset === length) found.text += event.text;
      else if (event.offset + codePoints(event.text) > length) stale.add(`page ${event.channelId}`);
      return;
    }
    case "messageFinished":
      return end(event.channelId, event.messageId, event.length, "complete");
    case "messageFailed":
      return end(event.channelId, event.messageId, event.length, "failed");
    case "channelPreviewChanged": {
      const channel = state.channels[event.channelId];
      if (!channel) return void lost();
      channel.lastMessageId = event.preview.messageId;
      return;
    }
    case "unreadChanged": {
      const channel = state.channels[event.channelId];
      if (!channel) return void lost();
      Object.assign(channel, { unread: event.unread, readUpTo: event.readUpTo });
      return;
    }
    case "botChanged":
      state.bots[event.bot.botId] = encodeBotActivity(event.bot.activity);
      return;
    case "botActivityChanged":
      if (!(event.botId in state.bots)) return void lost();
      state.bots[event.botId] = encodeBotActivity(event.activity);
      return;
    case "botRequestOpened":
      if (!state.requests.some((r) => r.requestId === event.request.requestId)) {
        state.requests.push({ requestId: event.request.requestId, detail: null });
      }
      return;
    case "botRequestResolved": {
      const before = state.requests.length;
      state.requests = state.requests.filter((r) => r.requestId !== event.requestId);
      if (state.requests.length === before) lost();
      return;
    }
    case "awayDismissed":
      if (state.away?.since === event.since) state.away.dismissed = true;
      return;
    default:
      return; // version 1 kinds, and kinds this build does not know: nothing the state holds
  }
}
