// The desktop's right panel: who the open conversation's bot is and what it is doing.
import type { BotProfile } from "../core/gaps.ts";
import { waitingAuthorizations, type ClientState } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { clockTime } from "./time.ts";

export function BotPanel({ state, bot }: { state: ClientState; bot: BotProfile }) {
  const waiting = waitingAuthorizations(state, bot.botId)[0];
  return (
    <aside className="bot-panel" aria-label={t.bot.details(bot.name)}>
      <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={150} />
      <h2 className="fb-text-bot-title">{bot.name}</h2>
      <p className="fb-text-preview support">{bot.role}</p>
      <p className={`fb-text-status ${waiting ? "accent" : "muted"}`}>
        {waiting ? t.bot.waitingSince(clockTime(waiting.at)) : t.activity[bot.activity]}
      </p>
    </aside>
  );
}
