// One conversation: its messages as one scroll, the letters that wait at the end, and the field. A bot's
// own conversation shows it at the top only, and wears its colours. A channel shows who says each line.
import { memo, useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject, type SubmitEvent } from "react";
import { isBlank, type Bot, type BotId, type ChannelId, type CommandId, type BotRequestId, type Message, type MessageId, type RequestSummary, type Timestamp } from "@foldbots/client-contract";
import { composerEdit, emptyComposer, isLongPaste } from "@foldbots/foldies";
import { canMakeBots } from "../core/bots.ts";
import { canMakeChannels } from "../core/channels.ts";
import { retryable } from "../core/client.ts";
import { SILENT_MS, hasEditPage, isWithoutFolder, mayMove, mayPause, removedIn, silentSince } from "../core/edit-bot.ts";
import { spokenWords } from "./marks.ts";
import { botById, endedLines, outgoingTexts, shownHistory, type ClientState, type OutgoingText } from "../core/model.ts";
import { isChanging } from "../core/update.ts";
import { t } from "../i18n/index.ts";
import { Avatar, sameFace } from "./Avatar.tsx";
import { BotAtWork, showsAtWork } from "./BotAtWork.tsx";
import { MessageText, shownText } from "./BotText.tsx";
import { useClient } from "./client-context.ts";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { Held, NoFolder, Silent } from "./BotStands.tsx";
import { ChannelArrived } from "./ChannelPage.tsx";
import { channelName, directBot, talkIn, writerIn } from "./channels.ts";
import { Confirm } from "./Confirm.tsx";
import { useDraft, type AnswerTo } from "./draft.ts";
import { useEdgeBack } from "./edge-back.ts";
import { colorOf } from "./face.ts";
import { Arrived } from "./FirstBot.tsx";
import { Icon } from "./Icon.tsx";
import { BotReactionsContext } from "./reactions.ts";
import { ClosedLetter, EndedLetter, Letter, StoppedLetter, answerTo, onlyQuestion, readOf, type WordsField } from "./Letter.tsx";
import { CLOSED_LETTERS, OPEN_LETTERS, useLock } from "./lock.ts";
import { MemoryContext } from "./memory.ts";
import { animateComposerHeight, animateOutgoing, carryFace, clearFlight, closeSnapshot, currentFlightRect, foldReceipt, motion, reveal } from "./motion.ts";
import { Panel } from "./Panel.tsx";
import { scrollTo, scrolledByOwner, scrolledPerhapsByOwner } from "./scroll.ts";
import { BotName, Said, calledBy, inFull, isolate, spokenName } from "./text.tsx";
import { clockTime, dayLabel, onDay, sameDay, since, useNow, useOnceAfter } from "./time.ts";
import { useToast } from "./toast.ts";
import { endedText, failedText, notSentText, refusalText, situationText } from "./words.ts";

/** What is new is read out after this long with nothing newer, so a burst is read once, at its end. */
export const ANNOUNCE_QUIET_MS = 1000;
/** The most of one message read out, in characters. All of it is in the log. */
const ANNOUNCE_MAX = 500;

/** The owner stops typing, for the bot's faces, after this long with no keystroke. */
export const TYPING_QUIET_MS = 3000;

/** The owner is at the end of the log when this close to it, in px. */
const END_SLACK = 32;
/** Show the jump-to-end circle past this distance from the end, in px. */
const JUMP_AFTER = 75;
/** Scrolling this close to the start of the log reads the page before it, in px. */
const OLDER_WITHIN = 200;

/** Who wrote a message, as the owner may trust it. */
type Writer = { kind: "owner" } | { kind: "bot"; bot: Bot } | { kind: "other"; label: string };

function writerOf(state: ClientState, { author }: Message): Writer {
  switch (author.kind) {
    case "person":
      return author.personId === state.owner ? { kind: "owner" } : { kind: "other", label: t.conversation.otherPerson };
    case "bot": {
      const bot = writerIn(state, author.botId);
      return bot ? { kind: "bot", bot } : { kind: "other", label: t.conversation.unknownBot };
    }
    // This build shows no routine yet, so it does not name one either.
    case "routine":
    case "$unknown":
      return { kind: "other", label: t.conversation.unknownAuthor };
  }
}

export interface ConversationProps {
  state: ClientState;
  channelId: ChannelId;
  /** The list is beside it. */
  wide: boolean;
  /** The third column shows the profile beside it. */
  three?: boolean;
  onBack: () => void;
  onPreviewHome: (visible: boolean) => void;
  /** Opens another channel from the profile overlay. */
  onOpen?: (channelId: ChannelId) => void;
  /** Opens Appearance from the profile overlay. */
  onLook?: () => void;
  /** What the app has to say of the connection, when nothing else on screen says it. */
  notice?: ReactNode;
  /** What another device did, under the header. */
  strip?: ReactNode;
  /** The page that edits its bot opens. `folder`: on its folder. Absent where nothing does. */
  onEdit?: (bot: Bot, folder: boolean) => void;
  /** The owner comes back from that page. */
  edited?: boolean;
}

export function Conversation({ state, channelId, wide, three = false, onBack, onPreviewHome, onOpen, onLook, notice, strip, onEdit, edited = false }: ConversationProps) {
  const client = useClient();
  const say = useToast();
  const now = useNow();
  const channel = talkIn(state, channelId);
  const rootRef = useRef<HTMLElement>(null);
  const titleRef = useRef<HTMLElement>(null);
  const pencil = useRef<HTMLButtonElement>(null);
  const [arrivedFrom] = useState(edited);
  const [profileOpen, setProfileOpen] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const composerBox = useRef<HTMLFormElement>(null);
  const sendIcon = useRef<HTMLButtonElement>(null);
  // Opening a conversation moves focus to its title, so keyboard and screen reader users land in it.
  useEffect(() => {
    (arrivedFrom ? (pencil.current ?? titleRef.current) : titleRef.current)?.focus({ preventScroll: true });
  }, [arrivedFrom]);
  useEffect(() => client.show(channelId), [client, channelId]);
  if (three && profileOpen) setProfileOpen(false);

  const history = shownHistory(state, channelId);
  const messages = history?.messages ?? [];
  // Requests stay at the end, with the owner's answer, until the service says they ended.
  const requests = state.requests.filter((r) => r.channelId === channelId);
  const outgoing = outgoingTexts(state, channelId);
  const logRef = useRef<HTMLDivElement>(null);
  const { look, onClickCapture, tell, refused } = useLock(logRef);
  const notTaken = useCallback(() => tell("notTaken"), [tell]);
  // What is there when the conversation opens is open. What comes later is closed until the owner opens it.
  const [opened, setOpened] = useState<ReadonlySet<BotRequestId>>(() => new Set(requests.map((r) => r.requestId)));
  const [lastOpened, setLastOpened] = useState<BotRequestId | null>(null);
  const { onScroll, toEnd, toLetter, makeRoom, news, toNews, farFromEnd } = useLog(logRef, look, { messages, requests, toSee: (channel?.unread ?? 0) > 0 && !profileOpen }, {
    onOlder: () => {
      if (history?.hasOlder && !state.pageRefusals.has(channelId)) client.readOlder(channelId);
    },
    onSeen: (messageId) => client.markRead(channelId, messageId),
  });

  // The field starts on the only request of the conversation, when it takes words. One that comes later does not get it.
  const [alone, setAlone] = useState(() => (requests.length === 1 ? requests[0]?.requestId : undefined));
  if (alone !== undefined && requests.some((r) => r.requestId !== alone)) setAlone(undefined);
  const ended = endedLines(state, channelId);
  const draft = useDraft(channelId, offeredAnswer(state, requests.find((r) => r.requestId === alone)) ?? "message", (requestId) => answeredHere(state, ended, requestId));
  const answers = useRef(new Map<BotRequestId, (text: string) => string | null>());
  const choose = (to: AnswerTo) => {
    makeRoom();
    draft.point(to);
  };
  const latestChoose = useRef(choose);
  useEffect(() => {
    latestChoose.current = choose;
  });
  const words = useMemo(
    (): WordsField => ({
      takes: (requestId, answer) => {
        answers.current.set(requestId, answer);
        return () => answers.current.delete(requestId);
      },
      choose: (to) => {
        latestChoose.current(to);
        field.current?.focus();
      },
    }),
    [],
  );
  const { arrived } = useContext(MemoryContext);
  const own = channel && directBot(state, channel);
  const isSilent = useOnceAfter(own === undefined ? null : silentSince(state, own, channelId), SILENT_MS, client.serviceNow);
  // The text that a bot with too many waiting did not take goes back to the field: there is nothing to do about it here.
  const back = own === undefined || removedIn(state, channelId) !== undefined ? undefined : outgoing.find((o) => o.status === "failed" && o.refusal === "waitingFull");
  const takeBack = useRef<(id: CommandId) => void>(() => {});
  useLayoutEffect(() => {
    takeBack.current = (id) => {
      const text = client.takeBack(id);
      if (text === "") return;
      draft.write(isBlank(draft.text) ? text : `${text} ${draft.text}`);
      // Over the field it says why, when the owner can do something about it.
      say(own === undefined || heldBack(state, own, channelId) === null ? t.held.tooMany : t.held.notSent);
    };
  });
  const backId = back?.id;
  useLayoutEffect(() => {
    if (backId !== undefined) takeBack.current(backId);
  }, [backId]);
  const announcement = useAnnouncement(state, history === undefined ? null : messages.at(-1), requests);

  useEdgeBack(rootRef, !wide && channel !== undefined, profileOpen, onPreviewHome, () => {
    if (!profileOpen) { onBack(); return; }
    setProfileOpen(false);
    requestAnimationFrame(() => titleRef.current?.focus({ preventScroll: true }));
  });
  if (channel === undefined) return null;
  const bot = directBot(state, channel);
  const name = bot ? calledBy(bot) : channelName(state, channel);
  const removed = removedIn(state, channelId);
  const noFolder = bot !== undefined && isWithoutFolder(bot);
  const held = bot === undefined || removed !== undefined ? null : heldBack(state, bot, channelId);
  const refusal = state.pageRefusals.get(channelId);
  const endedAfter = (messageId: MessageId | null) =>
    ended.get(messageId)?.map((e) => <EndedLetter key={e.request.requestId} ended={e} bot={botById(state, e.request.botId)} state={state} inChannel={bot === undefined} now={now} />);
  /** The first bot of all: the owner has still to see how it goes. */
  const first = canMakeBots(state) && state.bots.length === 1 && state.bots[0] === bot && (state.removedBots ?? []).length === 0;
  const nothingYet = history !== undefined && messages.length + requests.length + outgoing.length + ended.size === 0;
  const { to } = draft;
  const pointed = to === "message" ? null : to;
  const waits = (requestId: BotRequestId) => requests.some((r) => r.requestId === requestId) && isOpen(state, requestId);
  /** Why the text cannot answer what it was written for. */
  const gone = pointed === null ? null : waits(pointed.requestId) ? (changed(state, requests, pointed) ? t.conversation.questionChanged : null) : whyGone(state, ended, pointed.requestId);
  const post = (text: string): Sent => {
    if (isChanging(client.getState())) {
      say(t.update.cannotSend);
      return { held: "" };
    }
    if (held?.full === true) {
      say(t.held.notSent);
      return { held: "" };
    }
    // The owner's own message brings them to the end.
    const previousTop = logRef.current?.querySelector<HTMLElement>(".column > :last-child")?.getBoundingClientRect().top ?? null;
    toEnd();
    const parts = client.postMessage(channelId, text).length;
    if (noFolder && parts > 0) say(t.noFolder.waits);
    if (parts > 0) {
      requestAnimationFrame(() => {
        const bubble = logRef.current?.querySelector<HTMLElement>(".column > .message-owner:last-of-type .balloon-own") ?? null;
        animateOutgoing(bubble, composerBox.current, logRef.current, previousTop, sendIcon.current?.querySelector("svg") ?? null);
      });
    }
    return { parts };
  };

  const openProfile = () => {
    if (three || profileOpen) return;
    const from = currentFlightRect() ?? rootRef.current?.querySelector<HTMLElement>(".conversation-face")?.getBoundingClientRect() ?? null;
    clearFlight();
    field.current?.blur();
    setProfileOpen(true);
    requestAnimationFrame(() => {
      const over = rootRef.current?.querySelector<HTMLElement>(".profile-over");
      const target = over?.querySelector<HTMLElement>("[data-profile-face]") ?? null;
      const head = rootRef.current?.querySelector<HTMLElement>(".conversation-face") ?? null;
      if (over !== null && over !== undefined) {
        carryFace(rootRef.current, from, target, [target, head], 355);
        motion(over, [{ opacity: 0 }, { opacity: 1 }], 175);
        reveal(over.querySelector(".profile-role"), 8, 75);
        reveal(over.querySelector(".profile-name"), 8, 95);
        over.querySelectorAll(".box").forEach((el, i) => reveal(el, 13, 90 + i * 50));
      }
    });
  };

  const closeProfile = () => {
    if (!profileOpen) return;
    const over = rootRef.current?.querySelector<HTMLElement>(".profile-over") ?? null;
    const fromEl = over?.querySelector<HTMLElement>("[data-profile-face]") ?? null;
    const toEl = rootRef.current?.querySelector<HTMLElement>(".conversation-face") ?? null;
    const from = currentFlightRect() ?? fromEl?.getBoundingClientRect() ?? null;
    clearFlight();
    if (fromEl !== null) fromEl.style.visibility = "hidden";
    closeSnapshot(rootRef.current, over, false);
    if (fromEl !== null) fromEl.style.visibility = "";
    setProfileOpen(false);
    requestAnimationFrame(() => {
      carryFace(rootRef.current, from, toEl, [toEl], 310);
      titleRef.current?.focus({ preventScroll: true });
    });
  };

  /** Beside the list, what the owner types with the conversation in focus goes to its field. */
  const typeAnywhere = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Escape" && profileOpen) {
      e.preventDefault();
      e.stopPropagation();
      closeProfile();
      return;
    }
    if (profileOpen || !wide || e.key.length !== 1 || e.key === " " || e.ctrlKey || e.metaKey || e.altKey || e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    field.current?.focus();
  };

  const identityContent = (
    <>
      <span className="conversation-face" data-head-face={bot?.botId}>
        {bot ? <Avatar bot={bot} size={43} /> : <ChannelFaces state={state} channel={channel} />}
      </span>
      <span className="glass tag">
        {bot ? (
          <BotName bot={bot} as="h1" ref={titleRef} tabIndex={-1} className="fb-text-tag ellipsis" beside="fb-text-aside" />
        ) : (
          <Said as="h1" ref={titleRef} tabIndex={-1} className="fb-text-tag ellipsis">
            {name}
          </Said>
        )}
        {!three && <Icon name="chevronRight" size={12} stroke={2.1} />}
      </span>
    </>
  );

  return (
    <section
      ref={rootRef}
      className="conversation"
      data-talk={bot ? colorOf(bot.look) : "channel"}
      aria-label={t.conversation.messages(name)}
      onKeyDown={typeAnywhere}
      onClickCapture={onClickCapture}
    >
      <div className="conversation-body" inert={profileOpen || undefined}>
        <header className="conversation-header top">
          {!wide ? (
            <button type="button" className="round glass" onClick={onBack} aria-label={t.conversation.back}>
              <Icon name="chevronLeft" size={21} stroke={1.9} />
            </button>
          ) : (
            <span className="space" />
          )}
          {three ? (
            <div className="identity">{identityContent}</div>
          ) : (
            <button
              type="button"
              className="identity"
              aria-label={t.bot.details(bot ? spokenName(bot) : name)}
              onClick={openProfile}
            >
              {identityContent}
            </button>
          )}
          {bot !== undefined && removed === undefined && onEdit !== undefined && hasEditPage(state, bot) ? (
            <button ref={pencil} type="button" className="round glass edit-this" aria-label={t.editBot.open(spokenName(bot))} onClick={() => onEdit(bot, false)}>
              <Icon name="pencil" size={19} stroke={1.8} />
            </button>
          ) : (
            <span className="space" />
          )}
          {/* Accessible state summary for screen readers and status observers; visually state lives on the face. */}
          {removed ? (
            <span className="situation visually-hidden">{t.removedBot.on(onDay(removed.removedAt, now))}</span>
          ) : bot ? (
            <Situation bot={bot} waitsSince={requests[0]?.openedAt} now={now} />
          ) : (
            <span className="situation visually-hidden">{t.channel.members(channel.botIds.length)}</span>
          )}
          {/* Over the header and not beside it: it must move nothing, and hide nothing of a request. */}
          <p className={refused === null ? "visually-hidden" : "refused-press fb-text-hint-strong"} role="status">
            {refused !== null && t.refused[refused]}
          </p>
        </header>

        {/* Read out once per message, when it is finished; the log itself is silent. */}
        <p className="visually-hidden" aria-live="polite">
          {announcement.text}
        </p>
        <div className="conversation-notices">
          {notice}
          {strip}
        </div>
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
            {nothingYet &&
              (bot !== undefined && removed === undefined && canMakeBots(state) ? (
                <Arrived
                  bot={bot}
                  first={first}
                  folder={arrived.get(bot.botId) ?? null}
                  text={draft.text}
                  onTake={(request) => {
                    draft.write(request);
                    field.current?.focus();
                  }}
                />
              ) : bot === undefined && channel.name !== null && channel.botIds.length > 0 && canMakeChannels(state) ? (
                <ChannelArrived state={state} channel={channel} />
              ) : (
                <p className="log-note fb-text-hint">{t.conversation.empty}</p>
              ))}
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
            {/* In the conversation, over what the owner may press: there it takes no room from the log. */}
            {state.spaceFull === true && (
              <p className="composer-note fb-text-hint" role="status">
                {t.app.spaceFull}
              </p>
            )}
            {outgoing.map((o) => (
              <OutgoingMessage key={o.id} outgoing={o} onRetry={removed === undefined ? (id) => client.retry(id) : null} onDismiss={(id) => client.dismiss(id)} />
            ))}
            {bot !== undefined && removed === undefined && history !== undefined && !nothingYet && showsAtWork(state, bot, messages) && <BotAtWork bot={bot} messages={messages} now={now} />}
            {first && !isSilent && history?.hasOlder === false && isFirstRequest(state, messages, outgoing) && <p className="can-leave fb-text-hint">{t.newBot.arrived.canLeave}</p>}
            {noFolder && history !== undefined && <NoFolder bot={bot} path={state.settings.get(bot.botId)?.settings?.folder ?? null} onChoose={onEdit !== undefined && mayMove(state, bot) ? () => onEdit(bot, true) : null} />}
            {bot?.activity === "error" && !noFolder && requests.length === 0 && history !== undefined && <StoppedLetter bot={bot} />}
            {isSilent && bot !== undefined && <Silent bot={bot} />}
            {requests.map((request) => {
              const { requestId } = request;
              const asking = botById(state, request.botId);
              if (asking === undefined) return null;
              const letter = { bot: asking, request, inChannel: bot === undefined };
              if (opened.has(requestId)) {
                return (
                  <Letter
                    key={requestId}
                    {...letter}
                    state={state}
                    now={now}
                    field={words}
                    opened={requestId === lastOpened}
                    onNotTaken={notTaken}
                    onWillAnswer={(card) => foldReceipt(rootRef.current, card, logRef.current)}
                  />
                );
              }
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

        <div className="writing bottom">
          {farFromEnd && news === null && (
            <button
              type="button"
              className="round glass to-end"
              aria-label={t.conversation.toEnd}
              onClick={() => {
                toEnd();
                if (logRef.current !== null) scrollTo(logRef.current, logRef.current.scrollHeight);
                logRef.current?.focus({ preventScroll: true });
              }}
            >
              <Icon name="chevronDown" size={19} stroke={2} />
            </button>
          )}
          {news !== null && (
            <button type="button" className="news fb-text-hint-strong" onClick={toNews}>
              {t.conversation.news[news]}
              <Icon name="chevronDown" size={16} stroke={2.4} />
            </button>
          )}
          {held !== null && bot !== undefined && <Held says={held.says} paused={held.paused} onResume={() => client.setPaused(bot.botId, false)} />}
          {removed !== undefined && bot !== undefined ? (
            <div className="removed-end fb-text-hint">
              <p className="wraps">{t.removedBot.left(isolate(bot.name), onDay(removed.removedAt, now))}</p>
              {!isBlank(draft.text) && (
                <>
                  <p>{t.removedBot.unsent}</p>
                  <Said as="p" className="unsent fb-text-body">
                    {draft.text}
                  </Said>
                </>
              )}
            </div>
          ) : (
            <Composer
              botIds={channel.botIds}
              field={field}
              composerBox={composerBox}
              sendIcon={sendIcon}
              label={pointed ? t.conversation.answerTo(pointed.question) : t.conversation.placeholder(name)}
              placeholder={pointed ? t.conversation.orInWords : t.conversation.placeholder(isolate(name))}
              draft={draft}
              gone={gone}
              besideRequest={requests.some((r) => isOpen(state, r.requestId))}
              onChange={makeRoom}
              onGaze={(gaze) => rootRef.current?.style.setProperty("--gaze", `${gaze}px`)}
              onMessage={post}
              onAnswer={(text, { requestId }) => {
                const answer = answers.current.get(requestId);
                const held = answer === undefined ? t.conversation.answerAgain : answer(text);
                if (held !== null) return { held };
                toEnd();
                return { parts: 1 };
              }}
            />
          )}
        </div>
      </div>
      {!three && profileOpen && (
        <Panel
          state={state}
          channel={channel}
          onClose={closeProfile}
          onOpen={(id) => {
            setProfileOpen(false);
            onOpen?.(id);
          }}
          onEdit={onEdit === undefined ? undefined : (target) => onEdit(target, false)}
          onLook={onLook}
        />
      )}
    </section>
  );
}

/** Why what the owner writes waits, when they can do something about it, or no more of it can. */
function heldBack(state: ClientState, bot: Bot, channelId: ChannelId): { full: boolean; paused: boolean; says: string } | null {
  const paused = bot.paused === true && mayPause(state);
  const isLost = isWithoutFolder(bot);
  const full = state.waitingFull.has(channelId) && (paused || state.computerAway || isLost);
  if (!paused && !full) return null;
  const { held } = t;
  const says = !full ? held.paused : state.computerAway ? (paused ? held.fullPausedAndAway : held.fullAndAway) : isLost ? held.fullNoFolder : held.full;
  return { full, paused, says };
}

/** The owner asked for one thing, and its answer is still on its way. */
const isFirstRequest = (state: ClientState, messages: readonly Message[], outgoing: readonly OutgoingText[]): boolean =>
  messages.filter((m) => m.author.kind === "person").length + outgoing.filter((o) => o.status !== "failed").length === 1 &&
  messages.every((m) => m.state === "writing" || m.author.kind === "person") &&
  state.bots.every((b) => b.activity !== "error" && b.activity !== "paused");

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

/** The request waits, and asks another thing than when the owner's text was pointed at it. */
function changed(state: ClientState, requests: readonly RequestSummary[], { requestId, question }: AnswerTo): boolean {
  return readOf(state, requestId) !== undefined && offeredAnswer(state, requests.find((r) => r.requestId === requestId))?.question !== question;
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
const requestIn = (el: HTMLElement) => el.dataset.asks ?? "";
/** Every letter shows its answers, or a way to read it again: none is still on its way. */
const answerable = (open: readonly HTMLElement[]) => open.every((el) => el.querySelector(".answers") !== null);
const windowSize = () => `${window.innerWidth} ${window.innerHeight}`;

/** Where something was: one of its edges, in px from the top of the window, had the owner not scrolled. */
interface Place {
  readonly id: string;
  readonly edge: "top" | "bottom";
  readonly at: number;
}

/** What was on screen when the log was last put or scrolled. */
interface Placed {
  /** The open letters on screen. */
  readonly letters: readonly Place[];
  readonly answerable: boolean;
  /** The first message. */
  readonly row: Place | null;
  readonly height: number;
  readonly window: string;
}
const NOWHERE: Placed = { letters: [], answerable: true, row: null, height: 0, window: "" };

const placeIn = (log: HTMLElement, el: HTMLElement, edge: Place["edge"]) => el.getBoundingClientRect()[edge] + scrolledPerhapsByOwner(log);
/** How far something is from where it was, in px: more than zero is too low. */
const strayed = (log: HTMLElement, el: HTMLElement, { edge, at }: Place) => placeIn(log, el, edge) - at;

/** The column of the log is at the bottom of it. Without the space that kept a letter in its place, it goes back there. */
function release(column: HTMLElement) {
  column.style.marginTop = "";
  column.style.paddingBottom = "";
}

/**
 * Puts a letter back where it was on screen, whatever became of the log around it. Where scrolling cannot, because
 * the conversation is shorter than the log or ends there, blank space over the column or under it does, for as long
 * as it is needed: each time starts without it.
 */
function hold(log: HTMLElement, column: HTMLElement, el: HTMLElement, place: Place) {
  release(column);
  const over = () => column.getBoundingClientRect().top - log.getBoundingClientRect().top + log.scrollTop;
  const low = strayed(log, el, place);
  if (low >= 1 && over() > 0) column.style.marginTop = `${Math.max(0, over() - low)}px`;
  scrollTo(log, log.scrollTop + strayed(log, el, place));
  const by = strayed(log, el, place);
  if (by <= -1) column.style.marginTop = `${over() - by}px`;
  if (by >= 1) {
    column.style.paddingBottom = `${parseFloat(getComputedStyle(column).paddingBottom) + by}px`;
    scrollTo(log, log.scrollTop + by);
  }
}

/** The owner has seen the answers of a letter after this long, in ms: from then on it keeps its place, though others are still on their way. */
const SETTLES_MS = 500;
/** Between a letter that is brought into view and the edges of the log, in px. */
const ROOM = 14;

/** Height of the floating bottom composer/banners inside `.writing`, excluding transient `.to-end` and `.news`. */
function writingCover(log: HTMLElement): number {
  const writing = log.closest(".conversation")?.querySelector<HTMLElement>(".writing");
  if (writing == null) return 0;
  const logBottom = log.getBoundingClientRect().bottom;
  let top = logBottom;
  for (const el of writing.children) {
    if (!(el instanceof HTMLElement) || el.classList.contains("visually-hidden") || el.classList.contains("to-end") || el.classList.contains("news")) continue;
    const r = el.getBoundingClientRect();
    if (r.height > 0 && r.top < top) top = r.top;
  }
  return Math.max(0, Math.ceil(logBottom - top));
}

/** The unobstructed vertical bounds of `log`, excluding the floating header and bottom composer bar. */
function unobstructedLog(log: HTMLElement): [top: number, bottom: number] {
  let { top, bottom } = log.getBoundingClientRect();
  const talk = log.closest(".conversation");
  const head = talk?.querySelector<HTMLElement>(".conversation-header");
  if (head != null) {
    for (const el of head.querySelectorAll<HTMLElement>(".identity, .round")) {
      const r = el.getBoundingClientRect();
      if (r.height > 0 && r.bottom > top) top = r.bottom;
    }
  }
  const cover = writingCover(log);
  if (cover > 0) bottom = Math.min(bottom, log.getBoundingClientRect().bottom - cover);
  return [top, bottom];
}

/** Brings all of a letter into view, or its start when it is taller than the unobstructed log. */
function bring(log: HTMLElement, el: HTMLElement) {
  const [[top, bottom], box] = [unobstructedLog(log), el.getBoundingClientRect()];
  if (box.bottom + ROOM > bottom) scrollTo(log, log.scrollTop + Math.min(box.bottom + ROOM - bottom, box.top - ROOM - top));
}

/**
 * Where the owner is in the log. At the end, it follows what arrives, unless an open letter that waits is
 * on screen: its buttons may be under a finger, so it stays exactly where it is whatever is added above or
 * below it, and what arrived out of sight is `news`. Anywhere else, that letter, or the first message on
 * screen, keeps its place. And the newest whole message on
 * screen, in a page the owner can see, is the one they read up to. `toSee`: there are unread messages.
 */
function useLog(
  ref: RefObject<HTMLDivElement | null>,
  look: () => void,
  { messages, requests, toSee }: { messages: readonly Message[]; requests: readonly RequestSummary[]; toSee: boolean },
  on: { onOlder: () => void; onSeen: (messageId: MessageId) => void },
) {
  const atEnd = useRef(true);
  /** How far the owner had scrolled when it was last asked. */
  const scrolledBefore = useRef(0);
  /** The same, with only what is theirs for sure. */
  const surelyBefore = useRef(0);
  /** They scrolled, and the browser did not say so yet. */
  const toHear = useRef(false);
  const place = useRef(NOWHERE);
  /** The newest of each when the end was last on screen. */
  const reached = useRef<{ message: MessageId | undefined; requests: ReadonlySet<BotRequestId> }>({ message: undefined, requests: new Set() });
  const [news, setNews] = useState<"request" | "message" | null>(null);
  const [farFromEnd, setFarFromEnd] = useState(false);

  /** The letter the owner just opened. It is brought into view until its answers are there. */
  const opening = useRef<BotRequestId | null>(null);
  /** Since when each open letter shows its answers. */
  const shown = useRef<ReadonlyMap<string, number>>(new Map());
  /** The owner changes what is under the log: what takes room from it leaves its end in view. */
  const yields = useRef(false);

  const rows = (log: HTMLElement) => [...log.querySelectorAll<HTMLElement>("[data-message]")];
  const remember = (log: HTMLElement) => {
    const { top, bottom } = log.getBoundingClientRect();
    const first = rows(log).find((row) => row.getBoundingClientRect().bottom > top);
    const open = openLetters(log);
    shown.current = new Map(open.filter((el) => answerable([el])).map((el) => [requestIn(el), shown.current.get(requestIn(el)) ?? performance.now()]));
    const letters = open.flatMap((el): Place[] => {
      const box = el.getBoundingClientRect();
      if (box.height === 0 || box.bottom <= top || box.top >= bottom) return [];
      // Its answers are at its foot. With any of them in view, that is what stays, also when its last line is under something.
      const answers = el.querySelector(".answers")?.getBoundingClientRect();
      const edge = box.bottom <= bottom + 1 || (answers !== undefined && answers.top < bottom && answers.bottom > top) ? "bottom" : "top";
      const id = requestIn(el);
      const at = placeIn(log, el, edge);
      // Put back to within a part of a pixel, it is where it was: many such parts would add up.
      const was = place.current.letters.find((p) => p.id === id && p.edge === edge)?.at;
      return [{ id, edge, at: was !== undefined && Math.abs(was - at) < 1 ? was : at }];
    });
    place.current = {
      letters,
      answerable: answerable(open),
      row: first ? { id: first.dataset.message ?? "", edge: "top", at: placeIn(log, first, "top") } : null,
      height: Math.round(log.clientHeight - writingCover(log)),
      window: windowSize(),
    };
  };
  const isAtEnd = (log: HTMLElement) => log.scrollHeight - log.scrollTop - log.clientHeight <= END_SLACK;
  const checkFar = (log: HTMLElement) => {
    const gap = log.scrollHeight - log.scrollTop - log.clientHeight;
    const open = openLetters(log).some((el) => el.getBoundingClientRect().top < log.getBoundingClientRect().bottom && el.getBoundingClientRect().bottom > log.getBoundingClientRect().bottom - 64);
    setFarFromEnd(gap > JUMP_AFTER && !open);
  };
  /** Whether the owner scrolled since it was last asked. Only that takes them from the end: text that grows does not. */
  const heedScroll = (log: HTMLElement) => {
    const [perhaps, surely] = [scrolledPerhapsByOwner(log), scrolledByOwner(log)];
    // A font that comes while the letters are read takes back some of the text, and with it some of the scroll.
    const by = place.current.answerable ? perhaps - scrolledBefore.current : surely - surelyBefore.current;
    scrolledBefore.current = perhaps;
    surelyBefore.current = surely;
    if (by === 0) return false;
    opening.current = null;
    if (isAtEnd(log)) atEnd.current = true;
    else if (by < 0) atEnd.current = false;
    return true;
  };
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
    const talk = log.closest<HTMLElement>(".conversation");
    const notices = talk?.querySelector<HTMLElement>(".conversation-notices");
    column.style.setProperty("--notices-h", `${notices?.offsetHeight ?? 0}px`);
    const cover = writingCover(log);
    if (talk !== null && cover > 0) talk.style.setProperty("--writing-h", `${cover}px`);
    if (heedScroll(log)) toHear.current = true;
    const was = place.current;
    const open = openLetters(log);
    const wanted = open.find((el) => requestIn(el) === opening.current);
    const letterOf = ({ id }: Place) => open.find((el) => requestIn(el) === id);
    // While the letters are still coming, the conversation opens at its end. One whose answers the owner had time to see stays.
    const still = was.letters.filter((p) => letterOf(p) !== undefined && (was.answerable || performance.now() - (shown.current.get(p.id) ?? Infinity) > SETTLES_MS));
    const kept = still.find((p) => letterOf(p)?.contains(document.activeElement)) ?? still.findLast((p) => p.edge === "bottom") ?? still[0];
    const letter = kept && letterOf(kept);
    const turned = was.window !== windowSize();
    const row = rows(log).find((el) => el.dataset.message === was.row?.id);
    const room = Math.round(log.clientHeight - cover);
    if (letter !== undefined && kept !== undefined && !(atEnd.current && (turned || (yields.current && room < was.height)))) {
      hold(log, column, letter, kept);
      if (turned) bring(log, letter);
    } else {
      release(column);
      if (atEnd.current) scrollTo(log, log.scrollHeight);
      else if (row !== undefined && was.row !== null) scrollTo(log, log.scrollTop + strayed(log, row, was.row));
    }
    yields.current = false;
    if (wanted !== undefined) {
      bring(log, wanted);
      if (answerable([wanted])) opening.current = null;
    }
    // A letter still being read grows: its end is not here yet. Until the owner scrolls, the log is at its end.
    if (letter !== undefined || wanted !== undefined || !atEnd.current) atEnd.current = isAtEnd(log) && answerable(open);
    remember(log);
    checkFar(log);
    look();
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
    const floating = log.closest(".conversation")?.querySelectorAll(".writing, .conversation-notices") ?? [];
    for (const box of [log, ...log.children, ...floating]) sizes.observe(box);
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
    farFromEnd,
    /** The owner goes to what arrived. */
    toNews: () => {
      const log = ref.current;
      if (log === null) return;
      atEnd.current = true;
      yields.current = true; // the sign goes, and the log has its room
      scrollTo(log, log.scrollHeight);
      scrolledBefore.current = scrolledPerhapsByOwner(log);
      surelyBefore.current = scrolledByOwner(log);
      remember(log);
      sayNews();
      // The sign they pressed is gone.
      const newest = [...log.querySelectorAll<HTMLElement>(`${CLOSED_LETTERS} button, ${OPEN_LETTERS}`)].at(-1);
      (newest ?? log).focus({ preventScroll: true });
    },
    /** The owner opens this one. */
    toLetter: (requestId: BotRequestId) => {
      // They may have scrolled to it just now, and that is not a scroll away from it.
      if (ref.current !== null && heedScroll(ref.current)) toHear.current = true;
      opening.current = requestId;
    },
    /** The owner is about to change what stands under the log. */
    makeRoom: () => {
      yields.current = true;
    },
    onScroll: () => {
      const log = ref.current;
      if (log === null) return;
      // The browser says it a frame late. When the log itself put it here, nobody scrolled, and what is on screen
      // now may have grown since: `settle` is still to put it right, and must find what was remembered then.
      const scrolled = heedScroll(log) || toHear.current;
      toHear.current = false;
      if (scrolled) {
        remember(log);
        checkFar(log);
        look();
        sayNews();
      }
      see();
      if (scrolled && log.scrollTop < OLDER_WITHIN && !atEnd.current) on.onOlder();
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
  const words = message.author.kind === "bot" ? spokenWords(message.text) : message.text;
  const text = words.length > ANNOUNCE_MAX ? `${words.slice(0, ANNOUNCE_MAX).toWellFormed()}…` : words;
  const said = t.conversation.said(writer.kind === "bot" ? spokenName(writer.bot) : writer.label, text);
  return message.state === "failed" ? `${said} ${failedText(message)}` : said;
}

function askedAloud(state: ClientState, request: RequestSummary): string {
  const bot = botById(state, request.botId);
  const name = bot ? spokenName(bot) : t.conversation.unknownBot;
  return `${t.request.from} ${name}. ${t.conversation.said(t.request.says(bot?.name ?? name), inFull(request.summary))}`;
}

/** What the bot does now, or since when it waits for the owner. Kept accessible while visually shown on the face. */
function Situation({ bot, waitsSince, now }: { bot: Bot; waitsSince: Timestamp | undefined; now: Date }) {
  const stopped = bot.activity === "error";
  return (
    <span className={`situation visually-hidden ${stopped ? "danger" : ""}`}>{!stopped && waitsSince !== undefined ? since(waitsSince, now) : situationText(bot)}</span>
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
          {shownText(message) === "" && message.state === "writing" ? (
            <p className="dots">
              <i />
              <i />
              <i />
              <span className="visually-hidden">{t.conversation.writing}</span>
            </p>
          ) : (
            <MessageText message={message}>{!headed && time}</MessageText>
          )}
          {message.state === "failed" && <p className="message-stopped fb-text-note danger">{failedText(message)}</p>}
          {attachments}
          {(message.fileCount ?? 0) > 0 && <p className="attachments fb-text-note">{t.conversation.picture.notHere(message.fileCount ?? 0)}</p>}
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
  /** Null: the conversation takes nothing any more. */
  onRetry: ((id: CommandId) => void) | null;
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
            {notSentText(outgoing.refusal)}
          </p>
          {onRetry !== null && retryable(outgoing.refusal) && (
            <button type="button" className="link fb-text-note" onClick={() => onRetry(outgoing.id)}>
              {t.conversation.retry}
            </button>
          )}
          <Confirm
            className="link fb-text-note"
            of={`${outgoing.id} ${outgoing.text}`}
            says={t.conversation.dismiss}
            does={t.confirm.discardDoes}
            onConfirm={() => onDismiss(outgoing.id)}
          />
        </div>
      )}
    </div>
  );
}

/** What became of the text: how many messages it went as, or why it stays in the field. */
type Sent = { readonly parts: number } | { readonly held: string };

interface ComposerProps {
  botIds: readonly BotId[];
  field: RefObject<HTMLTextAreaElement | null>;
  composerBox: RefObject<HTMLFormElement | null>;
  sendIcon: RefObject<HTMLButtonElement | null>;
  label: string;
  placeholder: string;
  /** The text, and where it goes. */
  draft: ReturnType<typeof useDraft>;
  /** Why the text cannot answer the request it was written for any more, or null. */
  gone: string | null;
  /** A request waits in this conversation. */
  besideRequest: boolean;
  /** The owner does something here, which may change how tall it is. */
  onChange: () => void;
  onGaze: (px: number) => void;
  onMessage: (text: string) => Sent;
  onAnswer: (text: string, to: AnswerTo) => Sent;
}

/** The field, and over it where its text goes. What the owner types plays on the bots' faces: the package says what it means. */
function fitTextareaHeight(el: HTMLTextAreaElement): void {
  el.style.height = "44px";
  el.style.height = `${Math.min(110, Math.max(44, el.scrollHeight))}px`;
}

function Composer({ botIds, field, composerBox, sendIcon, label, placeholder, draft, gone, besideRequest, onChange, onGaze, onMessage, onAnswer }: ComposerProps) {
  const reactions = useContext(BotReactionsContext);
  const { text, to } = draft;
  const [note, setNote] = useState("");
  /** The request the owner tried to send the text to, when it was gone. Only then is a button there that sends it as a message. */
  const [tried, setTried] = useState<BotRequestId | null>(null);
  const lost = gone !== null && !isBlank(text);
  const publishes = lost && to !== "message" && tried === to.requestId;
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
  const beforeHeight = useRef(0);
  const fitHeight = useCallback(() => {
    const el = field.current;
    if (el !== null) fitTextareaHeight(el);
    animateComposerHeight(composerBox.current, beforeHeight.current);
    beforeHeight.current = 0;
  }, [field, composerBox]);
  useLayoutEffect(fitHeight, [fitHeight, text]);

  const edit = (next: string) => {
    beforeHeight.current = composerBox.current?.getBoundingClientRect().height ?? 0;
    const { reactions: played, memory: kept } = composerEdit(memory.current, next);
    memory.current = kept;
    for (const reaction of played) for (const botId of botIds) reactions.play(botId, reaction);
    draft.write(next);
    setNote("");
    setTried(null);
    onChange();
    onGaze(Math.max(-2, Math.min(2, next.length / 8 - 1)));
    setKeystrokes((n) => (next === "" ? 0 : n + 1));
  };
  const send = (send_: (text: string) => Sent) => {
    if (isBlank(text)) return;
    onChange();
    // The face takes the message when the service accepts it: see reactionsBetween.
    const sent = send_(text.trim());
    if ("held" in sent) {
      setNote(sent.held);
      return;
    }
    setNote(sent.parts > 1 ? t.conversation.split(sent.parts) : "");
    memory.current = emptyComposer;
    draft.sent();
    setTried(null);
    setKeystrokes(0);
    onGaze(0);
  };
  const triggerSubmit = () => {
    if (to === "message") send(onMessage);
    else if (gone === null) send((said) => onAnswer(said, to));
    else {
      onChange();
      setTried(to.requestId);
    }
  };
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    triggerSubmit();
  };
  return (
    <>
      <p className={note === "" ? "visually-hidden" : "composer-note fb-text-hint"} role="status">
        {note}
      </p>
      {to !== "message" && (
        <div className="going-to fb-text-hint">
          <p id={`${id}-to`} className="going-to-text wraps" role="status">
            <span>
              {t.conversation.answering(to.bot)} <Said className="going-to-question">{to.question}</Said>
            </span>
            {gone !== null && <span className="danger">{lost ? t.conversation.answerGone(gone) : `${gone}.`}</span>}
            {publishes && <span>{t.conversation.nothingSent}</span>}
          </p>
          <div className="going-to-ways">
            <button
              type="button"
              className="link fb-text-hint"
              onClick={() => {
                onChange();
                draft.point("message");
                field.current?.focus();
              }}
            >
              {t.conversation.writeMessage}
            </button>
            {/* Where the line's own text was, and never where a button was. */}
            {publishes && (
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
            )}
          </div>
        </div>
      )}
      <form ref={composerBox} className="composer glass" onSubmit={submit}>
        <label htmlFor={id} className="visually-hidden">
          {label}
        </label>
        {/* In the field and not over it: a text that starts takes no room from the letters. */}
        {to === "message" && besideRequest && draft.settled && (
          <p id={`${id}-to`} className="going-to goes-as fb-text-note" role="status">
            {t.conversation.goesAsMessage} <span className="visually-hidden">{t.conversation.notAnAnswer}</span>
          </p>
        )}
        <textarea
          id={id}
          ref={field}
          rows={1}
          className="fb-text-body"
          placeholder={placeholder}
          value={text}
          onChange={(e) => edit(e.target.value)}
          onKeyDown={(e) => {
            // eslint-disable-next-line @typescript-eslint/no-deprecated -- WebKit can end composition before Enter and still report 229.
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && e.nativeEvent.keyCode !== 229) {
              e.preventDefault();
              triggerSubmit();
            }
          }}
          aria-describedby={`${id}-to`}
          onFocus={draft.enter}
          onBlur={() => {
            setKeystrokes(0);
            onGaze(0);
            draft.leave();
          }}
          onPaste={(e) => {
            if (isLongPaste(e.clipboardData.getData("text"))) for (const botId of botIds) reactions.play(botId, "pastedLong");
          }}
          autoComplete="off"
          enterKeyHint="send"
        />
        <button ref={sendIcon} type="submit" className="send-wrap" aria-label={t.conversation.send} disabled={isBlank(text)}>
          <span className="send">
            <Icon name="arrowUp" size={20} stroke={2.1} />
          </span>
        </button>
      </form>
    </>
  );
}
