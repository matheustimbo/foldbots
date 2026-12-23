// How a channel shows: one with a single bot and no name is that bot's conversation.
import type { Bot, BotFace, BotId, Channel, RemovedBot } from "@foldbots/client-contract";
import { removedIn } from "../core/edit-bot.ts";
import { botById, channelById, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";

/** The bot whose conversation the channel is, or undefined for a channel with a name of its own. */
export function directBot(state: ClientState, channel: Channel): Bot | undefined {
  const [botId] = channel.botIds;
  if (channel.name !== null || botId === undefined || channel.botIds.length !== 1) return undefined;
  const bot = botById(state, botId);
  if (bot !== undefined) return bot;
  const removed = removedIn(state, channel.channelId);
  return removed && stillOf(removed);
}

const still = new WeakMap<BotFace, Bot>();

/** A bot that is gone, as what it left shows it: with the face of one that does nothing. The same object for the same bot. */
function stillOf(face: BotFace): Bot {
  let bot = still.get(face);
  if (bot === undefined) {
    const { botId, name, job, look } = face;
    still.set(face, (bot = { botId, name, look, role: "", pinned: false, activity: "paused", ...(job === undefined ? {} : { job }) }));
  }
  return bot;
}

/** Who wrote a message: a bot of the space, or one that was removed from it. */
export function writerIn(state: ClientState, botId: BotId): Bot | undefined {
  const bot = botById(state, botId);
  if (bot !== undefined) return bot;
  const gone = state.removedBots?.find((b) => b.botId === botId) ?? state.faces.get(botId);
  return gone && stillOf(gone);
}

/** The conversation that a removed bot left. */
export const channelOfRemoved = ({ channelId, botId, lastMessage }: RemovedBot): Channel => ({ channelId, name: null, botIds: [botId], unread: 0, readUpTo: null, lastMessage });

/** A conversation the owner can open: one of the space, or one that a removed bot left. */
export function talkIn(state: ClientState, channelId: Channel["channelId"]): Channel | undefined {
  const removed = removedIn(state, channelId);
  return channelById(state, channelId) ?? (removed && channelOfRemoved(removed));
}

/** The bot's own conversation. */
export const channelOfBot = (state: ClientState, botId: BotId): Channel | undefined =>
  state.channels.find((c) => c.name === null && c.botIds.length === 1 && c.botIds[0] === botId);

export function channelName(state: ClientState, channel: Channel): string {
  const bot = directBot(state, channel);
  if (bot) return bot.name;
  return channel.name === null || channel.name === "" ? t.channel.unnamed : t.channel.named(channel.name);
}
