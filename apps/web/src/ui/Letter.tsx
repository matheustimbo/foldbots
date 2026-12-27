// What a bot needs of the owner, as a letter in the conversation: the question in large type, all of
// what it asks, and the answers, of equal weight. Only an answer the bot recommends stands out, and
// an approval never does. An approval is offered only under the whole of what it approves.
import { isBlank, type Bot, type BotRequestId, type Question, type RequestSummary } from "@foldbots/client-contract";
import { useCallback, useEffect, useId, useMemo, useRef, useState, useContext, type Dispatch, type ReactNode, type SetStateAction } from "react";
import type { Choice } from "../core/client.ts";
import { codePoints, offeredAnswers, type Answer, type Approving, type ClientState, type EndedHere, type Refusing, type RequestDetailRead } from "../core/model.ts";
import { isChanging } from "../core/update.ts";
import { t } from "../i18n/index.ts";
import { useClient } from "./client-context.ts";
import { Confirm } from "./Confirm.tsx";
import type { AnswerTo } from "./draft.ts";
import { colorOf } from "./face.ts";
import { useFontsFor } from "./fonts.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { MemoryContext } from "./memory.ts";
import { pressedAt } from "./press.ts";
import { NOTE_MAX, emptyDraft, repliesOf, unanswered, type Draft } from "./Questions.tsx";
import { RequestDetailView } from "./RequestDetail.tsx";
import { useSeenWhole } from "./seen.ts";
import { BotName, Said, calledBy, displayName, inFull, isolate, spokenName } from "./text.tsx";
import { agoTime, now as timeNow } from "./time.ts";
import { useToast } from "./toast.ts";
import { endedText, questionOf, refusalText, replyText } from "./words.ts";

/** The request as last read: also while it is read again. */
export const readOf = (state: ClientState, id: BotRequestId): RequestDetailRead | undefined => state.details.get(id) ?? state.fadedDetails.get(id);

/**
 * The one question of a request that asks one thing: it is the letter's own question, and choosing
 * an answer sends it. Undefined for the others, whose answers are filled in and then sent. So is one that
 * may stay without an answer: only a form can send that.
 */
export function onlyQuestion(read: RequestDetailRead | undefined): Question | undefined {
  if (read?.request.detail.kind !== "questions") return undefined;
  const [question, ...others] = read.request.detail.questions;
  return others.length === 0 && question?.multiple === false && question.required && (question.options.length > 0 || question.ownWords) ? question : undefined;
}

/** The conversation's field, for the letters that take the owner's words from it. */
export interface WordsField {
  /** Says how to answer a request with a text. `answer` returns why it did not, with the text left to the owner, or null. Returns the release. */
  readonly takes: (requestId: BotRequestId, answer: (text: string) => string | null) => () => void;
  /** The owner chose this letter: what they write in the field answers it. */
  readonly choose: (to: AnswerTo) => void;
}

export const answerTo = (bot: Bot, { prompt }: Question, requestId: BotRequestId): AnswerTo => ({ requestId, question: inFull(prompt), bot: isolate(calledBy(bot)) });

/** The colours of the letter: in a channel, of the bot that asks. In a bot's own conversation they are already so. */
const dress = (bot: Bot, inChannel: boolean) => (inChannel ? { "data-talk": colorOf(bot.look) } : {});

/** Above this many characters the question takes the smaller type: the large one would fill a phone. */
const LARGE_QUESTION = 140;

const Title = ({ id, text, bots = false }: { id: string; text: string; /** The bot's own words, and not the app's. */ bots?: boolean }) => (
  <Said as="h3" id={id} className={`letter-question ${text.length > LARGE_QUESTION ? "fb-text-answered" : "fb-text-question"}`}>
    {bots ? inFull(text) : text}
  </Said>
);

function Head({ id, icon, children, time }: { id?: string; icon: IconName; children: ReactNode; time?: ReactNode }) {
  return (
    <header className="letter-head fb-text-note">
      <Icon name={icon} size={17} stroke={1.9} />
      <span id={id} className="letter-from fb-text-note-strong wraps">
        {children}
      </span>
      {time}
    </header>
  );
}

/** Who asks, or that the task stopped, and who then. */
const from = (bot: Bot, stopped: boolean, named: boolean) => (
  <>
    {stopped ? t.request.stopped : t.request.from}
    {(!stopped || named) && (
      <>
        {" "}
        <BotName bot={bot} beside="fb-text-note" />
      </>
    )}
  </>
);

/** What the owner has filled in and not sent, or sent and had refused. */
export interface Filled {
  readonly drafts: readonly Draft[];
  /** They tried to send it, so what is missing says so. */
  readonly tried: boolean;
  /** The note of a refusal, sent or not. */
  readonly note: string;
  /** The owner writes it now, in the place of the answers. */
  readonly noting: boolean;
}

export function Letter({
  bot,
  request,
  state,
  inChannel,
  now,
  field,
  opened,
  onNotTaken,
  onWillAnswer,
}: {
  bot: Bot;
  request: RequestSummary;
  state: ClientState;
  inChannel: boolean;
  now: Date;
  field: WordsField;
  /** The owner just opened it: the button that did it is gone, and the focus comes here. */
  opened: boolean;
  /** The client did not take an answer: another request was answered a moment ago. */
  onNotTaken: () => void;
  /** Runs right after an answer is dispatched while the open card is still mounted. */
  onWillAnswer?: (card: HTMLElement | null) => void;
}) {
  const id = useId();
  const ref = useRef<HTMLElement>(null);
  const answer = state.answers.get(request.requestId);
  const answered = answer !== undefined && answer.status !== "failed";
  const wasAnswered = useRef(answered);
  // It outlives the letter: the owner may leave the conversation and come back to it.
  const { filled: kept } = useContext(MemoryContext);
  const [filled, setFilled] = useState<Filled>(() => kept.get(request.requestId) ?? { drafts: [], tried: false, note: "", noting: false });
  useEffect(() => void kept.set(request.requestId, filled), [kept, request.requestId, filled]);
  // Answering removes the buttons. When that leaves focus nowhere, it lands on the letter, which
  // now says where the answer stands.
  useEffect(() => {
    if (answered && !wasAnswered.current && focusIsLost()) ref.current?.focus({ preventScroll: true });
    wasAnswered.current = answered;
  }, [answered]);
  useEffect(() => {
    if (opened) ref.current?.focus({ preventScroll: true });
  }, [opened]);
  const stopped = bot.activity === "error";
  return (
    <>
      <section
        ref={ref}
        tabIndex={-1}
        data-asks={answered ? undefined : request.requestId}
        className={`letter request-card ${answered ? "letter-answered" : stopped ? "letter-stopped" : ""}`}
        {...dress(bot, inChannel)}
        aria-labelledby={`${id}-from ${id}`}
      >
        {answered ? (
          <Shrunk id={id} head={answer.status === "sending" ? t.request.sending : t.request.accepted} answered request={request} now={now} live />
        ) : (
          <>
            <Head
              id={`${id}-from`}
              icon={stopped ? "stop" : "letter"}
              time={
                <time className="letter-time" dateTime={request.openedAt}>
                  {agoTime(request.openedAt, now)}
                </time>
              }
            >
              {from(bot, stopped, inChannel)}
            </Head>
            <Ask
              id={id}
              request={request}
              bot={bot}
              state={state}
              field={field}
              filled={filled}
              onFill={setFilled}
              onNotTaken={onNotTaken}
              onWillAnswer={() => onWillAnswer?.(ref.current)}
            />
          </>
        )}
      </section>
      {answer !== undefined && <Balloon answer={answer} fromField={onlyQuestion(readOf(state, request.requestId)) !== undefined} />}
    </>
  );
}

/**
 * A request that arrived while the owner had the conversation open: who asks, and what, and a button that
 * opens it. Its answers are not there, so none is under a finger that was on its way to something else.
 */
export function ClosedLetter({ bot, request, inChannel, onOpen }: { bot: Bot; request: RequestSummary; inChannel: boolean; onOpen: () => void }) {
  const id = useId();
  const stopped = bot.activity === "error";
  return (
    <section data-closed={request.requestId} className={`letter request-card letter-closed ${stopped ? "letter-stopped" : ""}`} {...dress(bot, inChannel)} aria-labelledby={id}>
      <button type="button" aria-expanded={false} onClick={onOpen}>
        <Icon name={stopped ? "stop" : "letter"} size={17} stroke={1.9} />
        <span id={id} className="letter-asks wraps">
          <span className="letter-from fb-text-note-strong">{from(bot, stopped, inChannel)}</span> <Said className="fb-text-strong">{questionOf(request)}</Said>
        </span>
        <span className="letter-opens fb-text-hint-strong">
          {t.request.open}
          <Icon name="chevronDown" size={16} stroke={2.4} />
        </span>
      </button>
    </section>
  );
}

/** The owner's answer as they gave it. One the service refused stays only when it left the conversation's field: a letter keeps its own. */
function Balloon({ answer, fromField }: { answer: Answer; fromField: boolean }) {
  const words = replyText(answer.reply);
  if (words === null) return null;
  if (answer.status !== "failed") return <OwnAnswer words={words} sending={answer.status === "sending"} />;
  const typed = fromField && answer.reply.answer === "reply" && answer.reply.replies.some((r) => r.ownWords !== undefined);
  return typed ? <OwnAnswer words={words} failed /> : null;
}

const OwnAnswer = ({ words, sending = false, failed = false }: { words: string; sending?: boolean; failed?: boolean }) => (
  <div className={`message message-owner ${sending ? "message-sending" : failed ? "message-failed" : ""}`}>
    <Said as="p" className="balloon balloon-own fb-text-body message-text">
      {words}
    </Said>
  </div>
);

const focusIsLost = () => document.activeElement === null || document.activeElement === document.body;

/** A letter that no longer waits: one line on what became of it, and the question. */
function Shrunk({ id, head, answered, request, now, live }: { id: string; head: string; answered: boolean; request: RequestSummary; now: Date; /** It is news. */ live: boolean }) {
  const given = useContext(MemoryContext).given.get(request.requestId);
  return (
    <div role={live ? "status" : undefined}>
      <Head
        id={`${id}-from`}
        icon={answered ? "check" : "letter"}
        time={
          answered &&
          given && (
            <time className="letter-time" dateTime={given.at}>
              {agoTime(given.at, now)}
            </time>
          )
        }
      >
        {head}
      </Head>
      <Said as="h3" id={id} className="letter-question fb-text-answered">
        {given?.question ?? questionOf(request)}
      </Said>
    </div>
  );
}

/** Where the bot asked: how the request ended, and what it was. It is news only when it ended just now. */
export function EndedLetter({ ended, bot, state, inChannel, now }: { ended: EndedHere; bot: Bot | undefined; state: ClientState; inChannel: boolean; now: Date }) {
  const id = useId();
  const ref = useRef<HTMLElement>(null);
  const given = useContext(MemoryContext).given.get(ended.request.requestId);
  const { resolution, watched } = ended;
  const { head, answered, words } = endedText(ended, state.clientId);
  const mine = resolution?.by === "client" && resolution.clientId === state.clientId;
  // The letter the owner answered is gone. When it held the focus, the focus comes here.
  useEffect(() => {
    if (watched && mine && focusIsLost()) ref.current?.focus({ preventScroll: true });
  }, [watched, mine]);
  const said = mine ? (given?.words ?? words) : words;
  return (
    <>
      <section ref={ref} tabIndex={-1} className="letter letter-answered request-ended" {...(bot && dress(bot, inChannel))} aria-labelledby={`${id}-from ${id}`}>
        <Shrunk id={id} head={head} answered={answered} request={ended.request} now={now} live={watched} />
      </section>
      {said !== null && <OwnAnswer words={said} />}
    </>
  );
}

/** A bot that stopped and asks nothing. What it does next, the owner writes. */
export function StoppedLetter({ bot }: { bot: Bot }) {
  const id = useId();
  return (
    <section className="letter letter-stopped" aria-labelledby={`${id}-from ${id}`}>
      <Head id={`${id}-from`} icon="stop">
        {from(bot, true, false)}
      </Head>
      <Title id={id} text={t.stopped.title} />
      <p className="fb-text-body">{t.stopped.next}</p>
    </section>
  );
}

const noQuestions: readonly Question[] = [];

/** What an approval still waits for. */
function waitingFor(state: ClientState, requestId: BotRequestId, asks: boolean): string {
  if (isChanging(state)) return t.update.cannotAnswer;
  if (state.status !== "live") return asks ? t.request.offlineReply : t.request.offline;
  if (state.details.has(requestId)) return asks ? t.request.answerToEnd : t.request.readToEnd;
  const refusal = state.requestRefusals.get(requestId);
  return refusal === undefined ? t.request.loading : t.request.notRead(refusalText(refusal));
}

/**
 * The whole request, read from the service while this is on screen, and under it the answers it
 * takes. The detail scrolls in its own region, before the answers in reading and keyboard order;
 * an approval stays off until all of it was on screen since this read.
 */
function Ask({
  id,
  request,
  bot,
  state,
  field,
  filled: { drafts, tried, note, noting },
  onFill,
  onNotTaken,
  onWillAnswer,
}: {
  id: string;
  request: RequestSummary;
  bot: Bot;
  state: ClientState;
  field: WordsField;
  filled: Filled;
  onFill: Dispatch<SetStateAction<Filled>>;
  onNotTaken: () => void;
  onWillAnswer?: () => void;
}) {
  const client = useClient();
  const { given } = useContext(MemoryContext);
  const { requestId } = request;
  useEffect(() => client.showRequest(requestId), [client, requestId]);

  const fresh = state.details.get(requestId);
  const whole = readOf(state, requestId);
  const text = useMemo(() => whole && JSON.stringify(whole.request), [whole]);
  const read = useFontsFor(text) ? whole : undefined;
  const refusal = state.requestRefusals.get(requestId);
  const answer = state.answers.get(requestId);

  const region = useRef<HTMLDivElement>(null);
  const seenWhole = useSeenWhole(region, read && fresh);

  const only = useMemo(() => onlyQuestion(read), [read]);
  const question = useMemo(() => (only === undefined ? questionOf(request) : inFull(only.prompt)), [only, request]);
  const questions = read?.request.detail.kind === "questions" ? read.request.detail.questions : noQuestions;
  const waiting = waitingFor(state, requestId, questions.length > 0);
  const say = useToast();
  const send = useCallback(
    (choice: Choice): boolean => {
      if (isChanging(client.getState())) {
        say(t.update.cannotAnswer);
        return false;
      }
      const taken = client.answer(requestId, choice, pressedAt());
      if (!taken) {
        onNotTaken();
        return false;
      }
      onWillAnswer?.();
      const reply = client.getState().answers.get(requestId)?.reply;
      given.set(requestId, { question, words: reply === undefined ? null : replyText(reply), at: timeNow() });
      return true;
    },
    [client, requestId, given, question, onNotTaken, onWillAnswer, say],
  );

  const fill = useCallback((index: number, draft: Draft) => onFill((was) => ({ ...was, drafts: questions.map((_, i) => (i === index ? draft : (was.drafts[i] ?? emptyDraft))) })), [questions, onFill]);
  const pick = useCallback((label: string) => void send({ answer: "reply", replies: [{ chosen: [label] }] }), [send]);
  const fields = useMemo(() => ({ drafts, missing: tried ? unanswered(questions, drafts) : [], onChange: fill }), [questions, drafts, tried, fill]);
  const direct = useMemo(() => (only === undefined ? undefined : { ready: seenWhole, waitingId: `${id}-waits`, onPick: pick }), [only, seenWhole, id, pick]);

  const { takes } = field;
  useEffect(
    () =>
      takes(requestId, (text) => {
        if (isChanging(client.getState())) return t.update.cannotSend;
        if (!seenWhole) return waiting;
        if (codePoints(text) > NOTE_MAX) return t.conversation.tooLongAnswer(NOTE_MAX.toLocaleString(t.locale));
        return send({ answer: "reply", replies: [{ chosen: [], ownWords: text }] }) ? null : t.conversation.answerAgain;
      }),
    [client, takes, requestId, seenWhole, waiting, send],
  );

  const choose = (choice: Exclude<Approving | Refusing, "denyWithNote">) => {
    if (choice !== "reply") return void send({ answer: choice });
    onFill((was) => ({ ...was, tried: true }));
    const [first] = unanswered(questions, drafts);
    if (first === undefined) send({ answer: "reply", replies: repliesOf(questions, drafts) });
    else region.current?.querySelectorAll("fieldset")[first]?.querySelector<HTMLElement>("input, textarea")?.focus();
  };

  if (read === undefined) {
    return (
      <>
        <Title id={id} text={questionOf(request)} />
        {refusal === undefined ? (
          <p className="letter-status fb-text-hint" role="status">
            {t.request.loading}
          </p>
        ) : (
          <div className="letter-status">
            <p className="fb-text-hint danger" role="status">
              {t.request.notRead(refusalText(refusal))}
            </p>
            <div className="answers">
              <button type="button" className="answer fb-text-strong" onClick={() => client.readRequest(requestId)}>
                {t.request.retry}
              </button>
            </div>
          </div>
        )}
      </>
    );
  }
  const machine = <Said>{t.request.machine(isolate(displayName(read.request.machine)))}</Said>;
  const approves = offeredAnswers(read.request).approvals.length > 0;
  const open = answer === undefined || (answer.status === "failed" && answer.refusal !== "requestEnded" && answer.refusal !== "notFound");
  return (
    <>
      {/* Over the request and not under it: a letter is held by its foot, and this comes and goes with the connection. */}
      {open && approves && !seenWhole && (
        <p id={`${id}-waits`} className="letter-status fb-text-note">
          {waiting}
        </p>
      )}
      <div ref={region} className="request-detail" role="group" tabIndex={0} aria-label={t.request.detail(spokenName(bot))}>
        {only === undefined ? (
          <>
            <Title id={id} text={questionOf(request)} />
            {request.kind !== "questions" && (
              <p className="wraps">
                <span className="claims-by fb-text-note">{t.request.says(isolate(bot.name))}</span> <Said className="fb-text-body">{inFull(request.summary)}</Said>
              </p>
            )}
          </>
        ) : (
          <>
            <p className="letter-topic fb-text-note">
              {!isBlank(only.header) && <Said>{inFull(only.header)}</Said>}
              {machine}
            </p>
            <Title id={id} text={only.prompt} bots />
          </>
        )}
        <RequestDetailView request={read.request} botName={bot.name} questions={fields} direct={open ? direct : undefined} />
        {only === undefined && <p className="letter-machine fb-text-note">{machine}</p>}
      </div>
      {answer?.status === "failed" && (
        <p className="letter-status fb-text-hint danger" role="status">
          {t.request.notAnswered(refusalText(answer.refusal))}
        </p>
      )}
      {open && (
        <Answers
          read={read}
          about={`${requestId} ${text ?? ""}`}
          botName={bot.name}
          ready={seenWhole}
          waitingId={`${id}-waits`}
          direct={only !== undefined}
          onWords={only?.ownWords === true ? () => field.choose(answerTo(bot, only, requestId)) : undefined}
          onChoose={choose}
          note={note}
          noting={noting}
          onNote={(next) => onFill((was) => ({ ...was, note: next }))}
          onNoting={(on) => onFill((was) => ({ ...was, noting: on }))}
          onSendNote={(text) => send({ answer: "denyWithNote", note: text })}
        />
      )}
    </>
  );
}

/** The answers the request takes, in the service's order: the approvals, then the refusals. */
function Answers({
  read,
  about,
  botName,
  ready,
  waitingId,
  direct,
  onWords,
  onChoose,
  note,
  noting,
  onNote,
  onNoting,
  onSendNote,
}: {
  read: RequestDetailRead;
  /** The request and all of what it asks: a refusal that waits for its second press is of this, and of nothing else. */
  about: string;
  botName: string;
  /** The owner had the whole request on screen. */
  ready: boolean;
  /** What says what an approval still waits for. */
  waitingId: string;
  /** The question has its answers beside it: there is nothing to send. */
  direct: boolean;
  /** Set when the question takes the owner's words, which they write in the conversation's field. */
  onWords: (() => void) | undefined;
  onChoose: (choice: Exclude<Approving | Refusing, "denyWithNote">) => void;
  /** The note as the owner left it. */
  note: string;
  /** They write it now. */
  noting: boolean;
  onNote: (note: string) => void;
  onNoting: (noting: boolean) => void;
  onSendNote: (note: string) => void;
}) {
  const id = useId();
  const noteButton = useRef<HTMLButtonElement>(null);
  const { approvals, refusals } = offeredAnswers(read.request);
  if (noting) {
    return (
      // A key, so that all of one goes as the other comes. Button by button, the log would be shorter for a moment, and the browser would scroll it.
      <div key="note" className="note">
        <label htmlFor={id} className="fb-text-note wraps">
          {t.request.note(isolate(botName))}
        </label>
        <textarea id={id} className="own-words fb-text-body" rows={3} maxLength={NOTE_MAX} autoFocus value={note} onChange={(e) => onNote(e.target.value)} />
        <div className="answers">
          <Confirm
            className="answer fb-text-strong"
            of={`${about} ${note}`}
            says={t.request.sendNote}
            does={t.request.does.denyWithNote}
            disabled={isBlank(note)}
            onConfirm={() => onSendNote(note.trim())}
          />
          <button
            type="button"
            className="answer fb-text-strong"
            onClick={() => {
              onNoting(false);
              requestAnimationFrame(() => noteButton.current?.focus());
            }}
          >
            {t.request.noNote}
          </button>
        </div>
      </div>
    );
  }
  const waits = approvals.length > 0 && !ready;
  // Beside a question's own answers, leaving it or stopping the task is another kind of thing.
  const { detail } = read.request;
  const asks = detail.kind === "questions";
  // With no option to press, writing is the answer.
  const wordsAlone = detail.kind === "questions" && detail.questions[0]?.options.length === 0;
  const refuses = asks ? "answer-aside fb-text-hint" : "answer fb-text-strong";
  const sends = direct ? [] : approvals;
  return (
    <div key="answers" className="answers" role="group" aria-label={t.request.answers}>
      {sends.map((approval) => (
        <button key={approval} type="button" className="answer answer-approves fb-text-strong" disabled={!ready} aria-describedby={waits ? waitingId : undefined} onClick={() => onChoose(approval)}>
          {t.request.approve[approval]}
        </button>
      ))}
      {onWords && (
        <button type="button" className={wordsAlone ? "answer fb-text-strong" : "answer-aside fb-text-hint"} onClick={onWords}>
          {t.request.inWords}
        </button>
      )}
      {/* The one that takes a note only opens it: what is sent from there asks first. */}
      {refusals.map((refusal) =>
        refusal === "denyWithNote" ? (
          <button key={refusal} type="button" ref={noteButton} className={refuses} onClick={() => onNoting(true)}>
            {t.request.refuse[refusal]}
          </button>
        ) : (
          <Confirm
            key={refusal}
            className={refuses}
            of={about}
            says={t.request.refuse[refusal]}
            does={t.request.does[refusal]}
            onConfirm={() => onChoose(refusal)}
          />
        ),
      )}
    </div>
  );
}
