// Home: the notice after time away, the pinned bots, the requests that wait for the owner, and the
// other conversations, the one with the newest message first.
import type { AwayNotice, Bot, Channel, ChannelId, RequestSummary } from "@foldbots/client-contract";
import { useId, useRef, useState } from "react";
import { botById, channelById, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { channelName, channelOfBot, directBot } from "./channels.ts";
import { useClient } from "./client-context.ts";
import { Icon } from "./Icon.tsx";
import { RequestRow, UnreadBadge } from "./Request.tsx";
import { Said, isolate } from "./text.tsx";
import { shortTime } from "./time.ts";
import { awayText } from "./words.ts";

export function Home({ state, wide, openChannel, onOpen }: { state: ClientState; wide: boolean; openChannel: ChannelId | null; onOpen: (channelId: ChannelId) => void }) {
  const client = useClient();
  const [query, setQuery] = useState("");
  const searchId = useId();
  const title = useRef<HTMLElement>(null);
  const wanted = query.replace(/^@/, "").trim().toLocaleLowerCase(t.locale);
  const match = (name: string) => name.toLocaleLowerCase(t.locale).includes(wanted);

  const pinned = state.bots.filter((b) => b.pinned && match(b.name));
  const waiting = waitingRows(state).filter((w) => match(w.bot.name));
  const waitingCount = waiting.reduce((n, w) => n + w.requests.length, 0);
  const waits = new Set(waitingRows(state).map((w) => w.channel.channelId));
  const recent = state.recent.flatMap((id) => {
    const channel = channelById(state, id);
    if (channel === undefined || waits.has(id)) return [];
    const name = channelName(state, channel);
    return match(name) ? [{ channel, name, bot: directBot(state, channel) }] : [];
  });
  const unread = state.channels.reduce((sum, c) => sum + c.unread, 0);
  const selected = (id: ChannelId) => (wide && id === openChannel ? "page" : undefined);

  return (
    <div className="home">
      <header className="home-top">
        <span className="space-mark" aria-hidden="true" />
        <Said as="h1" ref={title} tabIndex={-1} className="fb-text-space-name">
          {state.space?.name}
        </Said>
      </header>

      {/* A desktop says it in the conversation beside this list. */}
      {!wide && state.spaceFull === true && (
        <p className="fb-text-small support" role="status">
          {t.app.spaceFull}
        </p>
      )}

      {state.away && !state.away.dismissed && (
        <Away
          away={state.away}
          onDismiss={() => {
            client.dismissAway();
            title.current?.focus();
          }}
        />
      )}

      {pinned.length > 0 && (
        <nav aria-label={t.home.pinned}>
          <ul className="pinned">
            {pinned.map((bot) => {
              const channel = channelOfBot(state, bot.botId);
              return (
                <li key={bot.botId}>
                  <button
                    type="button"
                    className="pinned-bot"
                    disabled={channel === undefined}
                    onClick={() => channel && onOpen(channel.channelId)}
                    aria-label={t.home.open(bot.name)}
                  >
                    <Avatar bot={bot} size={wide ? 78 : 102} />
                    <span className="pinned-name">
                      <Said className="fb-text-pinned-name">{bot.name}</Said>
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
            {waiting.map(({ bot, channel, requests }) => (
              <RequestRow
                key={`${channel.channelId} ${bot.botId}`}
                bot={bot}
                requests={requests}
                state={state}
                unread={channel.unread}
                selected={selected(channel.channelId) !== undefined}
                onOpen={() => onOpen(channel.channelId)}
              />
            ))}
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
            {recent.map(({ channel, name, bot }) => (
              <li key={channel.channelId}>
                <button type="button" className="recent-row" aria-current={selected(channel.channelId)} onClick={() => onOpen(channel.channelId)}>
                  {bot ? (
                    <Avatar bot={bot} size={48} />
                  ) : (
                    <span className="channel-mark" aria-hidden="true">
                      <Icon name="hash" />
                    </span>
                  )}
                  <span className="recent-row-text">
                    <span className="recent-row-top">
                      <Said className="fb-text-row-name ellipsis">{name}</Said>
                      <UnreadBadge count={channel.unread} />
                      {channel.lastMessage && (
                        <time className="fb-text-meta muted push" dateTime={channel.lastMessage.sentAt}>
                          {shortTime(channel.lastMessage.sentAt)}
                        </time>
                      )}
                    </span>
                    <Said className={`fb-text-preview ellipsis ${channel.unread > 0 ? "" : "muted"}`}>{channel.lastMessage?.text}</Said>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {pinned.length + waiting.length + recent.length === 0 && query !== "" && (
        <p className="fb-text-support support empty">{t.home.noMatch(isolate(query))}</p>
      )}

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

function Away({ away, onDismiss }: { away: AwayNotice; onDismiss: () => void }) {
  return (
    <div className="away">
      <p className="away-text" role="status">
        <Icon name="moon" size={20} className="away-icon" />
        <span className="fb-text-away-label">{t.away.since(shortTime(away.since))}</span>
        <span className="fb-text-support support">{awayText(away)}</span>
      </p>
      <button type="button" className="icon-button" onClick={onDismiss} aria-label={t.away.dismiss}>
        <Icon name="close" size={20} />
      </button>
    </div>
  );
}

/**
 * What waits for the owner is what the service holds as open, whatever the owner answered: a
 * request leaves when the service says it ended. One row per bot and channel, the oldest first.
 */
function waitingRows(state: ClientState): { bot: Bot; channel: Channel; requests: RequestSummary[] }[] {
  const rows = new Map<string, { bot: Bot; channel: Channel; requests: RequestSummary[] }>();
  for (const request of state.requests) {
    const key = `${request.channelId} ${request.botId}`;
    const row = rows.get(key);
    if (row) row.requests.push(request);
    else {
      const bot = botById(state, request.botId);
      const channel = channelById(state, request.channelId);
      if (bot && channel) rows.set(key, { bot, channel, requests: [request] });
    }
  }
  return [...rows.values()];
}
