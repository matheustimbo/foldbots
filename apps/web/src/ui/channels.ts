// How a channel shows: one with a single bot and no name is that bot's conversation.
import type { Bot, BotId, Channel } from "@foldbots/client-contract";
import { botById, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { displayName, isolate } from "./text.tsx";

/** The bot whose conversation the channel is, or undefined for a channel with a name of its own. */
export function directBot(state: ClientState, channel: Channel): Bot | undefined {
  const [botId] = channel.botIds;
  return channel.name === null && botId !== undefined && channel.botIds.length === 1 ? botById(state, botId) : undefined;
}

/** The bot's own conversation. */
export const channelOfBot = (state: ClientState, botId: BotId): Channel | undefined =>
  state.channels.find((c) => c.name === null && c.botIds.length === 1 && c.botIds[0] === botId);

export function channelName(state: ClientState, channel: Channel): string {
  const bot = directBot(state, channel);
  if (bot) return bot.name;
  return channel.name === null || channel.name === "" ? t.channel.unnamed : t.channel.named(channel.name);
}

/** A channel in one of the app's sentences, by the name the service or the owner has for it. */
export function calledChannel(name: string): string {
  const shown = displayName(name);
  return isolate(shown === "" ? t.channel.unnamed : t.channel.named(shown));
}
