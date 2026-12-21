// The client's state and the pure functions that change it. No I/O here: `client.ts` feeds it.
import type {
  AuthorizationId,
  BotId,
  ChannelId,
  CommandId,
  Decision,
  EventEnvelope,
} from "@foldbots/client-contract";
import type {
  AwaySummary,
  BotProfile,
  ChannelSummary,
  Snapshot,
  SpaceProfile,
  TimedAuthorization,
  TimedMessage,
} from "./gaps.ts";

export type ConnectionStatus = "connecting" | "live" | "offline";

/** The owner's own answer to an authorization, from the moment it is sent. */
export interface Answer {
  readonly commandId: CommandId;
  readonly decision: Decision;
  readonly status: "sending" | "accepted";
}

/** A message the owner posted that the service has not accepted yet. */
export interface Outgoing {
  readonly commandId: CommandId;
  readonly channelId: ChannelId;
  readonly text: string;
}

export interface ClientState {
  readonly status: ConnectionStatus;
  /** Null until the first state read. */
  readonly space: SpaceProfile | null;
  /** The last stream position applied. */
  readonly seq: bigint;
  readonly bots: readonly BotProfile[];
  readonly channels: readonly ChannelSummary[];
  readonly messages: ReadonlyMap<ChannelId, readonly TimedMessage[]>;
  readonly authorizations: readonly TimedAuthorization[];
  readonly away: AwaySummary | null;
  readonly answers: ReadonlyMap<AuthorizationId, Answer>;
  readonly outgoing: readonly Outgoing[];
}

export const initialState: ClientState = {
  status: "connecting",
  space: null,
  seq: 0n,
  bots: [],
  channels: [],
  messages: new Map(),
  authorizations: [],
  away: null,
  answers: new Map(),
  outgoing: [],
};

/** Replaces everything the service owns with a fresh read. The owner's commands in flight stay. */
export function applySnapshot(state: ClientState, snapshot: Snapshot): ClientState {
  const messages = new Map<ChannelId, TimedMessage[]>();
  for (const timed of snapshot.messages) {
    const list = messages.get(timed.message.channelId) ?? [];
    list.push(timed);
    messages.set(timed.message.channelId, list);
  }
  const stillPending = new Set(snapshot.authorizations.map((a) => a.pending.authorizationId));
  const answers = new Map([...state.answers].filter(([id, answer]) => stillPending.has(id) || answer.status === "sending"));
  return {
    ...state,
    space: snapshot.space,
    seq: snapshot.seq,
    bots: snapshot.bots,
    channels: snapshot.channels,
    messages,
    authorizations: snapshot.authorizations,
    away: snapshot.away,
    answers,
  };
}

/**
 * Applies one event from the stream. An event at or below the last applied `seq` is a repeat or
 * arrived late, and changes nothing (the contract's rule).
 */
export function applyEvent(state: ClientState, envelope: EventEnvelope): ClientState {
  if (envelope.seq <= state.seq) return state;
  const next = { ...state, seq: envelope.seq };
  const event = envelope.event;
  switch (event.type) {
    case "messageAdded": {
      const messages = new Map(state.messages);
      const list = messages.get(event.channelId) ?? [];
      if (list.some((m) => m.message.messageId === event.messageId)) return next;
      messages.set(event.channelId, [...list, { at: envelope.at, message: event }]);
      return { ...next, messages };
    }
    case "messageDelta": {
      for (const [channelId, list] of state.messages) {
        const index = list.findIndex((m) => m.message.messageId === event.messageId);
        if (index === -1) continue;
        const target = list[index];
        if (target === undefined) break;
        const updated = [...list];
        updated[index] = { ...target, message: { ...target.message, text: target.message.text + event.delta } };
        return { ...next, messages: new Map(state.messages).set(channelId, updated) };
      }
      // A delta for a message this client never saw: the next state read brings its text.
      return next;
    }
    case "authorizationPending": {
      if (state.authorizations.some((a) => a.pending.authorizationId === event.authorizationId)) return next;
      return { ...next, authorizations: [...state.authorizations, { at: envelope.at, pending: event }] };
    }
    case "taskStateChanged":
      // Tasks have no screen in this unit.
      return next;
    case "$unknown":
      // A newer service: keep the position, show nothing.
      return next;
  }
}

export const channelOfBot = (state: ClientState, botId: BotId): ChannelSummary | undefined =>
  state.channels.find((c) => c.botId === botId);

export const botById = (state: ClientState, botId: BotId): BotProfile | undefined =>
  state.bots.find((b) => b.botId === botId);

/** Authorizations that wait for the owner: pending, and not answered from this client. */
export const waitingAuthorizations = (state: ClientState, botId?: BotId): readonly TimedAuthorization[] =>
  state.authorizations.filter(
    (a) => !state.answers.has(a.pending.authorizationId) && (botId === undefined || a.pending.botId === botId),
  );

export const lastMessage = (state: ClientState, channelId: ChannelId): TimedMessage | undefined =>
  state.messages.get(channelId)?.at(-1);

export const unreadTotal = (state: ClientState): number => state.channels.reduce((sum, c) => sum + c.unread, 0);
