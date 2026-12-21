// One bot's channel: every stretch's messages as one scroll, the requests in place, and the field.
import { memo, useContext, useEffect, useId, useLayoutEffect, useRef, useState, type SubmitEvent } from "react";
import type { BotId, ChannelId, CommandId, Timestamp } from "@foldbots/client-contract";
import { composerEdit, emptyComposer, isLongPaste } from "@foldbots/foldies";
import { retryable, type BotProfile, type TimedAuthorization, type TimedMessage } from "../core/gaps.ts";
import { botById, bySeq, pendingAuthorizations, type ClientState, type Outgoing } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { useClient } from "./client-context.ts";
import { Icon } from "./Icon.tsx";
import { BotReactionsContext } from "./reactions.ts";
import { RequestCard, RequestSheet } from "./Request.tsx";
import { Said, isolate } from "./text.tsx";
import { clockTime, dayLabel } from "./time.ts";

/**
 * Gap: the contract has no end of a streamed message. A message counts as finished, and is read
 * out, after this long with no delta.
 */
export const STREAM_QUIET_MS = 1500;

/** The owner stops typing, for the bot's faces, after this long with no keystroke. */
export const TYPING_QUIET_MS = 3000;

/** The owner is at the end of the log when this close to it, in px. */
const END_SLACK = 32;

type Item =
  | { kind: "message"; key: string; seq: bigint; at: Timestamp; timed: TimedMessage }
  | { kind: "request"; key: string; seq: bigint; at: Timestamp; request: TimedAuthorization };

/** Who wrote a message, as the owner may trust it. */
type Writer = { kind: "owner" } | { kind: "bot"; bot: BotProfile } | { kind: "other"; label: string };

function writerOf(state: ClientState, { message }: TimedMessage): Writer {
  const { author } = message;
  switch (author.kind) {
    case "person":
      return author.personId === state.owner ? { kind: "owner" } : { kind: "other", label: t.conversation.otherPerson };
    case "bot": {
      const bot = botById(state, author.botId);
      return bot ? { kind: "bot", bot } : { kind: "other", label: t.conversation.unknownBot };
    }
    case "$unknown":
      return { kind: "other", label: t.conversation.unknownAuthor };
  }
}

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
  const titleRef = useRef<HTMLElement>(null);
  const atEnd = useRef(true);
  // Opening a conversation moves focus to its title, so keyboard and screen reader users land in it.
  useEffect(() => {
    titleRef.current?.focus({ preventScroll: true });
  }, []);

  const messages = state.messages.get(channelId) ?? [];
  // Requests stay in place, with the owner's answer, until the service no longer holds them.
  const requests = bot ? pendingAuthorizations(state, bot.botId) : [];
  const items: Item[] = [
    ...messages.map((timed): Item => ({ kind: "message", key: timed.message.messageId, seq: timed.seq, at: timed.at, timed })),
    ...requests.map((request): Item => ({ kind: "request", key: request.pending.authorizationId, seq: request.seq, at: request.at, request })),
  ].sort(bySeq);
  const outgoing = state.outgoing.filter((o) => o.channelId === channelId);
  const last = items.at(-1);
  const lastText = last?.kind === "message" ? last.timed.message.text : undefined;

  // Follow the stream only while the owner is at the end. Reading history, they stay where they are.
  useLayoutEffect(() => {
    const log = logRef.current;
    if (log && atEnd.current) log.scrollTop = log.scrollHeight;
  }, [items.length, outgoing.length, lastText]);

  const announcement = useAnnouncement(state, last);

  if (!bot) return null;
  const waiting = requests.length > 0;
  const status = waiting ? t.activity.awaitingApproval : t.activity[bot.activity];

  return (
    <section className="conversation" aria-label={t.conversation.messages(bot.name)}>
      <header className="conversation-header">
        {!wide && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={t.conversation.back}>
            <Icon name="arrowLeft" />
          </button>
        )}
        <Avatar botId={bot.botId} name={bot.name} color={bot.color} activity={bot.activity} size={48} />
        <span className="conversation-title">
          <Said as="h1" ref={titleRef} tabIndex={-1} className="fb-text-header-name">
            {bot.name}
          </Said>
          <span className={`fb-text-status ${statusTone(bot, waiting)}`}>{status}</span>
        </span>
      </header>

      {/* Read out once per message, when it is finished; the log itself is silent. */}
      <p className="visually-hidden" aria-live="polite">
        {announcement.text}
      </p>
      <div
        className="log"
        ref={logRef}
        role="log"
        aria-live="off"
        aria-busy={announcement.busy}
        aria-label={t.conversation.messages(bot.name)}
        tabIndex={0}
        onScroll={(e) => {
          const log = e.currentTarget;
          atEnd.current = log.scrollHeight - log.scrollTop - log.clientHeight <= END_SLACK;
        }}
      >
        {items.length === 0 && outgoing.length === 0 && <p className="fb-text-support support empty">{t.conversation.empty}</p>}
        {items.map((item, i) => {
          const previous = items[i - 1];
          const divider = previous === undefined || dayChanged(previous.at, item.at);
          return (
            <div key={item.key}>
              {divider && <DayDivider at={item.at} />}
              {item.kind === "message" ? (
                <Message writer={writerOf(state, item.timed)} timed={item.timed} />
              ) : (
                <RequestCard
                  bot={bot}
                  request={item.request}
                  answer={state.answers.get(item.request.pending.authorizationId)}
                  inlineActions={wide}
                  onOpen={() => setSheetFor(item.request)}
                  onAnswer={(decision) => client.answer(item.request.pending.authorizationId, decision)}
                  onRetry={() => {
                    const answer = state.answers.get(item.request.pending.authorizationId);
                    if (answer) client.retry(answer.commandId);
                  }}
                />
              )}
            </div>
          );
        })}
        {outgoing.map((o) => (
          <OutgoingMessage key={o.commandId} outgoing={o} onRetry={(id) => client.retry(id)} onDismiss={(id) => client.dismiss(id)} />
        ))}
      </div>

      <Composer
        botId={bot.botId}
        botName={bot.name}
        onSend={(text) => {
          // The owner's own message brings them to the end.
          atEnd.current = true;
          client.postMessage(channelId, text);
        }}
      />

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

/**
 * What the live region says, and whether the log is still changing. The last item that is not
 * the owner's is read out once, after `STREAM_QUIET_MS` with no change; until then the log is
 * busy. What was there when the conversation opened is never read out.
 */
function useAnnouncement(state: ClientState, last: Item | undefined): { text: string; busy: boolean } {
  const lastKey = last?.key;
  const pendingText = last === undefined ? null : spoken(state, last);
  const [done, setDone] = useState<{ key: string | undefined; text: string }>({ key: lastKey, text: "" });
  const busy = pendingText !== null && lastKey !== done.key;
  useEffect(() => {
    if (!busy) return;
    const timer = setTimeout(() => setDone({ key: lastKey, text: pendingText }), STREAM_QUIET_MS);
    return () => clearTimeout(timer);
  }, [busy, lastKey, pendingText]);
  return { text: done.text, busy };
}

/** What a screen reader hears for an item, or null for the owner's own words. */
function spoken(state: ClientState, item: Item): string | null {
  if (item.kind === "request") {
    const bot = botById(state, item.request.pending.botId);
    return t.conversation.said(bot?.name ?? t.conversation.unknownBot, item.request.pending.summary);
  }
  const writer = writerOf(state, item.timed);
  switch (writer.kind) {
    case "owner":
      return null;
    case "bot":
      return t.conversation.said(writer.bot.name, item.timed.message.text);
    case "other":
      return t.conversation.said(writer.label, item.timed.message.text);
  }
}

function statusTone(bot: BotProfile, waiting: boolean): string {
  if (waiting || bot.activity === "awaitingApproval" || bot.activity === "asking") return "accent";
  if (bot.activity === "error") return "danger";
  return "muted";
}

const dayChanged = (a: Timestamp, b: Timestamp) => new Date(a).toDateString() !== new Date(b).toDateString();

function DayDivider({ at }: { at: Timestamp }) {
  return (
    <p className="day-divider fb-text-meta muted" role="separator">
      <span>{dayLabel(at)}</span>
    </p>
  );
}

/** Two writers draw the same: the owner, the same label, or the same bot as it shows. */
function sameWriter(a: Writer, b: Writer): boolean {
  if (a.kind === "bot" && b.kind === "bot") {
    return a.bot.botId === b.bot.botId && a.bot.name === b.bot.name && a.bot.color === b.bot.color && a.bot.activity === b.bot.activity;
  }
  if (a.kind === "other" && b.kind === "other") return a.label === b.label;
  return a.kind === b.kind;
}

/** A delta replaces only its own message, so the rest of the log skips rendering. */
const Message = memo(MessageView, (a, b) => a.timed === b.timed && sameWriter(a.writer, b.writer));

function MessageView({ writer, timed }: { writer: Writer; timed: TimedMessage }) {
  const { message, at } = timed;
  if (writer.kind === "owner") {
    return (
      <div className="message message-owner">
        <Said as="p" className="fb-text-body">
          {message.text}
        </Said>
      </div>
    );
  }
  return (
    <article className="message message-bot">
      {writer.kind === "bot" ? (
        <Avatar botId={writer.bot.botId} name={writer.bot.name} color={writer.bot.color} activity={writer.bot.activity} size={36} still />
      ) : (
        <span className="author-unknown" aria-hidden="true">
          ?
        </span>
      )}
      <div className="message-content">
        <header className="message-head">
          {writer.kind === "bot" ? (
            <Said className="fb-text-message-name">{writer.bot.name}</Said>
          ) : (
            <span className="fb-text-message-name muted">{writer.label}</span>
          )}
          <time className="fb-text-meta muted" dateTime={at}>
            {clockTime(at)}
          </time>
        </header>
        <Said as="p" className="fb-text-body">
          {message.text}
        </Said>
      </div>
    </article>
  );
}

function OutgoingMessage({
  outgoing,
  onRetry,
  onDismiss,
}: {
  outgoing: Outgoing;
  onRetry: (commandId: CommandId) => void;
  onDismiss: (commandId: CommandId) => void;
}) {
  return (
    <div className={`message message-owner ${outgoing.status === "sending" ? "message-sending" : "message-failed"}`}>
      <Said as="p" className="fb-text-body">
        {outgoing.text}
      </Said>
      {outgoing.status === "sending" ? (
        <span className="fb-text-small muted">{t.conversation.sending}</span>
      ) : (
        <div className="message-failed-actions">
          <p className="fb-text-small danger" role="status">
            {t.conversation.notSent(t.refusal[outgoing.refusal])}
          </p>
          {retryable(outgoing.refusal) && (
            <button type="button" className="link fb-text-small" onClick={() => onRetry(outgoing.commandId)}>
              {t.request.retry}
            </button>
          )}
          <button type="button" className="link fb-text-small" onClick={() => onDismiss(outgoing.commandId)}>
            {t.conversation.dismiss}
          </button>
        </div>
      )}
    </div>
  );
}

/** The field. What the owner types plays on the bot's faces: the package says what it means. */
function Composer({ botId, botName, onSend }: { botId: BotId; botName: string; onSend: (text: string) => void }) {
  const reactions = useContext(BotReactionsContext);
  const [text, setText] = useState("");
  const memory = useRef(emptyComposer);
  const id = useId();
  // Keystrokes since the owner started typing; 0 when they are not typing.
  const [keystrokes, setKeystrokes] = useState(0);
  const typing = keystrokes > 0;
  useEffect(() => {
    if (!typing) return;
    reactions.hold(botId, "typing", true);
    return () => reactions.hold(botId, "typing", false);
  }, [reactions, botId, typing]);
  useEffect(() => {
    if (keystrokes === 0) return;
    const quiet = setTimeout(() => setKeystrokes(0), TYPING_QUIET_MS);
    return () => clearTimeout(quiet);
  }, [keystrokes]);
  const edit = (next: string) => {
    const { reactions: played, memory: kept } = composerEdit(memory.current, next);
    memory.current = kept;
    for (const reaction of played) reactions.play(botId, reaction);
    setText(next);
    setKeystrokes((n) => (next === "" ? 0 : n + 1));
  };
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    const trimmed = text.trim();
    if (trimmed === "") return;
    // The face takes the message when the service accepts it: see reactionsBetween.
    onSend(trimmed);
    memory.current = emptyComposer;
    setText("");
    setKeystrokes(0);
  };
  return (
    <form className="composer" onSubmit={submit}>
      <label htmlFor={id} className="visually-hidden">
        {t.conversation.placeholder(botName)}
      </label>
      <input
        id={id}
        className="fb-text-preview"
        placeholder={t.conversation.placeholder(isolate(botName))}
        value={text}
        onChange={(e) => edit(e.target.value)}
        onBlur={() => setKeystrokes(0)}
        onPaste={(e) => {
          if (isLongPaste(e.clipboardData.getData("text"))) reactions.play(botId, "pastedLong");
        }}
        autoComplete="off"
      />
      <button type="submit" className="send" aria-label={t.conversation.send} disabled={text.trim() === ""}>
        <Icon name="arrowUp" />
      </button>
    </form>
  );
}
