// A page over the list, or beside it: its header, what scrolls, and what stays at its foot.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { Icon } from "./Icon.tsx";

export interface PageProps {
  title: string;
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
  className?: string;
  scroll?: Ref<HTMLDivElement>;
  /** A key pressed anywhere in it. */
  onKeyDown?: ((e: KeyboardEvent<HTMLElement>) => void) | undefined;
  children: ReactNode;
}

export function Page({ title, under, back, onBack, aside, foot, notice, focused = true, className = "", scroll, onKeyDown, children }: PageProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  const [first] = useState(focused);
  useEffect(() => {
    if (first) heading.current?.focus({ preventScroll: true });
  }, [first]);
  return (
    <section className={`page ${className}`} data-talk="channel" aria-label={title} onKeyDown={onKeyDown}>
      <header className="conversation-header page-header">
        {onBack !== null && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={back}>
            <Icon name="arrowLeft" size={23} />
          </button>
        )}
        <span className="conversation-title">
          <h1 ref={heading} tabIndex={-1} className="fb-text-title wraps">
            {title}
          </h1>
          <span className={under === undefined ? "visually-hidden" : "page-under fb-text-situation"} role="status">
            {under}
          </span>
        </span>
        {aside}
      </header>
      <div className="page-scroll" ref={scroll} tabIndex={scroll === undefined ? undefined : -1}>
        {notice}
        {children}
      </div>
      {foot !== undefined && foot !== null && foot !== false && <div className="page-foot">{foot}</div>}
    </section>
  );
}
