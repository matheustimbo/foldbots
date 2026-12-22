// The whole of what a request asks, by kind. Facts, which the service checked, stand on their own;
// what the bot says of itself stands under the bot's name. Nothing is cut, and every character
// that could hide or reorder the rest is written out.
import type { BotRequest } from "@foldbots/client-contract";
import { memo, useId, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { Icon } from "./Icon.tsx";
import { DirectAnswers, QuestionFields, type Draft } from "./Questions.tsx";
import { Exact, Said, inFull, isolate } from "./text.tsx";

export interface QuestionDrafts {
  readonly drafts: readonly Draft[];
  /** Questions that must be answered and are not, once the owner tried to send. */
  readonly missing: readonly number[];
  readonly onChange: (index: number, draft: Draft) => void;
}

/** A question whose answers send themselves: the letter says the question, and here are its answers. */
export interface DirectAnswer {
  readonly ready: boolean;
  /** The element that says what the answers still wait for. */
  readonly waitingId: string;
  readonly onPick: (label: string) => void;
}

/** Drawn once per read, and when the owner fills in an answer: a request can hold 80 paths, and a bot that writes renders its card 20 times a second. */
export const RequestDetailView = memo(function RequestDetailView({ request, botName, questions, direct }: { request: BotRequest; botName: string; questions: QuestionDrafts; direct?: DirectAnswer | undefined }) {
  const { detail, reason, recommended } = request;
  const { claims } = t.request;
  const why = reason !== null && ([claims.reason, <Said key="reason">{inFull(reason)}</Said>] as const);
  switch (detail.kind) {
    case "runCommand":
      return (
        <>
          <Facts heading={t.request.command}>
            <div className="fact-box">
              <Exact>{detail.command}</Exact>
            </div>
          </Facts>
          <Claims
            botName={botName}
            rows={[
              detail.directory !== null && [claims.directory, <Exact key="directory">{detail.directory}</Exact>],
              detail.destination.length > 0 && [
                claims.destination,
                <ul key="destination" className="destination">
                  {detail.destination.map((part, i) => (
                    <li key={i}>
                      <Exact>{part}</Exact>
                    </li>
                  ))}
                </ul>,
              ],
              why,
            ]}
          />
        </>
      );
    case "readFiles":
      return (
        <>
          <Facts heading={t.request.reads(detail.paths.length)}>
            <ul className="files">
              {detail.paths.map((path, i) => (
                <li key={i} className="fact-box file">
                  <Icon name="file" size={17} />
                  <Exact>{path}</Exact>
                </li>
              ))}
            </ul>
          </Facts>
          <Claims botName={botName} rows={[why]} />
        </>
      );
    case "changeFiles":
      return (
        <>
          <Facts heading={t.request.changes(detail.files.length)}>
            <ul className="files">
              {detail.files.map(({ path, added, removed }, i) => (
                <li key={i} className="fact-box file">
                  <Icon name="file" size={17} />
                  <Exact>{path}</Exact>
                  <span className="file-lines fb-text-command" aria-hidden="true">
                    <span className="added">+{added}</span> <span className="removed">−{removed}</span>
                  </span>
                  <span className="visually-hidden">{t.request.lines(added, removed)}</span>
                </li>
              ))}
            </ul>
          </Facts>
          <Claims botName={botName} rows={[why]} />
        </>
      );
    case "appPermission":
    case "appAccess":
      return (
        <Claims
          botName={botName}
          rows={[
            [claims.app, detail.app === null ? <span className="quiet">{t.request.noApp}</span> : <Said>{inFull(detail.app)}</Said>],
            [detail.kind === "appPermission" ? claims.use : claims.access, <Said key="action">{inFull(detail.action)}</Said>],
            why,
          ]}
        />
      );
    case "questions": {
      const [only] = detail.questions;
      if (direct !== undefined && only !== undefined) {
        return (
          <>
            {reason !== null && (
              <Said as="p" className="fb-text-body">
                {inFull(reason)}
              </Said>
            )}
            <DirectAnswers question={only} recommended={recommended?.question === 0 ? recommended.option : null} {...direct} />
          </>
        );
      }
      return (
        <Claims botName={botName} rows={[why]}>
          {detail.questions.map((question, i) => (
            <QuestionFields
              key={i}
              question={question}
              recommended={recommended?.question === i ? recommended.option : null}
              draft={questions.drafts[i]}
              missing={questions.missing.includes(i)}
              onChange={(draft) => questions.onChange(i, draft)}
            />
          ))}
        </Claims>
      );
    }
    case "$unknown":
      return (
        <>
          <p className="fb-text-body">{t.request.unknownKind}</p>
          <Claims botName={botName} rows={[why]} />
        </>
      );
  }
});

/** What the service knows it will run or touch. */
function Facts({ heading, children }: { heading: string; children: ReactNode }) {
  const id = useId();
  return (
    <div role="group" aria-labelledby={id} className="facts">
      <p id={id} className="fb-text-note">
        {heading}
      </p>
      {children}
    </div>
  );
}

/** What only the bot says. `children` come before the rows. */
function Claims({ botName, rows, children }: { botName: string; rows: readonly (readonly [string, ReactNode] | false)[]; children?: ReactNode }) {
  const id = useId();
  const said = rows.filter((row) => row !== false);
  if (said.length === 0 && children === undefined) return null;
  return (
    <div role="group" aria-labelledby={id} className="claims">
      <p id={id} className="claims-by fb-text-note wraps">
        {t.request.says(isolate(botName))}
      </p>
      {children}
      {said.length > 0 && (
        <dl className="fb-text-body">
          {said.map(([label, value]) => (
            <div key={label}>
              <dt className="fb-text-note">{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}
