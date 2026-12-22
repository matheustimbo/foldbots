// The one rule that keeps the owner from doing by accident what cannot be taken back: the control asks first, in its
// own place, and does it only at a second press. That press counts when it began `ANSWER_GUARD_MS` or more after the
// question was on screen, on the same control, which has not moved since and is still about the same thing. A press, a
// key or a Tab to anything else withdraws the question, and the next press is a first one again. Where the focus is
// says nothing: Safari takes it from a button at each press of it.
import { useContext, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type RefObject } from "react";
import { GuardContext } from "./lock.ts";
import { madeAt, onceShown } from "./press.ts";

/** How long the question stays with no answer, in ms. */
export const ASKS_MS = 6000;
/** How long it is said that nothing was done, in ms. */
const TELLS_MS = 4000;

/** A position is a fraction of a pixel: less than this is no move, in px. */
const STILL = 1;

type Box = readonly number[];
/** Where it is on the owner's screen: a phone's keyboard, or a zoom, moves what they see of the page. */
function placeOf(el: Element): Box {
  const { left, top, right, bottom } = el.getBoundingClientRect();
  const { offsetLeft = 0, offsetTop = 0, scale = 1 } = window.visualViewport ?? {};
  return [(left - offsetLeft) * scale, (top - offsetTop) * scale, (right - offsetLeft) * scale, (bottom - offsetTop) * scale];
}
const same = (a: Box, b: Box) => a.every((edge, i) => Math.abs(edge - (b[i] ?? 0)) < STILL);

interface Asked {
  readonly of: string;
  readonly place: Box;
}

export interface Confirming {
  /** `early`: a press does nothing yet. Null: it does not ask. */
  readonly asking: "early" | "ready" | null;
  /** It asked a moment ago, and no longer does: nothing was done. */
  readonly withdrawn: boolean;
  /** They go on the control. */
  readonly control: {
    readonly ref: RefObject<HTMLButtonElement | null>;
    readonly "data-asking": "early" | "ready" | undefined;
    readonly onClick: (e: MouseEvent<HTMLButtonElement>) => void;
    readonly onPointerDown: (e: PointerEvent) => void;
    readonly onMouseDown: (e: MouseEvent) => void;
    readonly onKeyDown: (e: KeyboardEvent) => void;
  };
}

/**
 * `of` says all of what the act is about: when it changes, what was asked is withdrawn. `loses` is asked at each press:
 * with nothing to lose, one is enough.
 */
export function useConfirm(of: string, onConfirm: () => void, loses: () => boolean = () => true): Confirming {
  const least = useContext(GuardContext);
  const ref = useRef<HTMLButtonElement>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  /** What was asked long enough ago, and since when a press on it counts: when it was made, and not when a busy page heard of it. */
  const [ready, setReady] = useState<{ readonly asked: Asked; readonly from: number } | null>(null);
  const [withdrawn, setWithdrawn] = useState(false);
  /** When the press that is being made went down. */
  const down = useRef<number | null>(null);
  if (asked !== null && asked.of !== of) {
    setAsked(null);
    setWithdrawn(true);
  }

  useEffect(() => {
    if (!withdrawn) return;
    const over = setTimeout(() => setWithdrawn(false), TELLS_MS);
    return () => clearTimeout(over);
  }, [withdrawn]);

  useEffect(() => {
    const el = ref.current;
    if (asked === null || el === null) return;
    const withdraw = () => {
      setAsked(null);
      setWithdrawn(true);
    };
    const elsewhere = (e: Event) => {
      if (!(e.target instanceof Node && el.contains(e.target))) withdraw();
    };
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") {
        if (e.key === "Tab") withdraw();
        else elsewhere(e);
        return;
      }
      e.preventDefault();
      e.stopPropagation(); // it goes back from here, and not from the conversation too
      withdraw();
    };
    const look = () => {
      if (same(placeOf(el), asked.place)) frame = requestAnimationFrame(look);
      else withdraw();
    };
    let frame = requestAnimationFrame(look);
    const over = setTimeout(withdraw, ASKS_MS);
    let cancel = onceShown((at) => {
      const enough = setTimeout(() => setReady({ asked, from: at + least }), least);
      cancel = () => clearTimeout(enough);
    });
    document.addEventListener("pointerdown", elsewhere, true);
    document.addEventListener("keydown", key, true);
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(over);
      cancel();
      document.removeEventListener("pointerdown", elsewhere, true);
      document.removeEventListener("keydown", key, true);
    };
  }, [asked, least]);

  const asking = asked === null ? null : ready?.asked === asked ? "ready" : "early";
  return {
    asking,
    withdrawn,
    control: {
      ref,
      "data-asking": asking ?? undefined,
      onPointerDown: (e) => {
        down.current = madeAt(e);
      },
      // Writing goes on: on a phone, the keyboard that closes would move the control.
      onMouseDown: (e) => {
        if (document.activeElement?.matches("input, textarea")) e.preventDefault();
      },
      onKeyDown: (e) => {
        if (e.repeat) e.preventDefault(); // a held key presses once
        else down.current = madeAt(e);
      },
      onClick: (e) => {
        const el = e.currentTarget;
        const began = down.current ?? madeAt(e);
        down.current = null;
        const place = placeOf(el);
        if (!loses() || (asked !== null && ready?.asked === asked && began >= ready.from && same(place, asked.place))) {
          setAsked(null);
          onConfirm();
          return;
        }
        // Not every browser gives the focus to a button that is pressed: with it, Enter is the second press.
        if (!document.activeElement?.matches("input, textarea")) el.focus({ preventScroll: true });
        setAsked({ of, place });
        setWithdrawn(false);
      },
    },
  };
}
