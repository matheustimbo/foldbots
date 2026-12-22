// The one rule that keeps the owner from doing by accident what cannot be taken back: the control asks first, in its
// own place, and does it only at a second press. That press counts when it began `ANSWER_GUARD_MS` or more after the
// first, on the same control, which has not moved on screen since and is still about the same thing. Anything else
// withdraws the question, and the next press is a first one again.
import { useContext, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type RefObject } from "react";
import { GuardContext } from "./lock.ts";

/** How long the question stays with no answer, in ms. */
export const ASKS_MS = 6000;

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
  /** When the press was made, and not when a busy page heard of it. */
  readonly at: number;
  readonly place: Box;
}

export interface Confirming {
  /** `early`: a press does nothing yet. Null: it does not ask. */
  readonly asking: "early" | "ready" | null;
  /** They go on the control. */
  readonly control: {
    readonly ref: RefObject<HTMLButtonElement | null>;
    readonly "data-asking": "early" | "ready" | undefined;
    readonly onClick: (e: MouseEvent<HTMLButtonElement>) => void;
    readonly onPointerDown: (e: PointerEvent) => void;
    readonly onMouseDown: (e: MouseEvent) => void;
    readonly onKeyDown: (e: KeyboardEvent) => void;
    readonly onBlur: () => void;
  };
}

/** `of` says all of what the act is about: when it changes, what was asked is withdrawn. */
export function useConfirm(of: string, onConfirm: () => void): Confirming {
  const least = useContext(GuardContext);
  const ref = useRef<HTMLButtonElement>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  /** What was asked long enough ago. */
  const [ready, setReady] = useState<Asked | null>(null);
  /** When the press that is being made went down. */
  const down = useRef<number | null>(null);
  if (asked !== null && asked.of !== of) setAsked(null);

  useEffect(() => {
    const el = ref.current;
    if (asked === null || el === null) return;
    const withdraw = () => setAsked(null);
    const elsewhere = (e: Event) => {
      if (!(e.target instanceof Node && el.contains(e.target))) withdraw();
    };
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") {
        elsewhere(e);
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
    const timers = [setTimeout(() => setReady(asked), least), setTimeout(withdraw, ASKS_MS)];
    document.addEventListener("pointerdown", elsewhere, true);
    document.addEventListener("focusin", elsewhere, true);
    document.addEventListener("keydown", key, true);
    return () => {
      cancelAnimationFrame(frame);
      timers.forEach(clearTimeout);
      document.removeEventListener("pointerdown", elsewhere, true);
      document.removeEventListener("focusin", elsewhere, true);
      document.removeEventListener("keydown", key, true);
    };
  }, [asked, least]);

  const asking = asked === null ? null : ready === asked ? "ready" : "early";
  return {
    asking,
    control: {
      ref,
      "data-asking": asking ?? undefined,
      onPointerDown: (e) => {
        down.current = e.timeStamp;
      },
      // Writing goes on: on a phone, the keyboard that closes would move the control.
      onMouseDown: (e) => {
        if (document.activeElement?.matches("input, textarea")) e.preventDefault();
      },
      onKeyDown: (e) => {
        if (e.repeat) e.preventDefault(); // a held key presses once
        else down.current = e.timeStamp;
      },
      onBlur: () => setAsked(null),
      onClick: (e) => {
        const el = e.currentTarget;
        const began = down.current ?? e.timeStamp;
        down.current = null;
        const place = placeOf(el);
        if (asked !== null && ready === asked && began - asked.at >= least && same(place, asked.place)) {
          setAsked(null);
          onConfirm();
          return;
        }
        // Not every browser gives the focus to a button that is pressed.
        if (!document.activeElement?.matches("input, textarea")) el.focus({ preventScroll: true });
        setAsked({ of, at: e.timeStamp, place });
      },
    },
  };
}
