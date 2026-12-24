// A small letter of the app's own: how a device gets in, a link, what a removal leaves to look at.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { t } from "../i18n/index.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { useToast } from "./toast.ts";

export interface CardProps {
  icon?: IconName;
  /** In the place of the icon. */
  sign?: ReactNode;
  head: ReactNode;
  /** At the end of the head. */
  aside?: ReactNode;
  says: ReactNode;
  /** Something is wrong, and not only over. */
  wrong?: boolean;
  /** Said in passing: its sentence is small. */
  brief?: boolean;
  className?: string;
  ref?: Ref<HTMLElement>;
  /** The focus goes to its sentence as it comes, so a screen reader reads it. */
  focused?: boolean;
  onKeyDown?: (e: KeyboardEvent) => void;
  children: ReactNode;
}

export function Card({ icon, sign, head, aside, says, wrong = false, brief = false, className = "", ref, focused = false, onKeyDown, children }: CardProps) {
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focused) title.current?.focus({ preventScroll: true });
  }, [focused]);
  return (
    <article ref={ref} tabIndex={ref === undefined ? undefined : -1} onKeyDown={onKeyDown} className={`letter card ${wrong ? "letter-stopped " : ""}${brief ? "letter-answered " : ""}${className}`}>
      <div className="letter-head fb-text-note-strong">
        {icon === undefined ? sign : <Icon name={icon} size={17} stroke={1.9} />}
        <span className="wraps">{head}</span>
        {aside !== undefined && <span className="card-aside fb-text-note">{aside}</span>}
      </div>
      <h2 ref={title} tabIndex={-1} className={`letter-question wraps ${brief ? "fb-text-answered" : "fb-text-question"}`}>
        {says}
      </h2>
      {children}
    </article>
  );
}

export const Dots = () => (
  <span className="dots" aria-hidden="true">
    <i />
    <i />
    <i />
  </span>
);

/** Something that went wrong, beside its sign. */
export const Wrong = ({ id, live = true, children }: { id?: string; live?: boolean; children: ReactNode }) => (
  <p id={id} className="wrong fb-text-hint-strong" role={live ? "alert" : undefined}>
    <Icon name="stop" size={17} stroke={1.9} />
    <span className="wraps">{children}</span>
  </p>
);

/** What is left of a time, as a ring. `part`: from 0 to 1. */
export const TimeRing = ({ part }: { part: number }) => (
  <svg className="icon" width="15" height="15" viewBox="0 0 15 15" fill="none" strokeWidth="2" aria-hidden="true" focusable="false">
    <circle className="ring-track" cx="7.5" cy="7.5" r="5.8" />
    <circle cx="7.5" cy="7.5" r="5.8" pathLength={1} strokeDasharray={`${Math.min(1, part)} 1`} transform="rotate(-90 7.5 7.5)" stroke="currentColor" />
  </svg>
);

/** How long the button says that it copied, in ms. */
const COPIED_MS = 2200;

/** `text` as the box shows it, and what copies `value`. */
export function CopyBox({ text, value = text, copied, code = false }: { text: string; value?: string; /** What the page says then. */ copied: string; code?: boolean }) {
  const say = useToast();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const over = setTimeout(() => setDone(false), COPIED_MS);
    return () => clearTimeout(over);
  }, [done]);
  const copy = () =>
    navigator.clipboard.writeText(value).then(
      () => {
        setDone(true);
        say(copied);
      },
      () => say(t.copy.failed),
    );
  return (
    <div className="copy-box">
      {code ? <code className="wraps fb-text-hint-strong">{text}</code> : <span className="fb-text-hint ellipsis">{text}</span>}
      <button type="button" className="copy fb-text-strong" onClick={() => void copy()}>
        {done ? t.copy.copied : t.copy.copy}
      </button>
    </div>
  );
}
