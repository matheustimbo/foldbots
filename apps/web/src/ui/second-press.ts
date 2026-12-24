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

/**
 * `of`: what the question that is on screen is about, or null while there is none. `first`: what the button does before it
 * asks, for one that does something else at times: a press on what it was a moment ago does nothing. Null: it is always the same.
 */
export function useSecondPress(of: string | null, on: { readonly ask: () => void; readonly confirm: () => void; readonly withdraw: () => void }, first: string | null = null): SecondPress {
  const { ref, saw } = useStill(of ?? first, ARM_MS, (el) => {
    if (of === null) return;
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
      if (of === null) {
        if (first === null || saw(e)) on.ask();
      }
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

/** A button that asks. `about`: all that its question says, or null when there is nothing to ask and the first press does it. */
export function useAsking(about: string | null, { onAsk, onConfirm }: { readonly onAsk?: () => void; readonly onConfirm: () => void }, first: string | null = null): Asking {
  const [asked, setAsked] = useState<string | null>(null);
  const [withdrawn, setWithdrawn] = useState(false);
  const asks = asked !== null && asked === about;
  if (asked !== null && !asks) {
    setAsked(null);
    setWithdrawn(true);
  }
  const ask = () => {
    if (about === null) {
      onConfirm();
      return;
    }
    onAsk?.();
    setAsked(about);
    setWithdrawn(false);
  };
  const confirm = () => {
    setAsked(null);
    onConfirm();
  };
  const withdraw = () => {
    setAsked(null);
    setWithdrawn(true);
  };
  const button = useSecondPress(asks ? about : null, { ask, confirm, withdraw }, first);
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
