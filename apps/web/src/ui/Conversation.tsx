// One bot's channel: every stretch's messages as one scroll, the requests in place, and the field.
import { useEffect, useId, useLayoutEffect, useRef, useState, type SubmitEvent } from "react";
import type { ChannelId, Timestamp } from "@foldbots/client-contract";
import type { BotProfile, TimedAuthorization, TimedMessage } from "../core/gaps.ts";
import { botById, waitingAuthorizations, type ClientState } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { useClient } from "./client-context.ts";
import { Icon } from "./Icon.tsx";
import { RequestCard, RequestSheet } from "./Request.tsx";
import { clockTime, shortTime } from "./time.ts";

type Item = { kind: "message"; at: Timestamp; timed: TimedMessage } | { kind: "request"; at: Timestamp; request: TimedAuthorization };

export function Conversation({
  state,
  channelId,
  wide,
  onBack,
}: {
  state: ClientState;
  channelId: ChannelId;
  wide: boolean;
  onBack: () => void;
}) {
  const client = useClient();
  const channel = state.channels.find((c) => c.channelId === channelId);
  const bot = channel && botById(state, channel.botId);
  const [sheetFor, setSheetFor] = useState<TimedAuthorization | null>(null);
  const logRef = useRef<HTMLDivElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  // Opening a conversation moves focus to its title, so keyboard and screen reader users land in it.
  useEffect(() => {
    titleRef.current?.focus({ preventScroll: true });
  }, [channelId]);

  const messages = state.messages.get(channelId) ?? [];
  // Requests the owner already answered stay in place with their answer until the service resolves them.
  const requests = bot ? state.authorizations.filter((a) => a.pending.botId === bot.botId) : [];
  const items: Item[] = [
    ...messages.map((timed): Item => ({ kind: "message", at: timed.at, timed })),
    ...requests.map((request): Item => ({ kind: "request", at: request.at, request })),
  ].sort((a, b) => a.at.localeCompare(b.at));
  const outgoing = state.outgoing.filter((o) => o.channelId === channelId);
  const lastText = messages.at(-1)?.message.text;

  useLayoutEffect(() => {
    const log = logRef.current;
    if (log) log.scrollTop = log.scrollHeight;
  }, [channelId, items.length, outgoing.length, lastText]);

  if (!bot) return null;
  const waitingSince = waitingAuthorizations(state, bot.botId)[0];
  const status = waitingSince ? t.activity.awaitingApproval : t.activity[bot.activity];

  return (
    <section className="conversation" aria-label={t.conversation.messages(bot.name)}>
      <header className="conversation-header">
        {!wide && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={t.conversation.back}>
            <Icon name="arrowLeft" />
          </button>
        )}
        <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={48} />
        <span className="conversation-title">
          <h1 ref={titleRef} tabIndex={-1} className="fb-text-header-name">{bot.name}</h1>
          <span className={`fb-text-status ${statusTone(bot, waitingSince !== undefined)}`}>{status}</span>
        </span>
      </header>

      <div className="log" ref={logRef} role="log" aria-live="polite" aria-relevant="additions text" tabIndex={0}>
        {items.length === 0 && outgoing.length === 0 && <p className="fb-text-support support empty">{t.conversation.empty}</p>}
        {items.map((item, i) => {
          const previous = items[i - 1];
          const divider = previous === undefined || dayChanged(previous.at, item.at);
          return (
            <div key={item.kind === "message" ? item.timed.message.messageId : item.request.pending.authorizationId}>
              {divider && <DayDivider at={item.at} />}
              {item.kind === "message" ? (
                <Message bot={bot} timed={item.timed} />
              ) : (
                <RequestCard
                  bot={bot}
                  request={item.request}
                  answer={state.answers.get(item.request.pending.authorizationId)}
                  inlineActions={wide}
                  onOpen={() => setSheetFor(item.request)}
                  onAnswer={(decision) => client.answer(item.request.pending.authorizationId, decision)}
                />
              )}
            </div>
          );
        })}
        {outgoing.map((o) => (
          <div key={o.commandId} className="message message-owner message-sending">
            <p className="fb-text-body">{o.text}</p>
            <span className="fb-text-small muted">{t.conversation.sending}</span>
          </div>
        ))}
      </div>

      <Composer key={channelId} botName={bot.name} onSend={(text) => client.postMessage(channelId, text)} />

      {sheetFor && !wide && (
        <RequestSheet
          bot={bot}
          request={sheetFor}
          onAnswer={(decision) => client.answer(sheetFor.pending.authorizationId, decision)}
          onClose={() => setSheetFor(null)}
        />
      )}
    </section>
  );
}

function statusTone(bot: BotProfile, waiting: boolean): string {
  if (waiting || bot.activity === "awaitingApproval" || bot.activity === "asking") return "accent";
  if (bot.activity === "error") return "danger";
  return "muted";
}

const dayChanged = (a: Timestamp, b: Timestamp) => new Date(a).toDateString() !== new Date(b).toDateString();

function DayDivider({ at }: { at: Timestamp }) {
  const label = shortTime(at).includes(":") ? t.time.today : shortTime(at);
  return (
    <p className="day-divider fb-text-meta muted" role="separator">
      <span>{label}</span>
    </p>
  );
}

function Message({ bot, timed }: { bot: BotProfile; timed: TimedMessage }) {
  const { message, at } = timed;
  if (message.author.kind !== "bot") {
    return (
      <div className="message message-owner">
        <p className="fb-text-body">{message.text}</p>
      </div>
    );
  }
  return (
    <article className="message message-bot">
      <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={36} />
      <div className="message-content">
        <header className="message-head">
          <span className="fb-text-message-name">{bot.name}</span>
          <time className="fb-text-meta muted" dateTime={at}>
            {clockTime(at)}
          </time>
        </header>
        <p className="fb-text-body">{message.text}</p>
      </div>
    </article>
  );
}

function Composer({ botName, onSend }: { botName: string; onSend: (text: string) => void }) {
  const [text, setText] = useState("");
  const id = useId();
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    const trimmed = text.trim();
    if (trimmed === "") return;
    onSend(trimmed);
    setText("");
  };
  return (
    <form className="composer" onSubmit={submit}>
      <label htmlFor={id} className="visually-hidden">
        {t.conversation.placeholder(botName)}
      </label>
      <input
        id={id}
        className="fb-text-preview"
        placeholder={t.conversation.placeholder(botName)}
        value={text}
        onChange={(e) => setText(e.target.value)}
        autoComplete="off"
      />
      <button type="submit" className="send" aria-label={t.conversation.send} disabled={text.trim() === ""}>
        <Icon name="arrowUp" />
      </button>
    </form>
  );
}
