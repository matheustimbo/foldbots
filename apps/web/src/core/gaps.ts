// What the screens need and the client contract does not carry yet.
//
// Every type here is a contract gap, not an app decision: the service owns these values, and the
// app only shows them. Each one should move into `crates/client-contract` and disappear from this
// file. Until then the mock transport is their only source. Where the contract already has a type
// (a message, a pending authorization), these shapes hold it as is.
import type {
  AuthorizationPending,
  BotId,
  ChannelId,
  MessageAdded,
  Timestamp,
} from "@foldbots/client-contract";

/** Gap: the contract has no read of the current state, so a reconnecting client has nothing to re-read. */
export interface Snapshot {
  /** The stream position this state reflects. Events at or below it are already applied. */
  readonly seq: bigint;
  readonly space: SpaceProfile;
  readonly bots: readonly BotProfile[];
  readonly channels: readonly ChannelSummary[];
  /** Each channel's messages, oldest first. A message still being written holds its text so far. */
  readonly messages: readonly TimedMessage[];
  /** Authorizations still waiting for the owner. */
  readonly authorizations: readonly TimedAuthorization[];
  /** Gap: what happened while the owner was away. Null when there is nothing to tell. */
  readonly away: AwaySummary | null;
}

/** Gap: `MessageAdded` carries no time of its own; the envelope's `at` stands in for it. */
export interface TimedMessage {
  readonly at: Timestamp;
  readonly message: MessageAdded;
}

export interface TimedAuthorization {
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
