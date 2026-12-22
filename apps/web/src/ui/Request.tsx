// A bot's request in the bot's own voice (card A, "Fala do bot"): the balloon takes the bot's
// colour, and its tip points at the bot. The heading is the app's, from the kind of the request; the
// line under it is the bot's, shown as the bot's. An approval is offered only under the whole of what it approves.
import { isBlank, type Bot, type BotRequestId, type Look, type Question, type RequestSummary } from "@foldbots/client-contract";
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { Choice } from "../core/client.ts";
import { channelById, endedRequest, offeredAnswers, type Approving, type ClientState, type EndedHere, type Refusing, type RequestDetailRead } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { useClient } from "./client-context.ts";
import { colorOf } from "./face.ts";
import { Icon } from "./Icon.tsx";
import { NOTE_MAX, emptyDraft, repliesOf, unanswered, type Draft } from "./Questions.tsx";
import { RequestDetailView } from "./RequestDetail.tsx";
import { useSeenWhole } from "./seen.ts";
import { Said, displayName, inFull, isolate } from "./text.tsx";
import { clockTime, shortTime } from "./time.ts";
import { endedText, headingOf, refusalText } from "./words.ts";

export const botStyle = (look: Look) => {
  const color = colorOf(look);
  return { "--bot": `var(--fb-bot-${color})`, "--bot-balloon": `var(--fb-bot-${color}-balloon)` } as CSSProperties;
};

/** The home list's card: one per bot and channel with requests open. */
export function RequestRow({
  bot,
  requests,
  state,
  unread,
  selected,
  onOpen,
}: {
  bot: Bot;
  /** Oldest first. */
  requests: readonly RequestSummary[];
  state: ClientState;
  unread: number;
  selected: boolean;
  onOpen: () => void;
}) {
  const first = requests[0];
  if (first === undefined) return null;
  const answer = state.answers.get(first.requestId);
  const failed = answer?.status === "failed";
  return (
    <li className="request-row" style={botStyle(bot.look)}>
      <span className="request-row-avatar">
        <Avatar bot={bot} size={48} />
      </span>
      <button type="button" className="request-row-balloon" aria-current={selected ? "page" : undefined} onClick={onOpen}>
        <span className="balloon-tip balloon-tip-left" aria-hidden="true" />
        <span className="request-row-top">
          <Said className="fb-text-request-name ellipsis">{bot.name}</Said>
          <UnreadBadge count={unread} />
          <time className="fb-text-meta muted push" dateTime={first.openedAt}>
            {shortTime(first.openedAt)}
          </time>
        </span>
        <Said className="fb-text-request-preview ellipsis">{inFull(first.summary)}</Said>
        <span className="request-row-kind">
          {answer === undefined ? (
            <Said className="fb-text-request-kind ellipsis">{requests.length > 1 ? t.home.requestCount(requests.length) : headingOf(first)}</Said>
          ) : (
            <span className="fb-text-request-kind">
              {failed ? t.request.notAnswered(refusalText(answer.refusal)) : answer.status === "sending" ? t.request.sending : t.request.accepted}
            </span>
          )}
          <Icon name="arrowRight" size={20} className="push" />
        </span>
      </button>
    </li>
  );
}

export function UnreadBadge({ count }: { count: number }) {
  if (count === 0) return null;
  return (
    <span className="unread">
      <Icon name="message" size={16} />
      <span className="fb-text-meta" aria-hidden="true">
        {count > 99 ? "99+" : count}
      </span>
      <span className="visually-hidden">{t.home.unreadLabel(count)}</span>
    </span>
  );
}

/** Where the bot asks: the channel, when it has a name, and the machine, once the request was read. */
function Where({ request, state }: { request: RequestSummary; state: ClientState }) {
  const channel = channelById(state, request.channelId)?.name;
  const machine = readOf(state, request.requestId)?.request.machine;
  const parts = [channel ? t.channel.named(channel) : "", machine === undefined ? "" : displayName(machine)].filter((p) => p !== "");
  if (parts.length === 0) return null;
  return (
    <span className="request-where fb-text-meta muted">
      {parts.map((part, i) => (
        <Said key={i}>{part}</Said>
      ))}
    </span>
  );
}

/** The request as last read: also while it is read again. */
const readOf = (state: ClientState, id: BotRequestId): RequestDetailRead | undefined => state.details.get(id) ?? state.fadedDetails.get(id);

const Title = ({ request, id, sheet }: { request: RequestSummary; id: string; sheet: boolean }) => (
  <Said as={sheet ? "h2" : "h3"} id={id} className={sheet ? "fb-text-sheet-title" : "fb-text-request-title"}>
    {headingOf(request)}
  </Said>
);

/** The bot's line, under the bot's name. */
const Summary = ({ request, bot, id }: { request: RequestSummary; bot: Bot; id?: string }) => (
  <p id={id} className="summary wraps">
    <span className="claims-by fb-text-request-kind">{t.request.says(isolate(bot.name))}</span> <Said className="fb-text-body">{inFull(request.summary)}</Said>
  </p>
);

/** The card in the conversation. On a phone it opens the sheet; on a desktop it holds the whole request. */
export function RequestCard({ bot, request, state, wide, onOpen }: { bot: Bot; request: RequestSummary; state: ClientState; wide: boolean; onOpen: () => void }) {
  const titleId = useId();
  const ref = useRef<HTMLElement>(null);
  const answer = state.answers.get(request.requestId);
  const answered = answer !== undefined;
  const wasAnswered = useRef(answered);
  // Answering removes the buttons, and the sheet that held them closes. When that leaves focus
  // nowhere, it lands on this card, which now says where the answer stands.
  useEffect(() => {
    if (answered && !wasAnswered.current && focusIsLost()) ref.current?.focus();
    wasAnswered.current = answered;
  }, [answered]);
  return (
    <section ref={ref} tabIndex={-1} className="request-card" style={botStyle(bot.look)} aria-labelledby={`${titleId} ${titleId}-summary`}>
      <header className="request-card-header">
        <Avatar bot={bot} size={36} />
        <span className="request-from">
          <span className="fb-text-message-name wraps">{t.request.asks(isolate(bot.name))}</span>
          <Where request={request} state={state} />
        </span>
      </header>
      <div className="request-card-balloon">
        <span className="balloon-tip balloon-tip-up" aria-hidden="true" />
        <div className="asked">
          <Title request={request} id={titleId} sheet={false} />
          <Summary request={request} bot={bot} id={`${titleId}-summary`} />
        </div>
        {wide ? (
          <Ask request={request} bot={bot} state={state} />
        ) : (
          <>
            {answer !== undefined && <AnswerStatus state={state} requestId={request.requestId} />}
            {(answer === undefined || answer.status === "failed") && (
              <div className="request-card-footer">
                <button type="button" className="link fb-text-link" onClick={onOpen} aria-haspopup="dialog">
                  {t.request.seeAnswers}
                  <Icon name="arrowRight" size={21} />
                </button>
                <time className="fb-text-meta muted" dateTime={request.openedAt}>
                  {clockTime(request.openedAt)}
                </time>
              </div>
            )}
          </>
        )}
      </div>
    </section>
  );
}

const focusIsLost = () => document.activeElement === null || document.activeElement === document.body;

/** One line where the bot asked: how the request ended, and what it was. It is news only when it ended just now. */
export function EndedLine({ ended, state }: { ended: EndedHere; state: ClientState }) {
  const ref = useRef<HTMLParagraphElement>(null);
  const { resolution, watched } = ended;
  const mine = watched && resolution?.by === "client" && resolution.clientId === state.clientId;
  // The card the owner answered from is gone. When it held the focus, the focus comes here.
  useEffect(() => {
    if (mine && focusIsLost()) ref.current?.focus({ preventScroll: true });
  }, [mine]);
  return (
    <p ref={ref} tabIndex={-1} className="request-ended fb-text-support" role={watched ? "status" : undefined}>
      <span className="support">{endedText(ended, state.clientId)}</span>
      <Said className="muted ellipsis">{headingOf(ended.request)}</Said>
    </p>
  );
}

function AnswerStatus({ state, requestId }: { state: ClientState; requestId: BotRequestId }) {
  const answer = state.answers.get(requestId);
  if (answer === undefined) return null;
  return (
    <p className={`answer-status fb-text-status ${answer.status === "failed" ? "danger" : ""}`} role="status">
      {answer.status === "failed" ? t.request.notAnswered(refusalText(answer.refusal)) : answer.status === "sending" ? t.request.sending : t.request.accepted}
    </p>
  );
}

const noQuestions: readonly Question[] = [];

/** What an approval still waits for. */
function waitingFor(state: ClientState, requestId: BotRequestId, asks: boolean): string {
  if (state.status !== "live") return asks ? t.request.offlineReply : t.request.offline;
  if (state.details.has(requestId)) return asks ? t.request.answerToEnd : t.request.readToEnd;
  const refusal = state.requestRefusals.get(requestId);
  return refusal === undefined ? t.request.loading : t.request.notRead(refusalText(refusal));
}

/**
 * The whole request, read from the service while this is on screen, and under it the answers it
 * takes. The detail scrolls in its own region, before the answers in reading and keyboard order;
 * an approval stays off until all of it was on screen since this read. `lead` comes first, and scrolls with it.
 */
function Ask({ request, bot, state, lead, onAnswered }: { request: RequestSummary; bot: Bot; state: ClientState; lead?: ReactNode; onAnswered?: () => void }) {
  const client = useClient();
  const { requestId } = request;
  useEffect(() => client.showRequest(requestId), [client, requestId]);

  const fresh = state.details.get(requestId);
  const read = readOf(state, requestId);
  const refusal = state.requestRefusals.get(requestId);
  const answer = state.answers.get(requestId);

  const region = useRef<HTMLDivElement>(null);
  const seenWhole = useSeenWhole(region, fresh);
  const [drafts, setDrafts] = useState<readonly Draft[]>([]);
  const [tried, setTried] = useState(false);

  const questions = read?.request.detail.kind === "questions" ? read.request.detail.questions : noQuestions;
  const fill = useCallback((index: number, draft: Draft) => setDrafts((all) => questions.map((_, i) => (i === index ? draft : (all[i] ?? emptyDraft)))), [questions]);
  const fields = useMemo(() => ({ drafts, missing: tried ? unanswered(questions, drafts) : [], onChange: fill }), [questions, drafts, tried, fill]);

  const choose = (choice: Exclude<Approving | Refusing, "denyWithNote">) => {
    let made: Choice;
    if (choice === "reply") {
      setTried(true);
      const [first] = unanswered(questions, drafts);
      if (first !== undefined) {
        region.current?.querySelectorAll("fieldset")[first]?.querySelector<HTMLElement>("input, textarea")?.focus();
        return;
      }
      made = { answer: "reply", replies: repliesOf(questions, drafts) };
    } else made = { answer: choice };
    if (client.answer(requestId, made)) onAnswered?.();
  };

  if (read === undefined) {
    return (
      <>
        {lead}
        {refusal === undefined ? (
          <p className="fb-text-support support" role="status">
            {t.request.loading}
          </p>
        ) : (
          <div className="answer-status">
            <p className="fb-text-support danger" role="status">
              {t.request.notRead(refusalText(refusal))}
            </p>
            <button type="button" className="button fb-text-button button-secondary" onClick={() => client.readRequest(requestId)}>
              {t.request.retry}
            </button>
          </div>
        )}
      </>
    );
  }
  const open = answer === undefined || (answer.status === "failed" && answer.refusal !== "requestEnded" && answer.refusal !== "notFound");
  return (
    <>
      <div ref={region} className="request-detail" role="group" tabIndex={0} aria-label={t.request.detail(bot.name)}>
        {lead}
        <RequestDetailView request={read.request} botName={bot.name} questions={fields} />
      </div>
      <AnswerStatus state={state} requestId={requestId} />
      {open && (
        <Answers
          read={read}
          botName={bot.name}
          ready={seenWhole}
          waiting={waitingFor(state, requestId, questions.length > 0)}
          onChoose={choose}
          onNote={(note) => {
            if (client.answer(requestId, { answer: "denyWithNote", note })) onAnswered?.();
          }}
        />
      )}
    </>
  );
}

const looksOf: Record<Refusing, string> = {
  deny: "button button-secondary",
  denyWithNote: "answer-link",
  cancelTask: "answer-link danger",
  dismiss: "answer-link",
};

/** The answers the request takes, in the service's order: the approvals, then the refusals. */
function Answers({
  read,
  botName,
  ready,
  waiting,
  onChoose,
  onNote,
}: {
  read: RequestDetailRead;
  botName: string;
  /** The owner had the whole request on screen. */
  ready: boolean;
  /** What an approval still waits for. */
  waiting: string;
  onChoose: (choice: Exclude<Approving | Refusing, "denyWithNote">) => void;
  onNote: (note: string) => void;
}) {
  const id = useId();
  const [note, setNote] = useState<string | null>(null);
  const noteLink = useRef<HTMLButtonElement>(null);
  const { approvals, refusals } = offeredAnswers(read.request);
  if (note !== null) {
    return (
      <div className="note">
        <label htmlFor={id} className="fb-text-small support wraps">
          {t.request.note(isolate(botName))}
        </label>
        <textarea id={id} className="own-words fb-text-preview" rows={3} maxLength={NOTE_MAX} autoFocus value={note} onChange={(e) => setNote(e.target.value)} />
        <div className="answers">
          <button type="button" className="button button-secondary fb-text-button" disabled={isBlank(note)} onClick={() => onNote(note.trim())}>
            {t.request.sendNote}
          </button>
          <button
            type="button"
            className="answer-link fb-text-preview"
            onClick={() => {
              setNote(null);
              requestAnimationFrame(() => noteLink.current?.focus());
            }}
          >
            {t.request.noNote}
          </button>
        </div>
      </div>
    );
  }
  const waits = approvals.length > 0 && !ready;
  return (
    <>
      {waits && (
        <p id={id} className="fb-text-small support">
          {waiting}
        </p>
      )}
      <div className="answers">
        {approvals.map((approval, i) => (
          <button
            key={approval}
            type="button"
            className={`button fb-text-button ${i === 0 ? "button-primary" : "button-secondary"}`}
            disabled={!ready}
            aria-describedby={waits ? id : undefined}
            onClick={() => onChoose(approval)}
          >
            {t.request.approve[approval]}
          </button>
        ))}
        {refusals.map((refusal) => (
          <button
            key={refusal}
            type="button"
            ref={refusal === "denyWithNote" ? noteLink : undefined}
            className={`${looksOf[refusal]} ${refusal === "deny" ? "fb-text-button" : "fb-text-preview"}`}
            onClick={() => (refusal === "denyWithNote" ? setNote("") : onChoose(refusal))}
          >
            {t.request.refuse[refusal]}
          </button>
        ))}
      </div>
    </>
  );
}

/** The phone's sheet. A modal dialog: focus stays inside, Escape closes it. */
export function RequestSheet({ bot, request, state, onClose }: { bot: Bot; request: RequestSummary; state: ClientState; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  // The request is drawn once the dialog is open, so what fits on screen is measured as it shows.
  const [shown, setShown] = useState(false);
  useLayoutEffect(() => {
    const dialog = ref.current;
    if (dialog === null) return;
    if (!dialog.open) dialog.showModal();
    setShown(true);
    return () => dialog.close();
  }, []);
  const ended = endedRequest(state, request);
  const open = state.requests.some((r) => r.requestId === request.requestId);
  return (
    <dialog
      ref={ref}
      className="sheet"
      style={botStyle(bot.look)}
      aria-labelledby={titleId}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="sheet-body">
        <span className="sheet-handle" aria-hidden="true" />
        <header className="sheet-header">
          <Avatar bot={bot} size={48} />
          <span className="request-from">
            <span className="fb-text-request-name wraps">{t.request.asks(isolate(bot.name))}</span>
            <Where request={request} state={state} />
          </span>
          <button type="button" className="icon-button push" onClick={onClose} aria-label={t.request.close}>
            <Icon name="close" />
          </button>
        </header>
        <Title request={request} id={titleId} sheet />
        {ended !== undefined || !open ? (
          <>
            <Summary request={request} bot={bot} />
            <p className="fb-text-status support" role="status">
              {ended === undefined ? t.ended.forgotten : endedText(ended, state.clientId)}
            </p>
            <button type="button" className="button button-secondary fb-text-button" onClick={onClose}>
              {t.request.close}
            </button>
          </>
        ) : (
          shown && <Ask request={request} bot={bot} state={state} lead={<Summary request={request} bot={bot} />} onAnswered={onClose} />
        )}
      </div>
    </dialog>
  );
}
