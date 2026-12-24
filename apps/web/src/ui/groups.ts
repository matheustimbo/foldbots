// The home's groups: who needs the owner, who works, and the other conversations. A conversation is
// in one of them only.
import type { Bot, Channel, RequestSummary } from "@foldbots/client-contract";
import { botById, channelById, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { channelOfRemoved, directBot } from "./channels.ts";
import { faceOf } from "./face.ts";

/** A bot that asks in a channel, or one that stopped, in its own conversation. */
export interface WaitingRow {
  readonly bot: Bot;
  readonly channel: Channel;
  /** Oldest first. None: the bot stopped and asks nothing. */
  readonly requests: readonly RequestSummary[];
}

export interface WorkingRow {
  readonly bot: Bot;
  readonly channel: Channel;
}

export interface TalkRow {
  /** Undefined for a channel with a name of its own. */
  readonly bot: Bot | undefined;
  readonly channel: Channel;
  /** The bot was removed, and its conversation stays to be read. */
  readonly removed?: boolean;
}

export interface Groups {
  readonly waiting: readonly WaitingRow[];
  readonly working: readonly WorkingRow[];
  readonly talks: readonly TalkRow[];
}

/** The faces of a bot at work. An activity this build cannot name has one of them. */
const atWork: ReadonlySet<string> = new Set(["thinking", "working", "writing", "rateLimited"]);

/**
 * What waits for the owner is what the service holds as open, whatever the owner answered: a
 * request leaves when the service says it ended. One row per bot and channel, the oldest first, and
 * then the bots that stopped.
 */
export function groupsOf(state: ClientState): Groups {
  const asking = new Map<string, { bot: Bot; channel: Channel; requests: RequestSummary[] }>();
  for (const request of state.requests) {
    const key = `${request.channelId} ${request.botId}`;
    const row = asking.get(key);
    if (row) row.requests.push(request);
    else {
      const bot = botById(state, request.botId);
      const channel = channelById(state, request.channelId);
      if (bot && channel) asking.set(key, { bot, channel, requests: [request] });
    }
  }
  const waiting: WaitingRow[] = [...asking.values()];
  const placed = new Set(waiting.map((row) => row.channel.channelId));
  const working: WorkingRow[] = [];
  const pinned: TalkRow[] = [];
  const others: TalkRow[] = [];
  for (const channelId of state.recent) {
    const channel = channelById(state, channelId);
    if (channel === undefined || placed.has(channelId)) continue;
    const bot = directBot(state, channel);
    if (bot?.activity === "error") waiting.push({ bot, channel, requests: [] });
    else if (bot !== undefined && atWork.has(faceOf(bot.activity))) working.push({ bot, channel });
    else (bot?.pinned === true ? pinned : others).push({ bot, channel });
  }
  return { waiting, working, talks: [...pinned, ...withRemoved(state, others)] };
}

const lastAt = ({ lastMessage }: Channel): number => (lastMessage === null ? -Infinity : Date.parse(lastMessage.sentAt));

/** The conversations of removed bots among the others, each where its last message puts it: right before the first that is older. */
function withRemoved(state: ClientState, talks: readonly TalkRow[]): readonly TalkRow[] {
  const all = [...talks];
  for (const bot of state.removedBots ?? []) {
    const channel = channelOfRemoved(bot);
    const at = Date.parse(bot.lastMessage?.sentAt ?? bot.removedAt);
    const next = all.findIndex((row) => lastAt(row.channel) < at);
    all.splice(next < 0 ? all.length : next, 0, { bot: directBot(state, channel), channel, removed: true });
  }
  return all;
}

/** "Convites", "Convites e Site", "Convites e mais 2". */
export function namesOf(names: readonly string[]): string {
  const [first = "", second] = names;
  if (second === undefined) return first;
  return names.length === 2 ? t.names.two(first, second) : t.names.more(first, names.length - 1);
}
