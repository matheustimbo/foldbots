// The desktop's right panel: who the open conversation's bot is and what it is doing.
import type { BotProfile } from "../core/gaps.ts";
import { pendingAuthorizations, type ClientState } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Said } from "./text.tsx";
import { clockTime } from "./time.ts";

export function BotPanel({ state, bot }: { state: ClientState; bot: BotProfile }) {
  const waiting = pendingAuthorizations(state, bot.botId)[0];
  return (
    <aside className="bot-panel" aria-label={t.bot.details(bot.name)}>
      <Avatar botId={bot.botId} name={bot.name} color={bot.color} activity={bot.activity} size={150} />
      <Said as="h2" className="fb-text-bot-title">
        {bot.name}
      </Said>
      <Said as="p" className="fb-text-preview support">
        {bot.role}
      </Said>
      <p className={`fb-text-status ${waiting ? "accent" : "muted"}`}>
        {waiting ? t.bot.waitingSince(clockTime(waiting.at)) : t.activity[bot.activity]}
      </p>
    </aside>
  );
}
