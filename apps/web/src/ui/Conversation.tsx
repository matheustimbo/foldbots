// One conversation: its messages as one scroll, the letters that wait at the end, and the field. A bot's
// own conversation shows it at the top only, and wears its colours. A channel shows who says each line.
import { memo, useContext, useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type RefObject, type SubmitEvent } from "react";
import { isBlank, type Bot, type BotId, type ChannelId, type CommandId, type Message, type MessageId, type RequestSummary, type Timestamp } from "@foldbots/client-contract";
import { composerEdit, emptyComposer, isLongPaste } from "@foldbots/foldies";
import { retryable } from "../core/client.ts";
import { botById, channelById, endedLines, outgoingTexts, shownHistory, type ClientState, type OutgoingText } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar, sameFace } from "./Avatar.tsx";
import { useClient } from "./client-context.ts";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { channelName, directBot } from "./channels.ts";
import { colorOf } from "./face.ts";
import { Icon } from "./Icon.tsx";
import { BotReactionsContext } from "./reactions.ts";
import { EndedLetter, Letter, StoppedLetter, onlyQuestion, readOf, type TakesWords } from "./Letter.tsx";
import { MemoryContext } from "./memory.ts";
import { BotName, Said, calledBy, inFull, isolate, spokenName } from "./text.tsx";
import { clockTime, dayLabel, sameDay, since, useNow } from "./time.ts";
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

export interface ConversationProps {
  state: ClientState;
  channelId: ChannelId;
  /** The list is beside it. */
  wide: boolean;
  onBack: () => void;
}

export function Conversation({ state, channelId, wide, onBack }: ConversationProps) {
  const client = useClient();
  const now = useNow();
  const channel = channelById(state, channelId);
  const titleRef = useRef<HTMLElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const words = useRef<TakesWords>(null);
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
  const { ref: logRef, onScroll, toEnd } = useLog(messages, (channel?.unread ?? 0) > 0, {
    onOlder: () => {
      if (history?.hasOlder && !state.pageRefusals.has(channelId)) client.readOlder(channelId);
    },
    onSeen: (messageId) => client.markRead(channelId, messageId),
  });
  const announcement = useAnnouncement(state, history === undefined ? null : messages.at(-1), requests);

  if (channel === undefined) return null;
  const bot = directBot(state, channel);
  const name = bot ? calledBy(bot) : channelName(state, channel);
  const refusal = state.pageRefusals.get(channelId);
  const ended = endedLines(state, channelId);
  const endedAfter = (messageId: MessageId | null) =>
    ended.get(messageId)?.map((e) => <EndedLetter key={e.request.requestId} ended={e} bot={botById(state, e.request.botId)} state={state} inChannel={bot === undefined} now={now} />);
  const inWords = requests.findLast((r) => takesWords(state, r));
  const question = inWords && onlyQuestion(readOf(state, inWords.requestId));

  /** Beside the list, what the owner types with the conversation in focus goes to its field. */
  const typeAnywhere = (e: KeyboardEvent<HTMLElement>) => {
    if (!wide || e.key.length !== 1 || e.key === " " || e.ctrlKey || e.metaKey || e.altKey || e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    field.current?.focus();
  };

  return (
    <section className="conversation" data-talk={bot ? colorOf(bot.look) : "channel"} aria-label={t.conversation.messages(name)} onKeyDown={typeAnywhere}>
      <header className="conversation-header">
        {!wide && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={t.conversation.back}>
            <Icon name="arrowLeft" size={23} />
          </button>
        )}
        <span className="conversation-face">{bot ? <Avatar bot={bot} size={40} /> : <ChannelFaces state={state} channel={channel} />}</span>
        <span className="conversation-title">
          {bot ? (
            <BotName bot={bot} as="h1" ref={titleRef} tabIndex={-1} className="fb-text-title ellipsis" beside="fb-text-hint" />
          ) : (
            <Said as="h1" ref={titleRef} tabIndex={-1} className="fb-text-title ellipsis">
              {name}
            </Said>
          )}
          {bot ? <Situation bot={bot} waitsSince={requests[0]?.openedAt} now={now} /> : <span className="situation fb-text-situation">{t.channel.members(channel.botIds.length)}</span>}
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
        <div className="column">
          {refusal !== undefined ? (
            <div className="log-note">
              <p className="fb-text-hint danger" role="status">
                {t.conversation.notRead(refusalText(refusal))}
              </p>
              <button type="button" className="link fb-text-hint" onClick={() => client.readOlder(channelId)}>
                {t.conversation.retry}
              </button>
            </div>
          ) : history === undefined ? (
            <p className="log-note fb-text-hint" role="status">
              {t.conversation.loading}
            </p>
          ) : (
            history.hasOlder && (
              <div className="log-note">
                <button type="button" className="link fb-text-hint" onClick={() => client.readOlder(channelId)}>
                  {t.conversation.older}
                </button>
              </div>
            )
          )}
          {history !== undefined && messages.length + requests.length + outgoing.length + ended.size === 0 && <p className="log-note fb-text-hint">{t.conversation.empty}</p>}
          {endedAfter(null)}
          {messages.map((message, i) => {
            const previous = messages[i - 1];
            return (
              <div key={message.messageId} className="log-row" data-message={message.messageId} data-writing={message.state === "writing" ? "" : undefined}>
                {(previous === undefined || !sameDay(previous.sentAt, message.sentAt)) && (
                  <p className="day-divider fb-text-note" role="separator">
                    <span>{dayLabel(message.sentAt)}</span>
                  </p>
                )}
                <MessageItem writer={writerOf(state, message)} message={message} inChannel={bot === undefined} own={bot?.botId} />
                {endedAfter(message.messageId)}
              </div>
            );
          })}
          {outgoing.map((o) => (
            <OutgoingMessage key={o.id} outgoing={o} onRetry={(id) => client.retry(id)} onDismiss={(id) => client.dismiss(id)} />
          ))}
          {bot?.activity === "error" && requests.length === 0 && history !== undefined && <StoppedLetter bot={bot} />}
          {requests.map((request) => {
            const asking = botById(state, request.botId);
            return (
              asking && (
                <Letter
                  key={request.requestId}
                  bot={asking}
                  request={request}
                  state={state}
                  inChannel={bot === undefined}
                  now={now}
                  {...(request === inWords ? { words } : {})}
                />
              )
            );
          })}
        </div>
      </div>

      <div className="writing">
        {state.spaceFull === true && (
          <p className="composer-note fb-text-hint" role="status">
            {t.app.spaceFull}
          </p>
        )}
        <Composer
          channelId={channelId}
          botIds={channel.botIds}
          field={field}
          label={question ? t.conversation.answerTo(inFull(question.prompt)) : t.conversation.placeholder(name)}
          placeholder={question ? t.conversation.orInWords : t.conversation.placeholder(isolate(name))}
          onSend={(text) => {
            // The owner's own message brings them to the end.
            toEnd();
            if (question === undefined) return { parts: client.postMessage(channelId, text).length };
            const held = words.current?.answer(text) ?? null;
            return held === null ? { parts: 1 } : { held };
          }}
        />
      </div>
    </section>
  );
}

/** The request waits for an answer that the owner may write in their own words. */
function takesWords(state: ClientState, { requestId }: RequestSummary): boolean {
  const answer = state.answers.get(requestId);
  return (answer === undefined || answer.status === "failed") && onlyQuestion(readOf(state, requestId))?.ownWords === true;
}

/**
 * Where the owner is in the log. At the end, it follows what arrives. Anywhere else, the first
 * message on screen keeps its place whatever is added above or below it. And the newest whole
 * message on screen, in a page the owner can see, is the one they read up to. `toSee`: there are
 * unread messages.
 */
function useLog(messages: readonly Message[], toSee: boolean, on: { onOlder: () => void; onSeen: (messageId: MessageId) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  /** Where the log was last seen or put. Only a move up from it takes the owner from the end: text that grows does not. */
  const lastTop = useRef(0);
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
    lastTop.current = log.scrollTop;
    remember(log);
  });

  // A keyboard that opens, or a field that grows, takes room from the log and not from its end. So does
  // text that grows by itself, as when its font arrives.
  useEffect(() => {
    const log = ref.current;
    if (log === null || typeof ResizeObserver === "undefined") return;
    const sizes = new ResizeObserver(() => {
      if (atEnd.current) log.scrollTop = log.scrollHeight;
      lastTop.current = log.scrollTop;
    });
    for (const box of [log, ...log.children]) sizes.observe(box);
    return () => sizes.disconnect();
  }, []);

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
      if (log.scrollHeight - log.scrollTop - log.clientHeight <= END_SLACK) atEnd.current = true;
      else if (log.scrollTop < lastTop.current) atEnd.current = false;
      lastTop.current = log.scrollTop;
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
  const said = t.conversation.said(writer.kind === "bot" ? spokenName(writer.bot) : writer.label, text);
  return message.state === "failed" ? `${said} ${failedText(message)}` : said;
}

function askedAloud(state: ClientState, request: RequestSummary): string {
  const bot = botById(state, request.botId);
  const name = bot ? spokenName(bot) : t.conversation.unknownBot;
  return `${t.request.from} ${name}. ${t.conversation.said(t.request.says(bot?.name ?? name), inFull(request.summary))}`;
}

/** What the bot does now, or since when it waits for the owner. */
function Situation({ bot, waitsSince, now }: { bot: Bot; waitsSince: Timestamp | undefined; now: Date }) {
  const stopped = bot.activity === "error";
  return (
    <span className={`situation fb-text-situation ${stopped ? "danger" : ""}`}>{!stopped && waitsSince !== undefined ? since(waitsSince, now) : activityText(bot.activity)}</span>
  );
}

/** Two writers draw the same: the owner, the same label, or the same bot as it shows. */
function sameWriter(a: Writer, b: Writer): boolean {
  if (a.kind === "bot" && b.kind === "bot") return sameFace(a.bot, b.bot) && a.bot.job === b.bot.job;
  if (a.kind === "other" && b.kind === "other") return a.label === b.label;
  return a.kind === b.kind;
}

/** A piece of text replaces only its own message, so the rest of the log skips rendering. */
const MessageItem = memo(MessageView, (a, b) => a.message === b.message && a.inChannel === b.inChannel && a.own === b.own && sameWriter(a.writer, b.writer));

interface MessageProps {
  writer: Writer;
  message: Message;
  inChannel: boolean;
  /** The bot whose conversation it is. */
  own: BotId | undefined;
}

function MessageView({ writer, message, inChannel, own }: MessageProps) {
  const attachments = message.attachments.length > 0 && <p className="attachments fb-text-note">{t.conversation.attachments(message.attachments.length)}</p>;
  if (writer.kind === "owner") {
    return (
      <div className="message message-owner">
        <Said as="p" className="balloon balloon-own fb-text-body message-text">
          {message.text}
        </Said>
        {attachments}
      </div>
    );
  }
  const time = (
    <time className="fb-text-clock" dateTime={message.sentAt}>
      {clockTime(message.sentAt)}
    </time>
  );
  // In a bot's own conversation its name is at the top; a screen reader still hears who speaks. Anyone else is named.
  const headed = writer.kind === "other" || writer.bot.botId !== own;
  return (
    <article className={`message message-bot ${inChannel ? "message-in-channel" : ""}`} data-bot={inChannel && writer.kind === "bot" ? colorOf(writer.bot.look) : undefined}>
      {inChannel &&
        (writer.kind === "bot" ? (
          <Avatar bot={writer.bot} size={36} still />
        ) : (
          <span className="author-unknown fb-text-strong" aria-hidden="true">
            ?
          </span>
        ))}
      <div className="message-content">
        <header className={headed ? "message-head" : "visually-hidden"}>
          {writer.kind === "bot" ? <BotName bot={writer.bot} className="speaker fb-text-strong" beside="fb-text-situation" /> : <span className="speaker fb-text-strong">{writer.label}</span>}
          {headed && time}
        </header>
        <div className="balloon">
          {message.text === "" && message.state === "writing" ? (
            <p className="dots">
              <i />
              <i />
              <i />
              <span className="visually-hidden">{t.conversation.writing}</span>
            </p>
          ) : (
            <p className="balloon-text">
              <Said className="fb-text-body message-text">{message.text}</Said>
              {!headed && "\u2002"}
              {!headed && time}
            </p>
          )}
          {message.state === "failed" && <p className="message-stopped fb-text-note danger">{failedText(message)}</p>}
          {attachments}
        </div>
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
      <Said as="p" className="balloon balloon-own fb-text-body message-text">
        {outgoing.text}
      </Said>
      {outgoing.status === "sending" && <span className="message-status fb-text-note">{t.conversation.sending}</span>}
      {outgoing.status === "failed" && (
        <div className="message-failed-actions">
          <p className="fb-text-note danger" role="status">
            {t.conversation.notSent(refusalText(outgoing.refusal))}
          </p>
          {retryable(outgoing.refusal) && (
            <button type="button" className="link fb-text-note" onClick={() => onRetry(outgoing.id)}>
              {t.conversation.retry}
            </button>
          )}
          <button type="button" className="link fb-text-note" onClick={() => onDismiss(outgoing.id)}>
            {t.conversation.dismiss}
          </button>
        </div>
      )}
    </div>
  );
}

/** What became of the text: how many messages it went as, or why it stays in the field. */
type Sent = { readonly parts: number } | { readonly held: string };

interface ComposerProps {
  channelId: ChannelId;
  botIds: readonly BotId[];
  field: RefObject<HTMLInputElement | null>;
  label: string;
  placeholder: string;
  onSend: (text: string) => Sent;
}

/** The field. What the owner types plays on the bots' faces: the package says what it means. */
function Composer({ channelId, botIds, field, label, placeholder, onSend }: ComposerProps) {
  const reactions = useContext(BotReactionsContext);
  // A text not sent yet waits here for the owner to come back to this conversation.
  const { drafts } = useContext(MemoryContext);
  const [text, setText] = useState(() => drafts.get(channelId) ?? "");
  const [note, setNote] = useState("");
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
    drafts.set(channelId, next);
    setNote("");
    setKeystrokes((n) => (next === "" ? 0 : n + 1));
  };
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (isBlank(text)) return;
    // The face takes the message when the service accepts it: see reactionsBetween.
    const sent = onSend(text.trim());
    if ("held" in sent) {
      setNote(sent.held);
      return;
    }
    setNote(sent.parts > 1 ? t.conversation.split(sent.parts) : "");
    memory.current = emptyComposer;
    setText("");
    drafts.delete(channelId);
    setKeystrokes(0);
  };
  return (
    <>
      <p className={note === "" ? "visually-hidden" : "composer-note fb-text-hint"} role="status">
        {note}
      </p>
      <form className="composer" onSubmit={submit}>
        <label htmlFor={id} className="visually-hidden">
          {label}
        </label>
        <input
          id={id}
          ref={field}
          className="fb-text-body"
          placeholder={placeholder}
          value={text}
          onChange={(e) => edit(e.target.value)}
          onBlur={() => setKeystrokes(0)}
          onPaste={(e) => {
            if (isLongPaste(e.clipboardData.getData("text"))) for (const botId of botIds) reactions.play(botId, "pastedLong");
          }}
          autoComplete="off"
          enterKeyHint="send"
        />
        <button type="submit" className="send" aria-label={t.conversation.send} disabled={isBlank(text)}>
          <Icon name="arrowUp" size={21} stroke={2.1} />
        </button>
      </form>
    </>
  );
}
