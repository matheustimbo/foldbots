// One channel: its messages as one scroll, the requests that wait at the end, and the field.
import { memo, useContext, useEffect, useId, useLayoutEffect, useRef, useState, type SubmitEvent } from "react";
import { isBlank, type Bot, type BotId, type ChannelId, type CommandId, type Message, type MessageId, type RequestSummary } from "@foldbots/client-contract";
import { composerEdit, emptyComposer, isLongPaste } from "@foldbots/foldies";
import { retryable } from "../core/client.ts";
import { botById, channelById, endedLines, outgoingTexts, shownHistory, type ClientState, type OutgoingText } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar, sameFace } from "./Avatar.tsx";
import { useClient } from "./client-context.ts";
import { channelName, directBot } from "./channels.ts";
import { Icon } from "./Icon.tsx";
import { BotReactionsContext } from "./reactions.ts";
import { EndedLine, RequestCard, RequestSheet, botStyle } from "./Request.tsx";
import { BotName, Said, inFull, isolate } from "./text.tsx";
import { clockTime, dayLabel, sameDay } from "./time.ts";
import { activityText, failedText, refusalText } from "./words.ts";

/** What is new is read out after this long with nothing newer, so a burst is read once, at its end. */
export const ANNOUNCE_QUIET_MS = 1000;
/** The most of one message read out, in characters. All of it is in the log. */
const ANNOUNCE_MAX = 500;

/** The owner stops typing, for the bot's faces, after this long with no keystroke. */
export const TYPING_QUIET_MS = 3000;

/** The owner is at the end of the log when this close to it, in px. */
const END_SLACK = 32;
/** Scrolling this close to the start of the log reads the page before it, in px. */
const OLDER_WITHIN = 200;

/** Who wrote a message, as the owner may trust it. */
type Writer = { kind: "owner" } | { kind: "bot"; bot: Bot } | { kind: "other"; label: string };

function writerOf(state: ClientState, { author }: Message): Writer {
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

export function Conversation({ state, channelId, wide, onBack }: { state: ClientState; channelId: ChannelId; wide: boolean; onBack: () => void }) {
  const client = useClient();
  const channel = channelById(state, channelId);
  const [sheetFor, setSheetFor] = useState<RequestSummary | null>(null);
  const titleRef = useRef<HTMLElement>(null);
  // Opening a conversation moves focus to its title, so keyboard and screen reader users land in it.
  useEffect(() => {
    titleRef.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => client.show(channelId), [client, channelId]);

  const history = shownHistory(state, channelId);
  const messages = history?.messages ?? [];
  // Requests stay at the end, with the owner's answer, until the service says they ended.
  const requests = state.requests.filter((r) => r.channelId === channelId);
  const outgoing = outgoingTexts(state, channelId);
  const sheetBot = sheetFor && botById(state, sheetFor.botId);
  const sheetOpen = sheetBot !== null && sheetBot !== undefined && !wide;
  // Nothing behind the open sheet is seen.
  const toSee = (channel?.unread ?? 0) > 0 && !sheetOpen;
  const { ref: logRef, onScroll, toEnd } = useLog(messages, toSee, {
    onOlder: () => {
      if (history?.hasOlder && !state.pageRefusals.has(channelId)) client.readOlder(channelId);
    },
    onSeen: (messageId) => client.markRead(channelId, messageId),
  });
  const announcement = useAnnouncement(state, history === undefined ? null : messages.at(-1), requests);

  if (channel === undefined) return null;
  const bot = directBot(state, channel);
  const name = channelName(state, channel);
  const refusal = state.pageRefusals.get(channelId);
  const ended = endedLines(state, channelId);
  const endedAfter = (messageId: MessageId | null) => ended.get(messageId)?.map((e) => <EndedLine key={e.request.requestId} ended={e} state={state} />);

  return (
    <section className="conversation" aria-label={t.conversation.messages(name)}>
      <header className="conversation-header">
        {!wide && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={t.conversation.back}>
            <Icon name="arrowLeft" />
          </button>
        )}
        {bot && <Avatar bot={bot} size={48} />}
        <span className="conversation-title">
          {bot ? (
            <BotName bot={bot} as="h1" ref={titleRef} tabIndex={-1} className="fb-text-header-name" />
          ) : (
            <Said as="h1" ref={titleRef} tabIndex={-1} className="fb-text-header-name">
              {name}
            </Said>
          )}
          {bot ? <BotStatus bot={bot} waiting={requests.length > 0} /> : <span className="fb-text-status muted">{t.channel.members(channel.botIds.length)}</span>}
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
        aria-label={t.conversation.messages(name)}
        tabIndex={0}
        onScroll={onScroll}
      >
        {refusal !== undefined ? (
          <div className="log-note">
            <p className="fb-text-support danger" role="status">
              {t.conversation.notRead(refusalText(refusal))}
            </p>
            <button type="button" className="log-link fb-text-support" onClick={() => client.readOlder(channelId)}>
              {t.conversation.retry}
            </button>
          </div>
        ) : history === undefined ? (
          <p className="fb-text-support support empty" role="status">
            {t.conversation.loading}
          </p>
        ) : (
          history.hasOlder && (
            <div className="log-note">
              <button type="button" className="log-link fb-text-support" onClick={() => client.readOlder(channelId)}>
                {t.conversation.older}
              </button>
            </div>
          )
        )}
        {history !== undefined && messages.length + requests.length + outgoing.length + ended.size === 0 && (
          <p className="fb-text-support support empty">{t.conversation.empty}</p>
        )}
        {endedAfter(null)}
        {messages.map((message, i) => {
          const previous = messages[i - 1];
          return (
            <div key={message.messageId} data-message={message.messageId} data-writing={message.state === "writing" ? "" : undefined}>
              {(previous === undefined || !sameDay(previous.sentAt, message.sentAt)) && (
                <p className="day-divider fb-text-meta muted" role="separator">
                  <span>{dayLabel(message.sentAt)}</span>
                </p>
              )}
              <MessageItem writer={writerOf(state, message)} message={message} inChannel={bot === undefined} />
              {endedAfter(message.messageId)}
            </div>
          );
        })}
        {outgoing.map((o) => (
          <OutgoingMessage key={o.id} outgoing={o} onRetry={(id) => client.retry(id)} onDismiss={(id) => client.dismiss(id)} />
        ))}
        {requests.map((request) => {
          const asking = botById(state, request.botId);
          return asking && <RequestCard key={request.requestId} bot={asking} request={request} state={state} wide={wide} onOpen={() => setSheetFor(request)} />;
        })}
      </div>

      {state.spaceFull === true && (
        <p className="composer-note fb-text-small support" role="status">
          {t.app.spaceFull}
        </p>
      )}
      <Composer
        botIds={channel.botIds}
        name={name}
        onSend={(text) => {
          // The owner's own message brings them to the end.
          toEnd();
          return client.postMessage(channelId, text).length;
        }}
      />

      {sheetFor && sheetOpen && <RequestSheet key={sheetFor.requestId} bot={sheetBot} request={sheetFor} state={state} onClose={() => setSheetFor(null)} />}
    </section>
  );
}

/**
 * Where the owner is in the log. At the end, it follows what arrives. Anywhere else, the first
 * message on screen keeps its place whatever is added above or below it. And the newest whole
 * message on screen, in a page the owner can see, is the one they read up to. `toSee`: there are
 * unread messages, and nothing covers the log.
 */
function useLog(messages: readonly Message[], toSee: boolean, on: { onOlder: () => void; onSeen: (messageId: MessageId) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const place = useRef<{ id: string; top: number } | null>(null);

  const rows = (log: HTMLElement) => [...log.querySelectorAll<HTMLElement>("[data-message]")];
  const remember = (log: HTMLElement) => {
    const { top } = log.getBoundingClientRect();
    const first = rows(log).find((row) => row.getBoundingClientRect().bottom > top);
    place.current = first ? { id: first.dataset.message ?? "", top: first.getBoundingClientRect().top - top } : null;
  };
  const see = () => {
    const log = ref.current;
    if (log === null || !toSee || document.visibilityState !== "visible") return;
    const end = log.getBoundingClientRect().bottom;
    const seen = rows(log).findLast((row) => row.dataset.writing === undefined && row.getBoundingClientRect().bottom <= end + 1);
    if (seen?.dataset.message !== undefined) on.onSeen(seen.dataset.message as MessageId);
  };

  // After every render: anything in the log may have changed its height.
  useLayoutEffect(() => {
    const log = ref.current;
    if (log === null) return;
    if (atEnd.current) log.scrollTop = log.scrollHeight;
    else if (place.current !== null) {
      const { id, top } = place.current;
      const row = rows(log).find((r) => r.dataset.message === id);
      if (row) log.scrollTop += row.getBoundingClientRect().top - log.getBoundingClientRect().top - top;
    }
    remember(log);
  });

  const latest = useRef(see);
  useEffect(() => {
    latest.current = see;
  });
  useEffect(() => latest.current(), [messages, toSee]);
  useEffect(() => {
    const visible = () => latest.current();
    document.addEventListener("visibilitychange", visible);
    return () => document.removeEventListener("visibilitychange", visible);
  }, []);

  return {
    ref,
    onScroll: () => {
      const log = ref.current;
      if (log === null) return;
      atEnd.current = log.scrollHeight - log.scrollTop - log.clientHeight <= END_SLACK;
      remember(log);
      see();
      if (log.scrollTop < OLDER_WITHIN && !atEnd.current) on.onOlder();
    },
    toEnd: () => {
      atEnd.current = true;
    },
  };
}

/**
 * What the live region says, and whether a message is still being written. The newest request is
 * read out at once. The newest message that is not the owner's is read out when whole and after
 * `ANNOUNCE_QUIET_MS` with nothing newer. Each once. What was there when the history first arrived is never
 * read out. `last` is null until then.
 */
function useAnnouncement(state: ClientState, last: Message | undefined | null, requests: readonly RequestSummary[]): { text: string; busy: boolean } {
  const [done, setDone] = useState<{ message: MessageId | undefined; requests: string; text: string } | null>(null);
  const open = requests.map((r) => r.requestId).join(" ");
  if (done === null && last !== null) setDone({ message: last?.messageId, requests: open, text: "" });
  const words = last ? spoken(state, last) : null;
  const busy = done !== null && last?.state === "writing" && last.messageId !== done.message;
  const newMessage = done !== null && words !== null && !busy && last?.messageId !== done.message;
  const known = done?.requests.split(" ") ?? [];
  const asked = done === null ? undefined : requests.findLast((r) => !known.includes(r.requestId));
  const asking = asked !== undefined;
  const text = asked ? askedAloud(state, asked) : newMessage ? words : null;
  // A request goes before the newest message, which is still to be read out after it.
  const message = newMessage && !asking ? last?.messageId : done?.message;
  useEffect(() => {
    if (text === null) return;
    const timer = setTimeout(() => setDone({ message, requests: open, text }), asking ? 0 : ANNOUNCE_QUIET_MS);
    return () => clearTimeout(timer);
  }, [text, message, open, asking]);
  return { text: done?.text ?? "", busy };
}

/** What a screen reader hears for a message, or null for the owner's own words. */
function spoken(state: ClientState, message: Message): string | null {
  const writer = writerOf(state, message);
  if (writer.kind === "owner") return null;
  const text = message.text.length > ANNOUNCE_MAX ? `${message.text.slice(0, ANNOUNCE_MAX).toWellFormed()}…` : message.text;
  const said = t.conversation.said(writer.kind === "bot" ? writer.bot.name : writer.label, text);
  return message.state === "failed" ? `${said} ${failedText(message)}` : said;
}

function askedAloud(state: ClientState, request: RequestSummary): string {
  const name = botById(state, request.botId)?.name ?? t.conversation.unknownBot;
  return `${t.request.asks(name)}. ${t.conversation.said(t.request.says(name), inFull(request.summary))}`;
}

function BotStatus({ bot, waiting }: { bot: Bot; waiting: boolean }) {
  const asks = bot.activity === "awaitingApproval" || bot.activity === "asking";
  const tone = waiting || asks ? "accent" : bot.activity === "error" ? "danger" : "muted";
  return <span className={`fb-text-status ${tone}`}>{waiting && !asks ? t.bot.waiting : activityText(bot.activity)}</span>;
}

/** Two writers draw the same: the owner, the same label, or the same bot as it shows. */
function sameWriter(a: Writer, b: Writer): boolean {
  if (a.kind === "bot" && b.kind === "bot") return sameFace(a.bot, b.bot) && a.bot.job === b.bot.job;
  if (a.kind === "other" && b.kind === "other") return a.label === b.label;
  return a.kind === b.kind;
}

/** A piece of text replaces only its own message, so the rest of the log skips rendering. */
const MessageItem = memo(MessageView, (a, b) => a.message === b.message && a.inChannel === b.inChannel && sameWriter(a.writer, b.writer));

function MessageView({ writer, message, inChannel }: { writer: Writer; message: Message; inChannel: boolean }) {
  const attachments = message.attachments.length > 0 && <p className="fb-text-small muted">{t.conversation.attachments(message.attachments.length)}</p>;
  if (writer.kind === "owner") {
    return (
      <div className="message message-owner">
        <Said as="p" className="fb-text-body message-text">
          {message.text}
        </Said>
        {attachments}
      </div>
    );
  }
  return (
    <article className="message message-bot" style={inChannel && writer.kind === "bot" ? botStyle(writer.bot.look) : undefined}>
      {writer.kind === "bot" ? (
        <Avatar bot={writer.bot} size={36} still />
      ) : (
        <span className="author-unknown" aria-hidden="true">
          ?
        </span>
      )}
      <div className="message-content">
        <header className="message-head">
          {writer.kind === "bot" ? (
            <BotName bot={writer.bot} className={`fb-text-message-name ${inChannel ? "bot-name" : ""}`} />
          ) : (
            <span className="fb-text-message-name muted">{writer.label}</span>
          )}
          <time className="fb-text-meta muted" dateTime={message.sentAt}>
            {clockTime(message.sentAt)}
          </time>
        </header>
        {message.text === "" && message.state === "writing" ? (
          <p className="fb-text-body muted">{t.conversation.writing}</p>
        ) : (
          <Said as="p" className="fb-text-body message-text">
            {message.text}
          </Said>
        )}
        {message.state === "failed" && <p className="message-stopped fb-text-small danger">{failedText(message)}</p>}
        {attachments}
      </div>
    </article>
  );
}

function OutgoingMessage({
  outgoing,
  onRetry,
  onDismiss,
}: {
  outgoing: OutgoingText;
  onRetry: (id: CommandId) => void;
  onDismiss: (id: CommandId) => void;
}) {
  const tone = { sending: "message-sending", accepted: "", failed: "message-failed" }[outgoing.status];
  return (
    <div className={`message message-owner ${tone}`}>
      <Said as="p" className="fb-text-body message-text">
        {outgoing.text}
      </Said>
      {outgoing.status === "sending" && <span className="fb-text-small muted">{t.conversation.sending}</span>}
      {outgoing.status === "failed" && (
        <div className="message-failed-actions">
          <p className="fb-text-small danger" role="status">
            {t.conversation.notSent(refusalText(outgoing.refusal))}
          </p>
          {retryable(outgoing.refusal) && (
            <button type="button" className="link fb-text-small" onClick={() => onRetry(outgoing.id)}>
              {t.conversation.retry}
            </button>
          )}
          <button type="button" className="link fb-text-small" onClick={() => onDismiss(outgoing.id)}>
            {t.conversation.dismiss}
          </button>
        </div>
      )}
    </div>
  );
}

/** The field. What the owner types plays on the bots' faces: the package says what it means. */
function Composer({ botIds, name, onSend }: { botIds: readonly BotId[]; name: string; /** Returns how many messages the text became. */ onSend: (text: string) => number }) {
  const reactions = useContext(BotReactionsContext);
  const [text, setText] = useState("");
  const [parts, setParts] = useState(1);
  const memory = useRef(emptyComposer);
  const id = useId();
  // Keystrokes since the owner started typing; 0 when they are not typing.
  const [keystrokes, setKeystrokes] = useState(0);
  const typing = keystrokes > 0;
  const bots = botIds.join(" ");
  useEffect(() => {
    if (!typing) return;
    const ids = bots.split(" ") as BotId[];
    for (const botId of ids) reactions.hold(botId, "typing", true);
    return () => {
      for (const botId of ids) reactions.hold(botId, "typing", false);
    };
  }, [reactions, bots, typing]);
  useEffect(() => {
    if (keystrokes === 0) return;
    const quiet = setTimeout(() => setKeystrokes(0), TYPING_QUIET_MS);
    return () => clearTimeout(quiet);
  }, [keystrokes]);
  const edit = (next: string) => {
    const { reactions: played, memory: kept } = composerEdit(memory.current, next);
    memory.current = kept;
    for (const reaction of played) for (const botId of botIds) reactions.play(botId, reaction);
    setText(next);
    setParts(1);
    setKeystrokes((n) => (next === "" ? 0 : n + 1));
  };
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (isBlank(text)) return;
    // The face takes the message when the service accepts it: see reactionsBetween.
    setParts(onSend(text.trim()));
    memory.current = emptyComposer;
    setText("");
    setKeystrokes(0);
  };
  return (
    <>
      <p className={parts > 1 ? "composer-note fb-text-small support" : "visually-hidden"} role="status">
        {parts > 1 ? t.conversation.split(parts) : ""}
      </p>
      <form className="composer" onSubmit={submit}>
        <label htmlFor={id} className="visually-hidden">
          {t.conversation.placeholder(name)}
        </label>
        <input
          id={id}
          className="fb-text-preview"
          placeholder={t.conversation.placeholder(isolate(name))}
          value={text}
          onChange={(e) => edit(e.target.value)}
          onBlur={() => setKeystrokes(0)}
          onPaste={(e) => {
            if (isLongPaste(e.clipboardData.getData("text"))) for (const botId of botIds) reactions.play(botId, "pastedLong");
          }}
          autoComplete="off"
        />
        <button type="submit" className="send" aria-label={t.conversation.send} disabled={isBlank(text)}>
          <Icon name="arrowUp" />
        </button>
      </form>
    </>
  );
}
