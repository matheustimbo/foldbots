// A channel the owner makes, or one they change: what they filled in, what still misses, and the command it becomes. Pure.
import type { Bot, BotId, Channel, ChannelId, EditChannel, MakeChannel, SpaceId } from "@foldbots/client-contract";
import { CONVERSATIONS_MAX, isGiven, sameName, tidy } from "./bots.ts";
import { channelById, offers, type ClientState } from "./model.ts";

/** The longest name, and the fewest and the most bots of a channel: the contract's bounds. */
export const CHANNEL_NAME_MAX = 80;
export const CHANNEL_BOTS_MIN = 2;
export const CHANNEL_BOTS_MAX = 8;

export interface ChannelDraft {
  /** The channel it changes, as the service has it. Null: a new one. */
  readonly of: Channel | null;
  readonly name: string;
  /** In the order they were chosen. */
  readonly botIds: readonly BotId[];
}

/** Whether the owner can make and change channels here at all. */
export const canMakeChannels = (state: ClientState): boolean => offers(state, "channels") && state.spaces.length > 0;

/** The channel the owner can change under this id. A bot's own conversation is none. */
export function editable(state: ClientState, channelId: ChannelId): Channel | undefined {
  const channel = channelById(state, channelId);
  return canMakeChannels(state) && channel !== undefined && channel.name !== null ? channel : undefined;
}

/** Bots and channels are as many as there can be, in all the spaces. A bot that was removed is not among them. */
export const isFull = ({ channels }: ClientState): boolean => channels.length >= CONVERSATIONS_MAX;

const spaceOf = ({ spaces }: ClientState, of: Channel | null): SpaceId | undefined => of?.spaceId ?? spaces[0]?.spaceId;

/** The bots that can be in it: those of its space. */
export function botsFor(state: ClientState, of: Channel | null): readonly Bot[] {
  const space = spaceOf(state, of);
  return state.bots.filter((b) => b.spaceId === undefined || b.spaceId === space);
}

export const channelDraft = (of: Channel | null): ChannelDraft => ({ of, name: of?.name ?? "", botIds: of?.botIds ?? [] });

/** The draft that a command came from, for a page that opens while the service has it, or after it was refused. */
export const askedDraft = (of: Channel | null, { name, botIds }: MakeChannel | EditChannel): ChannelDraft => {
  const own = channelDraft(of);
  return { of, name: name ?? own.name, botIds: botIds ?? own.botIds };
};

const isSameSet = (a: readonly BotId[], b: readonly BotId[]): boolean => a.length === b.length && a.every((id) => b.includes(id));
/** The owner wrote another name. */
export const isRenamed = ({ of, name }: ChannelDraft): boolean => tidy(name) !== tidy(of?.name ?? "");
const hasOtherBots = ({ of, botIds }: ChannelDraft): boolean => !isSameSet(botIds, of?.botIds ?? []);

/** There is something to save, or to lose. */
export const isChanged = (draft: ChannelDraft): boolean => isRenamed(draft) || hasOtherBots(draft);

/** Puts the bot in, or takes it out. One more than there is room for stays out. */
export function toggled(draft: ChannelDraft, botId: BotId): ChannelDraft {
  if (draft.botIds.includes(botId)) return { ...draft, botIds: draft.botIds.filter((id) => id !== botId) };
  return draft.botIds.length >= CHANNEL_BOTS_MAX ? draft : { ...draft, botIds: [...draft.botIds, botId] };
}

/** What still misses: the name, and how many bots at least. One that lost its bots can be given another name without more of them. */
export const missingIn = (draft: ChannelDraft): { readonly name: boolean; readonly bots: number } => ({
  name: !isGiven(draft.name),
  bots: draft.of !== null && !hasOtherBots(draft) ? 0 : Math.max(0, CHANNEL_BOTS_MIN - draft.botIds.length),
});

/** The other channel of the space that has the name. */
export const channelNamed = (state: ClientState, of: Channel | null, name: string): Channel | undefined =>
  state.channels.find((c) => c.name !== null && c.channelId !== of?.channelId && (c.spaceId ?? spaceOf(state, of)) === spaceOf(state, of) && sameName(c.name, name));

/** The command that saves it, or null while something misses or nothing changed. An edit says only what changed. */
export function channelCommand(state: ClientState, draft: ChannelDraft): MakeChannel | EditChannel | null {
  const missing = missingIn(draft);
  const spaceId = spaceOf(state, draft.of);
  if (spaceId === undefined || !canMakeChannels(state) || missing.name || missing.bots > 0 || !isChanged(draft)) return null;
  const name = tidy(draft.name);
  if (draft.of === null) return { type: "makeChannel", spaceId, name, botIds: draft.botIds };
  return { type: "editChannel", channelId: draft.of.channelId, ...(isRenamed(draft) ? { name } : {}), ...(hasOtherBots(draft) ? { botIds: draft.botIds } : {}) };
}

/**
 * The channel that a command made, for when the service does not say so: it no longer knows the command, and finds the
 * name taken. A space has one channel of a name, and one with the same bots too is that one.
 */
export const channelMadeBy = ({ channels }: ClientState, { name, botIds }: MakeChannel): ChannelId | null =>
  channels.find((c) => c.name === name && isSameSet(c.botIds, botIds))?.channelId ?? null;

/** The draft after the space changed: without the bots that left, and with what the owner did not touch as it is now. */
export function followed(state: ClientState, draft: ChannelDraft): ChannelDraft {
  const isIn = new Set(state.bots.map((b) => b.botId));
  const of = draft.of === null ? null : (channelById(state, draft.of.channelId) ?? draft.of);
  const name = draft.of !== null && !isRenamed(draft) ? (of?.name ?? "") : draft.name;
  const botIds = draft.of !== null && !hasOtherBots(draft) ? (of?.botIds ?? []) : draft.botIds.filter((id) => isIn.has(id));
  return { of, name, botIds };
}
