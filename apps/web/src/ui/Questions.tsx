// A bot's questions as fields: the options it gave, and the owner's own words where it takes them.
import { isBlank, type Question, type QuestionReply } from "@foldbots/client-contract";
import { useId } from "react";
import { t } from "../i18n/index.ts";
import { Said, inFull } from "./text.tsx";

/** What the owner has filled in for one question. */
export interface Draft {
  /** Labels of the options chosen, in the order the question lists them. */
  readonly chosen: readonly string[];
  readonly ownWords: string;
}

export const emptyDraft: Draft = { chosen: [], ownWords: "" };
/** The contract's bound for the owner's words, in code points. The field counts UTF-16 units, which are never fewer. */
export const NOTE_MAX = 4_000;

const isEmpty = (draft: Draft) => draft.chosen.length === 0 && isBlank(draft.ownWords);

/** The questions that must be answered and are not. */
export const unanswered = (questions: readonly Question[], drafts: readonly Draft[]): number[] =>
  questions.flatMap((q, i) => (q.required && isEmpty(drafts[i] ?? emptyDraft) ? [i] : []));

/** One reply per question, in order. */
export const repliesOf = (questions: readonly Question[], drafts: readonly Draft[]): QuestionReply[] =>
  questions.map((_, i) => {
    const { chosen, ownWords } = drafts[i] ?? emptyDraft;
    return { chosen, ...(isBlank(ownWords) ? {} : { ownWords: ownWords.trim() }) };
  });

/** The answers of a letter's only question. Choosing one sends it. */
export function DirectAnswers({
  question: { options },
  recommended,
  ready,
  waitingId,
  onPick,
}: {
  question: Question;
  recommended: string | null;
  ready: boolean;
  waitingId: string;
  onPick: (label: string) => void;
}) {
  if (options.length === 0) return null;
  return (
    <div className="answers" role="group" aria-label={t.request.answers} data-acts="">
      {options.map(({ label, description }) => (
        <button
          key={label}
          type="button"
          className={label === recommended ? "answer answer-approves answer-recommended" : "answer answer-approves"}
          disabled={!ready}
          aria-describedby={ready ? undefined : waitingId}
          onClick={() => onPick(label)}
        >
          <Said className="fb-text-strong">{inFull(label)}</Said>
          {label === recommended && <span className="visually-hidden">, {t.request.recommended}</span>}
          {description !== "" && <Said className="fb-text-note">{inFull(description)}</Said>}
        </button>
      ))}
    </div>
  );
}

export function QuestionFields({
  question,
  recommended,
  draft = emptyDraft,
  missing,
  onChange,
}: {
  question: Question;
  /** The label of the option the bot recommends. One the question does not have marks nothing. */
  recommended: string | null;
  draft: Draft | undefined;
  missing: boolean;
  onChange: (draft: Draft) => void;
}) {
  const id = useId();
  const { header, prompt, options, multiple, ownWords, required } = question;
  const toggle = (label: string, on: boolean) => {
    const wanted = (l: string) => (l === label ? on : multiple && draft.chosen.includes(l));
    onChange({ ...draft, chosen: options.map((o) => o.label).filter(wanted) });
  };
  const hints = [options.length > 0 && (multiple ? t.request.many : t.request.one), !required && t.request.optional].filter((h) => h !== false);
  return (
    <fieldset className="question" aria-describedby={missing ? `${id}-hint ${id}-missing` : `${id}-hint`}>
      <legend>
        <Said className="fb-text-note">{inFull(header)}</Said>
        <Said className="fb-text-strong">{inFull(prompt)}</Said>
      </legend>
      <p id={`${id}-hint`} className="quiet fb-text-note">
        {hints.join(". ")}
      </p>
      {options.map(({ label, description }) => {
        const on = draft.chosen.includes(label);
        return (
          <label key={label} className={on ? "option option-on" : "option"}>
            <input type={multiple ? "checkbox" : "radio"} name={id} checked={on} onChange={(e) => toggle(label, e.target.checked)} />
            <span className="option-text">
              <Said className="fb-text-body">{inFull(label)}</Said>
              {label === recommended && <span className="quiet fb-text-note">{t.request.recommended}</span>}
              {description !== "" && <Said className="quiet fb-text-note">{inFull(description)}</Said>}
            </span>
          </label>
        );
      })}
      {!multiple && !required && draft.chosen.length > 0 && (
        <button type="button" className="link fb-text-note" onClick={() => onChange({ ...draft, chosen: [] })}>
          {t.request.clear}
        </button>
      )}
      {ownWords && (
        <textarea
          className="own-words fb-text-body"
          rows={1}
          maxLength={NOTE_MAX}
          aria-label={t.request.ownWordsLabel(inFull(prompt))}
          placeholder={t.request.ownWords}
          value={draft.ownWords}
          onChange={(e) => onChange({ ...draft, ownWords: e.target.value })}
        />
      )}
      {missing && (
        <p id={`${id}-missing`} className="fb-text-note danger" role="alert">
          {t.request.mustAnswer}
        </p>
      )}
    </fieldset>
  );
}
