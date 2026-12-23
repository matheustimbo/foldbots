// What cannot be taken back asks at the first press, in its own place, and is done at a second one on the same button. A
// nervous double tap is one press: the second counts only `ARM_MS` after the question was on screen (still.ts). When the
// button moves, or anything that the question says changes, the question is withdrawn. Nothing here runs out while the
// owner reads.
import { useEffect, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useStill, type Still } from "./still.ts";

export const ARM_MS = 500;

/** What goes on the button. */
export interface SecondPress {
  readonly ref: Still["ref"];
  readonly onClick: (e: MouseEvent) => void;
  readonly onKeyDown: (e: KeyboardEvent) => void;
}

/** `of`: what the question that is on screen is about, or null while there is none. */
export function useSecondPress(of: string | null, on: { readonly ask: () => void; readonly confirm: () => void; readonly withdraw: () => void }): SecondPress {
  const { ref, saw } = useStill(of, ARM_MS, (el) => {
    on.withdraw();
    // "Cancelar" goes, and must not take the focus with it.
    if (el.parentElement?.contains(document.activeElement)) el.focus({ preventScroll: true });
  });
  return {
    ref,
    onKeyDown: (e) => {
      if (e.repeat) e.preventDefault(); // a held key presses once
    },
    onClick: (e) => {
      if (of === null) on.ask();
      else if (saw(e)) on.confirm();
    },
  };
}

export interface Asking {
  readonly asks: boolean;
  /** It asked, and no longer does: nothing was done. */
  readonly withdrawn: boolean;
  readonly button: SecondPress;
  /** The owner goes on without it. */
  readonly stop: () => void;
  /** They said so, and the button that asked takes the focus. */
  readonly cancel: () => void;
}

/** A button that asks. `about`: all that its question says. */
export function useAsking(about: string, { onAsk, onConfirm }: { readonly onAsk?: () => void; readonly onConfirm: () => void }): Asking {
  const [asked, setAsked] = useState<string | null>(null);
  const [withdrawn, setWithdrawn] = useState(false);
  const asks = asked === about;
  if (asked !== null && !asks) {
    setAsked(null);
    setWithdrawn(true);
  }
  const button = useSecondPress(asks ? about : null, {
    ask: () => {
      onAsk?.();
      setAsked(about);
      setWithdrawn(false);
    },
    confirm: () => {
      setAsked(null);
      onConfirm();
    },
    withdraw: () => {
      setAsked(null);
      setWithdrawn(true);
    },
  });
  useEffect(() => {
    if (!asks) return;
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation(); // it goes back from here, and not from the page too
      setAsked(null);
    };
    document.addEventListener("keydown", key, true);
    return () => document.removeEventListener("keydown", key, true);
  }, [asks]);
  return {
    asks,
    withdrawn,
    button,
    stop: () => setAsked(null),
    cancel: () => {
      setAsked(null);
      button.ref.current?.focus({ preventScroll: true });
    },
  };
}
