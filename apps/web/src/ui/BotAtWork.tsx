// The line under the last message while the bot is at work and no answer of it is coming in: what it does, and since
// how long the owner waits. The face at the top says the first alone, and is easy to miss.
import type { Bot, Message, Timestamp } from "@foldbots/client-contract";
import { isAtWork } from "../core/edit-bot.ts";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Dots } from "./Card.tsx";
import { shortTime } from "./time.ts";
import { activityText } from "./words.ts";

/** Whether the line is there. Waiting for the owner is not work, and what was last heard of a bot that cannot be reached may be old. */
export function showsAtWork(state: ClientState, bot: Bot, messages: readonly Message[]): boolean {
  if (state.status !== "live" || state.computerAway || bot.paused === true || bot.trouble !== undefined) return false;
  if (!isAtWork(bot) || bot.activity === "awaitingApproval" || bot.activity === "asking") return false;
  // An answer that is coming in shows that by itself, in its balloon.
  const last = messages.at(-1);
  return !(last?.author.kind === "bot" && last.state === "writing");
}

/** "há 2 min" within the hour, "desde 07:44" after it, and nothing in the first minute. */
function waited(at: Timestamp, now: Date): string | null {
  const minutes = Math.floor((now.getTime() - Date.parse(at)) / 60_000);
  if (minutes >= 60) return t.time.since(shortTime(at, now));
  return minutes >= 1 ? t.time.minutesAgo(minutes) : null;
}

export function BotAtWork({ bot, messages, now }: { bot: Bot; messages: readonly Message[]; now: Date }) {
  const asked = messages.findLast((message) => message.author.kind !== "bot");
  const time = asked === undefined ? null : waited(asked.sentAt, now);
  return (
    <div className="bot-at-work fb-text-hint">
      <Avatar bot={bot} size={34} />
      <span>{activityText(bot.activity)}</span>
      <Dots />
      {time !== null && <span>· {time}</span>}
    </div>
  );
}
