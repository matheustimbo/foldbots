// The desktop's right panel: who the open conversation's bot is and what it is doing, or the bots
// of a channel that has several.
import type { Bot, Channel } from "@foldbots/client-contract";
import { botById, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { channelName, directBot } from "./channels.ts";
import { Said } from "./text.tsx";
import { clockTime } from "./time.ts";
import { activityText } from "./words.ts";

export function ChannelPanel({ state, channel }: { state: ClientState; channel: Channel }) {
  const bot = directBot(state, channel);
  if (bot) return <BotPanel state={state} channel={channel} bot={bot} />;
  const name = channelName(state, channel);
  return (
    <aside className="bot-panel" aria-label={t.channel.details(name)}>
      <Said as="h2" className="fb-text-bot-title">
        {name}
      </Said>
      <ul className="panel-bots">
        {channel.botIds.map((botId) => {
          const member = botById(state, botId);
          return (
            member && (
              <li key={botId}>
                <Avatar bot={member} size={48} />
                <span className="recent-row-text">
                  <Said className="fb-text-row-name ellipsis">{member.name}</Said>
                  <span className="fb-text-preview muted">{activityText(member.activity)}</span>
                </span>
              </li>
            )
          );
        })}
      </ul>
    </aside>
  );
}

function BotPanel({ state, channel, bot }: { state: ClientState; channel: Channel; bot: Bot }) {
  const waiting = state.requests.find((r) => r.channelId === channel.channelId && r.botId === bot.botId);
  return (
    <aside className="bot-panel" aria-label={t.bot.details(bot.name)}>
      <Avatar bot={bot} size={150} />
      <Said as="h2" className="fb-text-bot-title">
        {bot.name}
      </Said>
      <Said as="p" className="fb-text-preview support">
        {bot.role}
      </Said>
      <p className={`fb-text-status ${waiting ? "accent" : "muted"}`}>{waiting ? t.bot.waitingSince(clockTime(waiting.openedAt)) : activityText(bot.activity)}</p>
    </aside>
  );
}
