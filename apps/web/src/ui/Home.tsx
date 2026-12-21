// Home: the owner's bots. The notice after time away, the pinned bots, the bots that wait for the
// owner, and the others by their latest message.
import { useId, useState } from "react";
import type { ChannelId } from "@foldbots/client-contract";
import type { BotProfile } from "../core/gaps.ts";
import { channelOfBot, lastMessage, unreadTotal, waitingAuthorizations, type ClientState } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Icon } from "./Icon.tsx";
import { RequestRow, UnreadBadge } from "./Request.tsx";
import { shortTime } from "./time.ts";

export function Home({
  state,
  wide,
  openChannel,
  onOpen,
}: {
  state: ClientState;
  wide: boolean;
  openChannel: ChannelId | null;
  onOpen: (channelId: ChannelId) => void;
}) {
  const [query, setQuery] = useState("");
  const searchId = useId();
  const match = (bot: BotProfile) => bot.name.toLocaleLowerCase(t.locale).includes(query.replace(/^@/, "").trim().toLocaleLowerCase(t.locale));
  const bots = state.bots.filter(match);
  const open = (bot: BotProfile) => {
    const channel = channelOfBot(state, bot.botId);
    if (channel) onOpen(channel.channelId);
  };

  const pinned = bots.filter((b) => b.pinned);
  const waiting = bots
    .map((bot) => ({ bot, waiting: waitingAuthorizations(state, bot.botId) }))
    .filter((w) => w.waiting.length > 0);
  const waitingCount = waiting.reduce((n, w) => n + w.waiting.length, 0);
  const recent = bots
    .filter((b) => !waiting.some((w) => w.bot.botId === b.botId))
    .map((bot) => {
      const channel = channelOfBot(state, bot.botId);
      return { bot, channel, last: channel && lastMessage(state, channel.channelId) };
    })
    .sort((a, b) => (b.last?.at ?? "").localeCompare(a.last?.at ?? ""));
  const unread = unreadTotal(state);

  return (
    <div className="home">
      <header className="home-top">
        <span className="space-mark" aria-hidden="true" />
        <h1 className="fb-text-space-name">{state.space?.name}</h1>
      </header>

      {state.away && (
        <p className="away" role="status">
          <Icon name="moon" size={20} className="away-icon" />
          <span className="fb-text-away-label">{t.away.since(shortTime(state.away.since))}</span>
          <span className="fb-text-support support">{t.away.summary(state.away.events, state.away.failures)}</span>
        </p>
      )}

      {pinned.length > 0 && (
        <nav aria-label={t.home.pinned}>
          <ul className="pinned">
            {pinned.map((bot) => {
              const channel = channelOfBot(state, bot.botId);
              return (
                <li key={bot.botId}>
                  <button type="button" className="pinned-bot" onClick={() => open(bot)} aria-label={t.home.open(bot.name)}>
                    <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={wide ? 78 : 102} />
                    <span className="pinned-name">
                      <span className="fb-text-pinned-name">{bot.name}</span>
                      <UnreadBadge count={channel?.unread ?? 0} />
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>
      )}

      {waiting.length > 0 && (
        <section className="home-section" aria-labelledby={`${searchId}-waiting`}>
          <div className="section-head">
            <h2 id={`${searchId}-waiting`} className="fb-text-section">
              {t.home.waiting}
            </h2>
            <span className="fb-text-meta accent">{t.home.requestCount(waitingCount)}</span>
          </div>
          <ul className="request-rows">
            {waiting.map(({ bot, waiting: list }) => {
              const channel = channelOfBot(state, bot.botId);
              return (
                <RequestRow
                  key={bot.botId}
                  bot={bot}
                  waiting={list}
                  unread={channel?.unread ?? 0}
                  selected={wide && channel?.channelId === openChannel}
                  onOpen={() => open(bot)}
                />
              );
            })}
          </ul>
        </section>
      )}

      {recent.length > 0 && (
        <section className="home-section" aria-labelledby={`${searchId}-recent`}>
          <div className="section-head">
            <h2 id={`${searchId}-recent`} className="fb-text-section">
              {t.home.recent}
            </h2>
            {unread > 0 && <span className="fb-text-meta muted">{t.home.unreadCount(unread)}</span>}
          </div>
          <ul className="recent-rows">
            {recent.map(({ bot, channel, last }) => (
              <li key={bot.botId}>
                <button
                  type="button"
                  className="recent-row"
                  aria-current={wide && channel?.channelId === openChannel ? "page" : undefined}
                  onClick={() => open(bot)}
                >
                  <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={48} />
                  <span className="recent-row-text">
                    <span className="recent-row-top">
                      <span className="fb-text-row-name">{bot.name}</span>
                      <UnreadBadge count={channel?.unread ?? 0} />
                      {last && (
                        <time className="fb-text-meta muted push" dateTime={last.at}>
                          {shortTime(last.at)}
                        </time>
                      )}
                    </span>
                    <span className={`fb-text-preview ellipsis ${(channel?.unread ?? 0) > 0 ? "" : "muted"}`}>
                      {last?.message.text}
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {bots.length === 0 && query !== "" && <p className="fb-text-support support empty">{t.home.noMatch(query)}</p>}

      <div className="search">
        <label htmlFor={searchId} className="visually-hidden">
          {t.home.searchLabel}
        </label>
        <Icon name="search" />
        <input
          id={searchId}
          type="search"
          className="fb-text-preview"
          placeholder={t.home.search}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          autoComplete="off"
        />
      </div>
    </div>
  );
}
