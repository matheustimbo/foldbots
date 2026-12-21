// A permission request, shown generically in the bot's own voice (card A, "Fala do bot"): the
// balloon takes the bot's color, and its tip points at the bot.
import type { CSSProperties } from "react";
import { useEffect, useId, useRef } from "react";
import type { Decision } from "@foldbots/client-contract";
import type { BotColor, BotProfile, TimedAuthorization } from "../core/gaps.ts";
import type { Answer } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Icon } from "./Icon.tsx";
import { clockTime, shortTime } from "./time.ts";

export const botStyle = (color: BotColor) =>
  ({ "--bot": `var(--fb-bot-${color})`, "--bot-balloon": `var(--fb-bot-${color}-balloon)` }) as CSSProperties;

/** The home list's card: one per bot that waits for the owner. */
export function RequestRow({
  bot,
  waiting,
  unread,
  selected,
  onOpen,
}: {
  bot: BotProfile;
  waiting: readonly TimedAuthorization[];
  unread: number;
  selected: boolean;
  onOpen: () => void;
}) {
  const first = waiting[0];
  if (first === undefined) return null;
  return (
    <li className="request-row" style={botStyle(bot.color)}>
      <span className="request-row-avatar">
        <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={48} />
      </span>
      <button type="button" className="request-row-balloon" aria-current={selected ? "page" : undefined} onClick={onOpen}>
        <span className="balloon-tip balloon-tip-left" aria-hidden="true" />
        <span className="request-row-top">
          <span className="fb-text-request-name">{bot.name}</span>
          <UnreadBadge count={unread} />
          <time className="fb-text-meta muted push" dateTime={first.at}>
            {shortTime(first.at)}
          </time>
        </span>
        <span className="fb-text-request-preview ellipsis">{first.pending.summary}</span>
        <span className="request-row-kind">
          <span className="fb-text-request-kind">{t.request.kind(waiting.length)}</span>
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
}: {
  bot: BotProfile;
  request: TimedAuthorization;
  answer: Answer | undefined;
  inlineActions: boolean;
  onOpen: () => void;
  onAnswer: (decision: Decision) => void;
}) {
  const titleId = useId();
  return (
    <section className="request-card" style={botStyle(bot.color)} aria-labelledby={titleId}>
      <header className="request-card-header">
        <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={36} />
        <span className="fb-text-message-name">{t.request.asks(bot.name)}</span>
      </header>
      <div className="request-card-balloon">
        <span className="balloon-tip balloon-tip-up" aria-hidden="true" />
        <h3 id={titleId} className="fb-text-request-title">
          {request.pending.summary}
        </h3>
        {answer !== undefined ? (
          <AnswerStatus answer={answer} />
        ) : inlineActions ? (
          <div className="request-actions-inline">
            <button type="button" className="button button-primary" onClick={() => onAnswer("approve")}>
              {t.request.approve}
            </button>
            <button type="button" className="button button-secondary" onClick={() => onAnswer("deny")}>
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

function AnswerStatus({ answer }: { answer: Answer }) {
  return (
    <p className="answer-status fb-text-status" role="status">
      {answer.status === "sending" ? t.request.sending : t.request.answered(answer.decision === "approve")}
    </p>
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
          <Avatar name={bot.name} color={bot.color} activity={bot.activity} size={48} />
          <span className="fb-text-request-name">{t.request.asks(bot.name)}</span>
          <button type="button" className="icon-button push" onClick={onClose} aria-label={t.request.close}>
            <Icon name="close" />
          </button>
        </header>
        <h2 id={titleId} className="fb-text-sheet-title">
          {request.pending.summary}
        </h2>
        <div className="sheet-actions">
          <button type="button" className="button button-primary button-tall" onClick={() => answerAndClose("approve")}>
            {t.request.approve}
          </button>
          <button type="button" className="button button-secondary" onClick={() => answerAndClose("deny")}>
            {t.request.deny}
          </button>
        </div>
      </div>
    </dialog>
  );
}
