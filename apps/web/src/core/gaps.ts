// What the screens need and the client contract does not carry yet.
//
// Every type here is a contract gap, not an app decision: the service owns these values, and the
// app only shows them. Each one should move into `crates/client-contract` and disappear from this
// file. Until then the mock transport is their only source. Where the contract already has a type
// (a message, a pending authorization), these shapes hold it as is.
//
// Gaps with no type of their own yet, which the app works around and lists here so they move too:
// - No event resolves or withdraws an authorization. A card stays until a state read drops it, or
//   until the service refuses an answer with `alreadyResolved`.
// - `MessageAdded` does not carry the `commandId` of the `postMessage` that made it, so the owner's
//   message shows as sending until the command is accepted, then as the echoed message.
// - No end of a streamed message. The view treats a message as finished after a quiet spell with
//   no delta (`STREAM_QUIET_MS` in `ui/Conversation.tsx`).
// - `seq` may skip numbers, so a client cannot tell a lost event from a skipped number. It finds a
//   loss only when a later event refers to something it does not hold, and then reads the state.
// - No paging and no bound on a channel's history: a state read carries every message.
// - No bound on the length of a name or a summary.
// - The real transport is not built: credentials, timeouts, and cancellation of a send or a state
//   read are undecided.
// - The outbox lives in memory. A reload loses the owner's commands not accepted yet.
import type {
  AuthorizationPending,
  BotId,
  ChannelId,
  MessageAdded,
  PersonId,
  Timestamp,
} from "@foldbots/client-contract";

/** Gap: the contract has no read of the current state, so a reconnecting client has nothing to re-read. */
export interface Snapshot {
  /** The stream position this state reflects. Events at or below it are already applied. */
  readonly seq: bigint;
  /** Gap: the contract does not say who the signed-in person is. */
  readonly owner: PersonId;
  readonly space: SpaceProfile;
  readonly bots: readonly BotProfile[];
  readonly channels: readonly ChannelSummary[];
  /** Each channel's messages. A message still being written holds its text so far. */
  readonly messages: readonly TimedMessage[];
  /** Authorizations still waiting for the owner. */
  readonly authorizations: readonly TimedAuthorization[];
  /** Gap: what happened while the owner was away. Null when there is nothing to tell. */
  readonly away: AwaySummary | null;
}

/**
 * Gap: `MessageAdded` carries neither its stream position nor a time of its own. `seq` orders
 * messages (the contract orders by `seq`, never by `at`); the envelope's `at` stands in for a time.
 */
export interface TimedMessage {
  readonly seq: bigint;
  readonly at: Timestamp;
  readonly message: MessageAdded;
}

export interface TimedAuthorization {
  readonly seq: bigint;
  readonly at: Timestamp;
  readonly pending: AuthorizationPending;
}

/** Gap: no space profile in the contract. */
export interface SpaceProfile {
  readonly name: string;
}

/** Gap: the contract names bots by id only: no name, role, color, or activity. */
export interface BotProfile {
  readonly botId: BotId;
  readonly name: string;
  /** What the bot is for, in the owner's words. */
  readonly role: string;
  readonly color: BotColor;
  readonly activity: BotActivity;
  /** The owner pinned it to the top of the home screen. */
  readonly pinned: boolean;
}

/** The approved bot colors (design/tokens.json, `bot.colors`). */
export type BotColor = "iris" | "peach" | "mint" | "sky" | "leaf" | "sun" | "pitanga" | "sand" | "grape" | "ice";

/** The eight approved states of a bot's face. Gap: the contract has no bot presence or activity. */
export type BotActivity =
  | "idle"
  | "working"
  | "awaitingApproval"
  | "asking"
  | "done"
  | "paused"
  | "error"
  | "rateLimited";

/** Gap: the contract has no channel list, no unread count, and no read marker. */
export interface ChannelSummary {
  readonly channelId: ChannelId;
  /** This unit shows one-to-one channels only. */
  readonly botId: BotId;
  /** Messages the owner has not read, as the service counts them. */
  readonly unread: number;
}

/** Gap: the notice after time away. */
export interface AwaySummary {
  readonly since: Timestamp;
  readonly events: number;
  readonly failures: number;
}

/**
 * Gap: the contract has no answer to a command. Why the service refused one, a closed set:
 * - `alreadyResolved`: the authorization was answered elsewhere, expired, or was withdrawn.
 * - `notFound`: the channel, bot, or authorization does not exist.
 * - `invalid`: the command breaks a rule of the service, such as a text too long.
 * - `notAllowed`: the owner may not do this.
 * - `busy`: the service cannot take it now. The same command may succeed later.
 */
export type CommandRefusal = "alreadyResolved" | "notFound" | "invalid" | "notAllowed" | "busy";

/** Only a busy service may take the same command later. */
export const retryable = (refusal: CommandRefusal): boolean => refusal === "busy";
