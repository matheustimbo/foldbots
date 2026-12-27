// A page over the list, or beside it: its floating frosted header, scrollable body, and floating footer CTA.
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { Icon } from "./Icon.tsx";
import { motion } from "./motion.ts";

export interface PageProps {
  title: string;
  /** Optional 32 px bot face shown beside the page title (e.g. Escolher a pasta). */
  face?: ReactNode;
  /** Under the title, while something goes on. */
  under?: string | undefined;
  /** What the arrow says. */
  back: string;
  /** Null: what is above is beside it, and there is no arrow. */
  onBack: (() => void) | null;
  /** At the end of the header. */
  aside?: ReactNode;
  foot?: ReactNode;
  /** What the app says above everything, such as a lost connection. */
  notice?: ReactNode;
  /** The focus goes to the title as the page opens, unless something in it takes the focus. */
  focused?: boolean;
  /** Accent tint CSS value (e.g. bot paint variable) for primary actions and focus cues. */
  tint?: string | undefined;
  className?: string;
  pageRef?: Ref<HTMLElement>;
  scroll?: Ref<HTMLDivElement>;
  /** A key pressed anywhere in it. */
  onKeyDown?: ((e: KeyboardEvent<HTMLElement>) => void) | undefined;
  children: ReactNode;
}

export function Page({
  title,
  face,
  under,
  back,
  onBack,
  aside,
  foot,
  notice,
  focused = true,
  tint,
  className = "",
  pageRef,
  scroll,
  onKeyDown,
  children,
}: PageProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [first] = useState(focused);
  useEffect(() => {
    if (first) heading.current?.focus({ preventScroll: true });
  }, [first]);
  useEffect(() => {
    const anim = motion(
      body.current,
      [
        { opacity: 0.25, transform: "translateX(21px)" },
        { opacity: 1, transform: "none" },
      ],
      245,
    );
    return () => anim?.cancel();
  }, []);
  const hasFoot = foot !== undefined && foot !== null && foot !== false;
  return (
    <section
      ref={pageRef}
      className={`page ${className}${hasFoot ? " has-foot" : ""}`}
      data-talk="channel"
      style={tint === undefined ? undefined : ({ "--tint": tint } as CSSProperties)}
      aria-label={title}
      onKeyDown={onKeyDown}
    >
      <header className="conversation-header page-header top">
        {onBack !== null ? (
          <button type="button" className="round glass" onClick={onBack} aria-label={back}>
            <Icon name="chevronLeft" size={22} stroke={1.9} />
          </button>
        ) : (
          <span className="space" aria-hidden="true" />
        )}
        <span className="conversation-title page-title">
          <h1 ref={heading} tabIndex={-1} className="fb-text-title wraps">
            {face}
            <span>{title}</span>
          </h1>
          <span className={under === undefined ? "visually-hidden" : "page-under fb-text-situation"} role="status">
            {under}
          </span>
        </span>
        {aside ?? <span className="space" aria-hidden="true" />}
      </header>
      <div className="page-scroll" ref={scroll} tabIndex={scroll === undefined ? undefined : -1}>
        <div ref={body} className="page-body">
          {notice}
          {children}
        </div>
      </div>
      {hasFoot && <div className="page-foot bottom">{foot}</div>}
    </section>
  );
}
