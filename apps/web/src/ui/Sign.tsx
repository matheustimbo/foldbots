// What a row of the home says of its bot, at its end: always a word, with a paper tag or a ring.
import type { ReactNode } from "react";
import { t } from "../i18n/index.ts";

const marks = {
  question: "M5.4 5.6a2.2 2.2 0 1 1 3.2 2c-.7.4-1 .8-1 1.4M7.6 11.2h.01",
  stopped: "M7.5 3.6v4.6M7.5 11.2h.01",
  finished: "M4.4 7.8l2.3 2.3 4-4.6",
} as const;

export function Sign({ kind, children }: { kind: keyof typeof marks; /** Another word than the sign's own. */ children?: ReactNode }) {
  return (
    <span className={`sign sign-${kind} fb-text-note-strong`}>
      <svg width="15" height="15" viewBox="0 0 15 15" aria-hidden="true" focusable="false">
        <path className="sign-paper" d="M3.5 0H11.5Q15 0 15 3.5V10L10 15H3.5Q0 15 0 11.5V3.5Q0 0 3.5 0Z" />
        <path className="sign-mark" d={marks[kind]} />
      </svg>
      {children ?? t.home[kind]}
    </span>
  );
}

/** At work, with a quarter of the ring drawn: the service does not say how far it is. In line: an empty ring. */
export function Ring({ inLine, children }: { inLine: boolean; children: ReactNode }) {
  return (
    <span className={`sign fb-text-note-strong ${inLine ? "sign-in-line" : "sign-working"}`}>
      <svg width="15" height="15" viewBox="0 0 15 15" fill="none" strokeWidth="2" aria-hidden="true" focusable="false">
        <circle className="ring-track" cx="7.5" cy="7.5" r="5.8" />
        {!inLine && <path d="M7.5 1.7A5.8 5.8 0 0 1 13.3 7.5" stroke="currentColor" strokeLinecap="round" />}
      </svg>
      {children}
    </span>
  );
}
