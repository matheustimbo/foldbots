// The client's state and the pure functions that change it. No I/O here: `client.ts` feeds it.
import type {
  AuthorizationId,
  BotId,
  ChannelId,
  CommandId,
  Decision,
  EventEnvelope,
  PersonId,
} from "@foldbots/client-contract";
import type {
  AwaySummary,
  BotProfile,
  ChannelSummary,
  CommandRefusal,
  Snapshot,
  SpaceProfile,
  TimedAuthorization,
  TimedMessage,
} from "./gaps.ts";

export type ConnectionStatus = "connecting" | "live" | "offline";

/** Where one of the owner's commands stands. */
export type Delivery =
  | { readonly status: "sending" }
  | { readonly status: "accepted" }
  | { readonly status: "failed"; readonly refusal: CommandRefusal };

/** The owner's own answer to an authorization, from the moment it is sent. */
export type Answer = { readonly commandId: CommandId; readonly decision: Decision } & Delivery;

/** A message the owner posted that the service has not accepted. */
export type Outgoing = { readonly commandId: CommandId; readonly channelId: ChannelId; readonly text: string } & (
  | { readonly status: "sending" }
  | { readonly status: "failed"; readonly refusal: CommandRefusal }
);

export interface ClientState {
  readonly status: ConnectionStatus;
  /** Null until the first state read. */
  readonly space: SpaceProfile | null;
  /** The signed-in person. Null until the first state read. */
  readonly owner: PersonId | null;
  /** The last stream position applied. */
  readonly seq: bigint;
  readonly bots: readonly BotProfile[];
  readonly channels: readonly ChannelSummary[];
  /** Each channel's messages, by `seq`. */
  readonly messages: ReadonlyMap<ChannelId, readonly TimedMessage[]>;
  /** Pending authorizations, as the service last told. */
  readonly authorizations: readonly TimedAuthorization[];
  readonly away: AwaySummary | null;
  readonly answers: ReadonlyMap<AuthorizationId, Answer>;
  readonly outgoing: readonly Outgoing[];
}

export const initialState: ClientState = {
  status: "connecting",
  space: null,
  owner: null,
  seq: 0n,
  bots: [],
  channels: [],
  messages: new Map(),
  authorizations: [],
  away: null,
  answers: new Map(),
  outgoing: [],
};

export const bySeq = (a: { readonly seq: bigint }, b: { readonly seq: bigint }): number => (a.seq < b.seq ? -1 : a.seq > b.seq ? 1 : 0);

/** Replaces everything the service owns with a fresh read. The owner's commands in flight stay. */
export function applySnapshot(state: ClientState, snapshot: Snapshot): ClientState {
  const messages = new Map<ChannelId, TimedMessage[]>();
  for (const timed of [...snapshot.messages].sort(bySeq)) {
    const list = messages.get(timed.message.channelId) ?? [];
    list.push(timed);
    messages.set(timed.message.channelId, list);
  }
  const stillPending = new Set(snapshot.authorizations.map((a) => a.pending.authorizationId));
  const answers = new Map([...state.answers].filter(([id, answer]) => stillPending.has(id) || answer.status === "sending"));
  return {
    ...state,
    space: snapshot.space,
    owner: snapshot.owner,
    seq: snapshot.seq,
    bots: snapshot.bots,
    channels: snapshot.channels,
    messages,
    authorizations: [...snapshot.authorizations].sort(bySeq),
    away: snapshot.away,
    answers,
  };
}

/** The event refers to something this state does not hold: an event before it was lost. */
export const STALE = "stale";

/**
 * Applies one event from the stream. An event at or below the last applied `seq` is a repeat or
 * arrived late, and changes nothing (the contract's rule). An event that refers to a channel, a
 * bot, or a message the state does not hold returns `STALE`: the caller reads the state again.
 */
export function applyEvent(state: ClientState, envelope: EventEnvelope): ClientState | typeof STALE {
  if (envelope.seq <= state.seq) return state;
  const next = { ...state, seq: envelope.seq };
  const { seq, at, event } = envelope;
  switch (event.type) {
    case "messageAdded": {
      if (!state.channels.some((c) => c.channelId === event.channelId)) return STALE;
      if (event.author.kind === "bot" && botById(state, event.author.botId) === undefined) return STALE;
      const list = state.messages.get(event.channelId) ?? [];
      if (list.some((m) => m.message.messageId === event.messageId)) return next;
      return { ...next, messages: new Map(state.messages).set(event.channelId, [...list, { seq, at, message: event }]) };
    }
    case "messageDelta": {
      for (const [channelId, list] of state.messages) {
        const index = list.findIndex((m) => m.message.messageId === event.messageId);
        const target = list[index];
        if (target === undefined) continue;
        const updated = [...list];
        updated[index] = { ...target, message: { ...target.message, text: target.message.text + event.delta } };
        return { ...next, messages: new Map(state.messages).set(channelId, updated) };
      }
      return STALE;
    }
    case "authorizationPending": {
      if (botById(state, event.botId) === undefined) return STALE;
      if (state.authorizations.some((a) => a.pending.authorizationId === event.authorizationId)) return next;
      return { ...next, authorizations: [...state.authorizations, { seq, at, pending: event }] };
    }
    case "taskStateChanged":
      // Tasks have no screen in this unit.
      return next;
    case "$unknown":
      // A newer service: keep the position, show nothing.
      return next;
    // SEAM: contract v2 added kinds this app does not speak yet. The next unit handles each by name
    // and removes this branch, so the switch is exhaustive again.
    default:
      return next;
  }
}

export const channelOfBot = (state: ClientState, botId: BotId): ChannelSummary | undefined =>
  state.channels.find((c) => c.botId === botId);

export const botById = (state: ClientState, botId: BotId): BotProfile | undefined =>
  state.bots.find((b) => b.botId === botId);

/** Authorizations the service holds as pending, answered from here or not. */
export const pendingAuthorizations = (state: ClientState, botId?: BotId): readonly TimedAuthorization[] =>
  state.authorizations.filter((a) => botId === undefined || a.pending.botId === botId);

export const lastMessage = (state: ClientState, channelId: ChannelId): TimedMessage | undefined =>
  state.messages.get(channelId)?.at(-1);

export const unreadTotal = (state: ClientState): number => state.channels.reduce((sum, c) => sum + c.unread, 0);
