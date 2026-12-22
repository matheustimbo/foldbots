// One conversation: its messages as one scroll, the letters that wait at the end, and the field. A bot's
// own conversation shows it at the top only, and wears its colours. A channel shows who says each line.
import { memo, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type RefObject, type SubmitEvent } from "react";
import { isBlank, type Bot, type BotId, type ChannelId, type CommandId, type BotRequestId, type Message, type MessageId, type RequestSummary, type Timestamp } from "@foldbots/client-contract";
import { composerEdit, emptyComposer, isLongPaste } from "@foldbots/foldies";
import { retryable } from "../core/client.ts";
import { botById, channelById, endedLines, outgoingTexts, shownHistory, type ClientState, type OutgoingText } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar, sameFace } from "./Avatar.tsx";
import { useClient } from "./client-context.ts";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { channelName, directBot } from "./channels.ts";
import { useDraft, type AnswerTo } from "./draft.ts";
import { colorOf } from "./face.ts";
import { Icon } from "./Icon.tsx";
import { BotReactionsContext } from "./reactions.ts";
import { ClosedLetter, EndedLetter, Letter, StoppedLetter, answerTo, onlyQuestion, readOf, type WordsField } from "./Letter.tsx";
import { CLOSED_LETTERS, OPEN_LETTERS, useSteady, type Steady } from "./steady.ts";
import { BotName, Said, calledBy, inFull, isolate, spokenName } from "./text.tsx";
import { clockTime, dayLabel, sameDay, since, useNow } from "./time.ts";
import { activityText, endedText, failedText, refusalText } from "./words.ts";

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
  const logRef = useRef<HTMLDivElement>(null);
  const steady = useSteady(logRef);
  // What is there when the conversation opens is open. What comes later is closed until the owner opens it.
  const [opened, setOpened] = useState<ReadonlySet<BotRequestId>>(() => new Set(requests.map((r) => r.requestId)));
  const [lastOpened, setLastOpened] = useState<BotRequestId | null>(null);
  const { onScroll, toEnd, toLetter, news, toNews } = useLog(logRef, steady, { messages, requests, toSee: (channel?.unread ?? 0) > 0 }, {
    onOlder: () => {
      if (history?.hasOlder && !state.pageRefusals.has(channelId)) client.readOlder(channelId);
    },
    onSeen: (messageId) => client.markRead(channelId, messageId),
    // The one the field's text answers stays: the owner chose it, and it takes that text.
    onCarried: (carried) => setOpened(new Set([...opened].filter((id) => !carried.includes(id) || (draft.to !== "message" && draft.to.requestId === id)))),
  });

  // The field starts on the only request of the conversation, when it takes words. One that comes later does not get it.
  const [alone, setAlone] = useState(() => (requests.length === 1 ? requests[0]?.requestId : undefined));
  if (alone !== undefined && requests.some((r) => r.requestId !== alone)) setAlone(undefined);
  const ended = endedLines(state, channelId);
  const draft = useDraft(channelId, offeredAnswer(state, requests.find((r) => r.requestId === alone)) ?? "message", (requestId) => answeredHere(state, ended, requestId));
  const answers = useRef(new Map<BotRequestId, (text: string) => string | null>());
  const { point } = draft;
  const latestPoint = useRef(point);
  useEffect(() => {
    latestPoint.current = point;
  });
  const words = useMemo(
    (): WordsField => ({
      takes: (requestId, answer) => {
        answers.current.set(requestId, answer);
        return () => answers.current.delete(requestId);
      },
      choose: (to) => {
        latestPoint.current(to);
        field.current?.focus();
      },
    }),
    [],
  );
  const announcement = useAnnouncement(state, history === undefined ? null : messages.at(-1), requests);

  if (channel === undefined) return null;
  const bot = directBot(state, channel);
  const name = bot ? calledBy(bot) : channelName(state, channel);
  const refusal = state.pageRefusals.get(channelId);
  const endedAfter = (messageId: MessageId | null) =>
    ended.get(messageId)?.map((e) => <EndedLetter key={e.request.requestId} ended={e} bot={botById(state, e.request.botId)} state={state} inChannel={bot === undefined} now={now} />);
  const { to } = draft;
  const pointed = to === "message" ? null : to;
  const waits = (requestId: BotRequestId) => requests.some((r) => r.requestId === requestId) && isOpen(state, requestId);
  /** Why the request the text answers takes no answer any more. */
  const gone = pointed === null || waits(pointed.requestId) ? null : whyGone(state, ended, pointed.requestId);
  const post = (text: string) => {
    // The owner's own message brings them to the end.
    toEnd();
    return { parts: client.postMessage(channelId, text).length };
  };

  /** Beside the list, what the owner types with the conversation in focus goes to its field. */
  const typeAnywhere = (e: KeyboardEvent<HTMLElement>) => {
    if (!wide || e.key.length !== 1 || e.key === " " || e.ctrlKey || e.metaKey || e.altKey || e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    field.current?.focus();
  };

  return (
    <section className="conversation" data-talk={bot ? colorOf(bot.look) : "channel"} aria-label={t.conversation.messages(name)} onKeyDown={typeAnywhere} onClickCapture={steady.onClickCapture}>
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
        {/* Over the header and not beside it: it must move nothing, and hide nothing of a request. */}
        <p className={steady.ignored ? "just-moved fb-text-hint-strong" : "visually-hidden"} role="status">
          {steady.ignored && t.conversation.justMoved}
        </p>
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
            const { requestId } = request;
            const asking = botById(state, request.botId);
            if (asking === undefined) return null;
            const letter = { bot: asking, request, inChannel: bot === undefined };
            if (opened.has(requestId)) return <Letter key={requestId} {...letter} state={state} now={now} field={words} opened={requestId === lastOpened} />;
            return (
              <ClosedLetter
                key={requestId}
                {...letter}
                onOpen={() => {
                  setOpened(new Set([...opened, requestId]));
                  setLastOpened(requestId);
                  toLetter(requestId);
                }}
              />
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
        {news !== null && (
          <button type="button" className="news fb-text-hint-strong" onClick={toNews}>
            {t.conversation.news[news]}
            <Icon name="chevronDown" size={16} stroke={2.4} />
          </button>
        )}
        <Composer
          botIds={channel.botIds}
          field={field}
          label={pointed ? t.conversation.answerTo(pointed.question) : t.conversation.placeholder(name)}
          placeholder={pointed ? t.conversation.orInWords : t.conversation.placeholder(isolate(name))}
          draft={draft}
          gone={gone}
          besideRequest={requests.some((r) => isOpen(state, r.requestId))}
          onMessage={post}
          onAnswer={(text, { requestId }) => {
            const answer = answers.current.get(requestId);
            const held = answer === undefined ? t.conversation.answerAgain : answer(text);
            if (held !== null) return { held };
            toEnd();
            return { parts: 1 };
          }}
        />
      </div>
    </section>
  );
}

/** The owner has not answered it, or the service did not take the answer. */
function isOpen(state: ClientState, requestId: BotRequestId): boolean {
  const answer = state.answers.get(requestId);
  return answer === undefined || (answer.status === "failed" && answer.refusal !== "requestEnded" && answer.refusal !== "notFound");
}

/** The request as a place for the owner's words, when it takes them. */
function offeredAnswer(state: ClientState, request: RequestSummary | undefined): AnswerTo | null {
  if (request === undefined || !isOpen(state, request.requestId)) return null;
  const question = onlyQuestion(readOf(state, request.requestId));
  const bot = botById(state, request.botId);
  return question?.ownWords === true && bot !== undefined ? answerTo(bot, question, request.requestId) : null;
}

type EndedLines = ReturnType<typeof endedLines>;
const endedLine = (ended: EndedLines, requestId: BotRequestId) => [...ended.values()].flat().find((e) => e.request.requestId === requestId);

function answeredHere(state: ClientState, ended: EndedLines, requestId: BotRequestId): boolean {
  const resolution = endedLine(ended, requestId)?.resolution;
  return (resolution?.by === "client" && resolution.clientId === state.clientId) || (state.requests.some((r) => r.requestId === requestId) && !isOpen(state, requestId));
}

function whyGone(state: ClientState, ended: EndedLines, requestId: BotRequestId): string {
  const how = endedLine(ended, requestId);
  if (how !== undefined) return endedText(how, state.clientId).head;
  return answeredHere(state, ended, requestId) ? t.ended.here : t.conversation.noLongerWaits;
}

const openLetters = (log: HTMLElement) => [...log.querySelectorAll<HTMLElement>(OPEN_LETTERS)];
const requestIn = (el: HTMLElement) => el.dataset.asks ?? el.dataset.closed ?? "";
/** Every letter shows its answers, or a way to read it again: none is still on its way. */
const answerable = (open: readonly HTMLElement[]) => open.every((el) => el.querySelector(".answers") !== null);
const sizeOf = (log: HTMLElement) => `${log.clientWidth} ${log.clientHeight}`;

/** Where something on screen was: one of its edges, in px from the top of the log. */
interface Place {
  readonly id: string;
  readonly edge: "top" | "bottom";
  readonly at: number;
}

/** What was on screen when the log was last put or scrolled. */
interface Placed {
  /** The open letters on screen. */
  readonly letters: readonly Place[];
  /** Where the foot of each open letter was, on screen or not, in px from the top of the log. */
  readonly feet: ReadonlyMap<string, number>;
  /** The requests of all letters, open and closed. */
  readonly requests: ReadonlySet<string>;
  readonly answerable: boolean;
  /** The first message. */
  readonly row: Place | null;
  readonly size: string;
}
const NOWHERE: Placed = { letters: [], feet: new Map(), requests: new Set(), answerable: true, row: null, size: "" };

/** How far something is from where it was, in px: more than zero is too low. */
const strayed = (log: HTMLElement, el: HTMLElement, { edge, at }: Place) => el.getBoundingClientRect()[edge] - log.getBoundingClientRect().top - at;

/** The column of the log is at the bottom of it. Without the space that kept a letter in its place, it goes back there. */
function release(column: HTMLElement) {
  column.style.marginTop = "";
  column.style.paddingBottom = "";
}

/**
 * Puts a letter back where it was. Where scrolling cannot, because the conversation is shorter than the log or
 * ends there, blank space over the column or under it does.
 */
function hold(log: HTMLElement, column: HTMLElement, el: HTMLElement, place: Place) {
  release(column);
  const over = () => column.getBoundingClientRect().top - log.getBoundingClientRect().top + log.scrollTop;
  const low = strayed(log, el, place);
  if (low > 0 && over() > 0) column.style.marginTop = `${Math.max(0, over() - low)}px`;
  log.scrollTop += strayed(log, el, place);
  const by = strayed(log, el, place);
  if (by < 0) column.style.marginTop = `${over() - by}px`;
  if (by > 0) {
    column.style.paddingBottom = `${parseFloat(getComputedStyle(column).paddingBottom) + by}px`;
    log.scrollTop += by;
  }
}

/** Between a letter the owner opened and the edges of the log, in px. */
const ROOM = 14;

/**
 * Where the owner is in the log. At the end, it follows what arrives, unless an open letter that waits is
 * on screen: its buttons may be under a finger, so it stays exactly where it is whatever is added above or
 * below it, and what arrived out of sight is `news`. When one of those
 * goes, another may take its place, with its answers where the finger is: `onCarried` closes it. Anywhere else, that letter, or the first message on
 * screen, keeps its place. And the newest whole message on screen, in a page the owner can see, is the one
 * they read up to. `toSee`: there are unread messages.
 */
function useLog(
  ref: RefObject<HTMLDivElement | null>,
  steady: Steady,
  { messages, requests, toSee }: { messages: readonly Message[]; requests: readonly RequestSummary[]; toSee: boolean },
  on: { onOlder: () => void; onSeen: (messageId: MessageId) => void; onCarried: (requests: readonly string[]) => void },
) {
  const atEnd = useRef(true);
  /** Where the log was last seen or put. Only a move up from it takes the owner from the end: text that grows does not. */
  const lastTop = useRef(0);
  const place = useRef(NOWHERE);
  /** The newest of each when the end was last on screen. */
  const reached = useRef<{ message: MessageId | undefined; requests: ReadonlySet<BotRequestId> }>({ message: undefined, requests: new Set() });
  const [news, setNews] = useState<"request" | "message" | null>(null);

  /** The letter the owner just opened. It is brought into view until its answers are there. */
  const opening = useRef<BotRequestId | null>(null);

  const rows = (log: HTMLElement) => [...log.querySelectorAll<HTMLElement>("[data-message]")];
  const remember = (log: HTMLElement) => {
    const { top, bottom } = log.getBoundingClientRect();
    const first = rows(log).find((row) => row.getBoundingClientRect().bottom > top);
    const open = openLetters(log);
    const letters: Place[] = [];
    const feet = new Map<string, number>();
    for (const el of open) {
      const box = el.getBoundingClientRect();
      if (box.height === 0) continue;
      // Its answers are at its foot.
      const edge = box.bottom <= bottom + 1 ? "bottom" : "top";
      feet.set(requestIn(el), box.bottom - top);
      if (box.bottom > top && box.top < bottom) letters.push({ id: requestIn(el), edge, at: box[edge] - top });
    }
    place.current = {
      letters,
      feet,
      requests: new Set([...open, ...log.querySelectorAll<HTMLElement>(CLOSED_LETTERS)].map(requestIn)),
      answerable: answerable(open),
      row: first ? { id: first.dataset.message ?? "", edge: "top", at: first.getBoundingClientRect().top - top } : null,
      size: sizeOf(log),
    };
  };
  const isAtEnd = (log: HTMLElement) => log.scrollHeight - log.scrollTop - log.clientHeight <= END_SLACK;
  const sayNews = () => {
    if (!place.current.answerable) return; // whether the end is here is not known yet
    const newest = messages.findLast((m) => m.author.kind === "bot")?.messageId;
    if (atEnd.current) reached.current = { message: newest, requests: new Set(requests.map((r) => r.requestId)) };
    const known = reached.current;
    setNews(requests.some((r) => !known.requests.has(r.requestId)) ? "request" : newest !== known.message ? "message" : null);
  };
  const see = () => {
    const log = ref.current;
    if (log === null || !toSee || document.visibilityState !== "visible") return;
    const end = log.getBoundingClientRect().bottom;
    const seen = rows(log).findLast((row) => row.dataset.writing === undefined && row.getBoundingClientRect().bottom <= end + 1);
    if (seen?.dataset.message !== undefined) on.onSeen(seen.dataset.message as MessageId);
  };

  /** Puts the log where the owner is, after anything in it or around it may have changed its height. */
  const settle = () => {
    const log = ref.current;
    const column = log?.firstElementChild;
    if (log === null || !(column instanceof HTMLElement)) return;
    const was = place.current;
    const open = openLetters(log);
    const wanted = open.find((el) => requestIn(el) === opening.current);
    const still = was.letters.filter((at) => open.some((el) => requestIn(el) === at.id));
    const kept = was.answerable ? still[0] : undefined;
    const letter = open.find((el) => requestIn(el) === kept?.id);
    const arrived = requests.some((r) => !was.requests.has(r.requestId));
    if (wanted !== undefined) {
      const [{ top, bottom }, box] = [log.getBoundingClientRect(), wanted.getBoundingClientRect()];
      if (box.bottom + ROOM > bottom) log.scrollTop += Math.min(box.bottom + ROOM - bottom, box.top - ROOM - top);
      if (answerable([wanted])) opening.current = null;
    } else if (letter !== undefined && kept !== undefined && (!atEnd.current || arrived || was.size === sizeOf(log))) hold(log, column, letter, kept);
    // A log that itself changes size, by a line over the field or a device that turns, keeps its end in view.
    else if (letter !== undefined) log.scrollTop = log.scrollHeight;
    else {
      release(column);
      const row = rows(log).find((el) => el.dataset.message === was.row?.id);
      if (atEnd.current) log.scrollTop = log.scrollHeight;
      else if (row !== undefined && was.row !== null) log.scrollTop += strayed(log, row, was.row);
    }
    if (still.length < was.letters.length) {
      const top = log.getBoundingClientRect().top;
      const carried = open.map(requestIn).filter((id, i) => {
        const foot = was.feet.get(id);
        return foot !== undefined && Math.abs((open[i]?.getBoundingClientRect().bottom ?? 0) - top - foot) >= 1;
      });
      if (carried.length > 0) on.onCarried(carried);
    }
    // A letter still being read grows: its end is not here yet. Until the owner scrolls, the log is at its end.
    if (letter !== undefined || wanted !== undefined || !atEnd.current) atEnd.current = isAtEnd(log) && answerable(open);
    lastTop.current = log.scrollTop;
    remember(log);
    steady.look();
    sayNews();
  };

  // After every render.
  useLayoutEffect(settle);

  const latest = useRef({ see, settle });
  // A keyboard that opens, or a field that grows, takes room from the log and not from its end. A letter
  // grows by itself, when it was read, and so does text, when its font arrives.
  useEffect(() => {
    const log = ref.current;
    if (log === null || typeof ResizeObserver === "undefined") return;
    const sizes = new ResizeObserver(() => latest.current.settle());
    for (const box of [log, ...log.children]) sizes.observe(box);
    return () => sizes.disconnect();
  }, [ref]);

  useEffect(() => {
    latest.current = { see, settle };
  });
  useEffect(() => latest.current.see(), [messages, toSee]);
  useEffect(() => {
    const visible = () => latest.current.see();
    document.addEventListener("visibilitychange", visible);
    return () => document.removeEventListener("visibilitychange", visible);
  }, []);

  return {
    news,
    /** The owner goes to what arrived. */
    toNews: () => {
      const log = ref.current;
      if (log === null) return;
      atEnd.current = true;
      log.scrollTop = log.scrollHeight;
      remember(log);
      steady.look();
      sayNews();
      // The sign they pressed is gone.
      const newest = [...log.querySelectorAll<HTMLElement>(`${CLOSED_LETTERS} button, ${OPEN_LETTERS}`)].at(-1);
      (newest ?? log).focus({ preventScroll: true });
    },
    /** The owner opens this one. */
    toLetter: (requestId: BotRequestId) => {
      opening.current = requestId;
    },
    onScroll: () => {
      const log = ref.current;
      if (log === null) return;
      const by = log.scrollTop - lastTop.current;
      // The browser says it a frame late. When the log itself put it here, nobody scrolled, and what is on screen
      // now may have grown since: `settle` is still to put it right, and must find what was remembered then.
      if (by === 0) {
        see();
        return;
      }
      opening.current = null;
      if (isAtEnd(log)) atEnd.current = true;
      else if (by < 0) atEnd.current = false;
      lastTop.current = log.scrollTop;
      remember(log);
      steady.look(by);
      sayNews();
      see();
      if (log.scrollTop < OLDER_WITHIN && !atEnd.current) on.onOlder();
    },
    toEnd: () => {
      opening.current = null;
      atEnd.current = true;
      place.current = NOWHERE;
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
  botIds: readonly BotId[];
  field: RefObject<HTMLInputElement | null>;
  label: string;
  placeholder: string;
  /** The text, and where it goes. */
  draft: ReturnType<typeof useDraft>;
  /** Why the request that the text answers takes no answer any more, or null. */
  gone: string | null;
  /** A request waits in this conversation. */
  besideRequest: boolean;
  onMessage: (text: string) => Sent;
  onAnswer: (text: string, to: AnswerTo) => Sent;
}

/** The field, and over it where its text goes. What the owner types plays on the bots' faces: the package says what it means. */
function Composer({ botIds, field, label, placeholder, draft, gone, besideRequest, onMessage, onAnswer }: ComposerProps) {
  const reactions = useContext(BotReactionsContext);
  const { text, to } = draft;
  const [note, setNote] = useState("");
  /** The owner tried to send an answer whose request is gone. Only then is a button there that sends it as a message. */
  const [tried, setTried] = useState(false);
  const lost = gone !== null && !isBlank(text);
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
    draft.write(next);
    setNote("");
    setTried(false);
    setKeystrokes((n) => (next === "" ? 0 : n + 1));
  };
  const send = (send_: (text: string) => Sent) => {
    if (isBlank(text)) return;
    // The face takes the message when the service accepts it: see reactionsBetween.
    const sent = send_(text.trim());
    if ("held" in sent) {
      setNote(sent.held);
      return;
    }
    setNote(sent.parts > 1 ? t.conversation.split(sent.parts) : "");
    memory.current = emptyComposer;
    draft.sent();
    setTried(false);
    setKeystrokes(0);
  };
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (to === "message") send(onMessage);
    else if (gone === null) send((said) => onAnswer(said, to));
    else setTried(true);
  };
  return (
    <>
      <p className={note === "" ? "visually-hidden" : "composer-note fb-text-hint"} role="status">
        {note}
      </p>
      {tried && lost && (
        <div className="going-to fb-text-hint">
          <p className="going-to-text wraps" role="status">
            {t.conversation.nothingSent}
          </p>
          <button
            type="button"
            className="link fb-text-hint"
            onClick={() => {
              send(onMessage);
              field.current?.focus();
            }}
          >
            {t.conversation.sendAsMessage}
          </button>
        </div>
      )}
      {(to !== "message" || (besideRequest && draft.settled)) && (
        <div className="going-to fb-text-hint">
          <p id={`${id}-to`} className="going-to-text wraps" role="status">
            {to === "message" ? (
              t.conversation.notAnAnswer
            ) : (
              <>
                <span>
                  {t.conversation.answering(to.bot)} <Said className="going-to-question">{to.question}</Said>
                </span>
                {gone !== null && <span className="danger">{lost ? t.conversation.answerGone(gone) : `${gone}.`}</span>}
              </>
            )}
          </p>
          {to !== "message" && (
            <button
              type="button"
              className="link fb-text-hint"
              onClick={() => {
                draft.point("message");
                field.current?.focus();
              }}
            >
              {t.conversation.writeMessage}
            </button>
          )}
        </div>
      )}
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
          aria-describedby={`${id}-to`}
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
