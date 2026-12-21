// A permission request, shown generically in the bot's own voice (card A, "Fala do bot"): the
// balloon takes the bot's color, and its tip points at the bot.
import type { CSSProperties } from "react";
import { useEffect, useId, useRef } from "react";
import type { Decision } from "@foldbots/client-contract";
import { retryable, type BotColor, type BotProfile, type TimedAuthorization } from "../core/gaps.ts";
import type { Answer } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Icon } from "./Icon.tsx";
import { Said, isolate } from "./text.tsx";
import { clockTime, shortTime } from "./time.ts";

export const botStyle = (color: BotColor) =>
  ({ "--bot": `var(--fb-bot-${color})`, "--bot-balloon": `var(--fb-bot-${color}-balloon)` }) as CSSProperties;

/** The home list's card: one per bot with requests pending at the service. */
export function RequestRow({
  bot,
  pending,
  answer,
  unread,
  selected,
  onOpen,
}: {
  bot: BotProfile;
  pending: readonly TimedAuthorization[];
  /** The owner's answer to the first of them, if any. */
  answer: Answer | undefined;
  unread: number;
  selected: boolean;
  onOpen: () => void;
}) {
  const first = pending[0];
  if (first === undefined) return null;
  return (
    <li className="request-row" style={botStyle(bot.color)}>
      <span className="request-row-avatar">
        <Avatar botId={bot.botId} name={bot.name} color={bot.color} activity={bot.activity} size={48} />
      </span>
      <button type="button" className="request-row-balloon" aria-current={selected ? "page" : undefined} onClick={onOpen}>
        <span className="balloon-tip balloon-tip-left" aria-hidden="true" />
        <span className="request-row-top">
          <Said className="fb-text-request-name">{bot.name}</Said>
          <UnreadBadge count={unread} />
          <time className="fb-text-meta muted push" dateTime={first.at}>
            {shortTime(first.at)}
          </time>
        </span>
        <Said className="fb-text-request-preview ellipsis">{first.pending.summary}</Said>
        <span className="request-row-kind">
          <span className="fb-text-request-kind">{answer === undefined ? t.request.kind(pending.length) : answerText(answer)}</span>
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
        {count}
      </span>
      <span className="visually-hidden">{t.home.unreadLabel(count)}</span>
    </span>
  );
}

/** The card in the conversation. On a phone it opens the sheet; on a desktop it holds the actions. */
export function RequestCard({
  bot,
  request,
  answer,
  inlineActions,
  onOpen,
  onAnswer,
  onRetry,
}: {
  bot: BotProfile;
  request: TimedAuthorization;
  answer: Answer | undefined;
  inlineActions: boolean;
  onOpen: () => void;
  onAnswer: (decision: Decision) => void;
  onRetry: () => void;
}) {
  const titleId = useId();
  const ref = useRef<HTMLElement>(null);
  const answered = answer !== undefined;
  const wasAnswered = useRef(answered);
  // Answering removes the buttons, and the sheet that held them closes. When that leaves focus
  // nowhere, it lands on this card, which now says where the answer stands.
  useEffect(() => {
    if (answered && !wasAnswered.current && (document.activeElement === null || document.activeElement === document.body)) {
      ref.current?.focus();
    }
    wasAnswered.current = answered;
  }, [answered]);
  return (
    <section ref={ref} tabIndex={-1} className="request-card" style={botStyle(bot.color)} aria-labelledby={titleId}>
      <header className="request-card-header">
        <Avatar botId={bot.botId} name={bot.name} color={bot.color} activity={bot.activity} size={36} />
        <span className="fb-text-message-name wraps">{t.request.asks(isolate(bot.name))}</span>
      </header>
      <div className="request-card-balloon">
        <span className="balloon-tip balloon-tip-up" aria-hidden="true" />
        <Said as="h3" id={titleId} className="fb-text-request-title">
          {request.pending.summary}
        </Said>
        {answer !== undefined ? (
          <AnswerStatus answer={answer} onRetry={onRetry} />
        ) : inlineActions ? (
          <div className="request-actions-inline">
            <button type="button" className="button fb-text-button button-primary" onClick={() => onAnswer("approve")}>
              {t.request.approve}
            </button>
            <button type="button" className="button fb-text-button button-secondary" onClick={() => onAnswer("deny")}>
              {t.request.deny}
            </button>
          </div>
        ) : (
          <div className="request-card-footer">
            <button type="button" className="link fb-text-link" onClick={onOpen} aria-haspopup="dialog">
              {t.request.seeAnswers}
              <Icon name="arrowRight" size={21} />
            </button>
            <time className="fb-text-meta muted" dateTime={request.at}>
              {clockTime(request.at)}
            </time>
          </div>
        )}
      </div>
    </section>
  );
}

const answerText = (answer: Answer): string => {
  switch (answer.status) {
    case "sending":
      return t.request.sending;
    case "accepted":
      return t.request.answered(answer.decision === "approve");
    case "failed":
      return t.request.notAnswered(t.refusal[answer.refusal]);
  }
};

function AnswerStatus({ answer, onRetry }: { answer: Answer; onRetry: () => void }) {
  return (
    <div className="answer-status">
      <p className="fb-text-status" role="status">
        {answerText(answer)}
      </p>
      {answer.status === "failed" && retryable(answer.refusal) && (
        <button type="button" className="button fb-text-button button-secondary" onClick={onRetry}>
          {t.request.retry}
        </button>
      )}
    </div>
  );
}

/** The phone's sheet with the answers. A modal dialog: focus stays inside, Escape closes it. */
export function RequestSheet({
  bot,
  request,
  onAnswer,
  onClose,
}: {
  bot: BotProfile;
  request: TimedAuthorization;
  onAnswer: (decision: Decision) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const dialog = ref.current;
    if (dialog === null) return;
    if (!dialog.open) dialog.showModal();
    return () => {
      dialog.close();
    };
  }, []);
  const answerAndClose = (decision: Decision) => {
    onAnswer(decision);
    onClose();
  };
  return (
    <dialog
      ref={ref}
      className="sheet"
      style={botStyle(bot.color)}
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
          <Avatar botId={bot.botId} name={bot.name} color={bot.color} activity={bot.activity} size={48} />
          <span className="fb-text-request-name wraps">{t.request.asks(isolate(bot.name))}</span>
          <button type="button" className="icon-button push" onClick={onClose} aria-label={t.request.close}>
            <Icon name="close" />
          </button>
        </header>
        {/* The whole request is readable before the answers: a long one scrolls here, by touch or keyboard. */}
        <div className="sheet-summary" tabIndex={0}>
          <Said as="h2" id={titleId} className="fb-text-sheet-title">
            {request.pending.summary}
          </Said>
        </div>
        <div className="sheet-actions">
          <button type="button" className="button fb-text-button button-primary button-tall" onClick={() => answerAndClose("approve")}>
            {t.request.approve}
          </button>
          <button type="button" className="button fb-text-button button-secondary" onClick={() => answerAndClose("deny")}>
            {t.request.deny}
          </button>
        </div>
      </div>
    </dialog>
  );
}
