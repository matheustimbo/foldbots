// The buttons that act on one letter, or on one message that was not sent. While they are not armed (steady.ts), one
// button stands in their place, which only brings them back. They keep their room, so nothing moves with it.
import { useContext, useLayoutEffect, useRef, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { ArmsContext } from "./steady.ts";

export function Acts({
  of,
  className,
  label,
  came = t.arms.came,
  children,
}: {
  /** The request, or the message. */
  of: string;
  className: string;
  label?: string;
  /** What the button says when these came by themselves. */
  came?: string;
  children: ReactNode;
}) {
  const { unarmed, rearm } = useContext(ArmsContext);
  const why = unarmed.get(of);
  const instead = useRef<HTMLButtonElement>(null);
  // The focus was on a button that is there no more. A field of the letter keeps it.
  useLayoutEffect(() => {
    const held = document.activeElement;
    if (why !== undefined && held?.matches("[data-acts] button") && held.closest(".letter, .message")?.contains(instead.current)) instead.current?.focus({ preventScroll: true });
  }, [why]);
  return (
    <div className={className} role="group" aria-label={label} data-acts="" data-unarmed={why}>
      {children}
      {why !== undefined && (
        <button
          ref={instead}
          type="button"
          className="rearm fb-text-hint"
          onClick={(e) => {
            // It goes, and the focus stays with what it was about.
            e.currentTarget.closest<HTMLElement>("[tabindex]")?.focus({ preventScroll: true });
            rearm(of);
          }}
        >
          {why === "moved" && <span>{t.arms.moved}</span>}
          <span className="rearm-does">{why === "moved" ? t.arms.rearm : came}</span>
        </button>
      )}
    </div>
  );
}
