// The rule for one tap that cannot be taken back: it does nothing to what the owner did not see under the finger. The
// press counts when it began a least time after its button was on screen, in the same place and about the same thing.
// Whatever moves the button, or makes it about something else, starts that time again. An act that asks first and
// withdraws its question when it moves has `useConfirm`; the letters of a conversation have `useLock`.
import { useContext, useEffect, useLayoutEffect, useRef, type MouseEvent, type RefObject } from "react";
import { GuardContext } from "./lock.ts";
import { madeAt, onceShown, pressedAt } from "./press.ts";

/** How often the button is looked at, in ms. A move between two looks is found at the press. */
const LOOK_MS = 100;
/** A position is a fraction of a pixel: less than this is no move, in px. */
const STILL = 1;

type Box = readonly number[];
/** Where it is on the owner's screen: a phone's keyboard, or a zoom, moves what they see of the page. */
export function placeOf(el: Element): Box {
  const { left, top, right, bottom } = el.getBoundingClientRect();
  const { offsetLeft = 0, offsetTop = 0, scale = 1 } = window.visualViewport ?? {};
  return [(left - offsetLeft) * scale, (top - offsetTop) * scale, (right - offsetLeft) * scale, (bottom - offsetTop) * scale];
}
export const samePlace = (a: Box, b: Box): boolean => a.every((edge, i) => Math.abs(edge - (b[i] ?? 0)) < STILL);

export interface Still {
  /** It goes on what holds the button, or on the button. */
  readonly ref: RefObject<HTMLDivElement & HTMLButtonElement | null>;
  /** Whether the press of this click is one of the owner's on what they saw. */
  readonly saw: (e: MouseEvent) => boolean;
}

/** `of`: all of what the act is about, or null while there is none. `most`: the least time is no longer than this, in ms. */
export function useStill(of: string | null, most = Infinity): Still {
  const least = Math.min(most, useContext(GuardContext));
  const ref = useRef<HTMLDivElement & HTMLButtonElement>(null);
  const place = useRef<Box | null>(null);
  /** Since when it is on screen as it is now. */
  const since = useRef(Infinity);
  const cancel = useRef(() => {});
  const look = () => {
    if (ref.current === null) return;
    const now = placeOf(ref.current);
    if (place.current !== null && samePlace(now, place.current)) return;
    place.current = now;
    since.current = Infinity;
    cancel.current();
    cancel.current = onceShown((at) => {
      since.current = at;
    });
  };
  useLayoutEffect(() => {
    place.current = null; // about something else, or gone: seen from now on
    since.current = Infinity;
  }, [of]);
  useEffect(() => {
    if (of === null || least === 0) return;
    look();
    const looks = setInterval(look, LOOK_MS);
    return () => {
      clearInterval(looks);
      cancel.current();
    };
  }, [of, least]);
  return {
    ref,
    saw: (e) => {
      if (least === 0) return true; // for tests about something else
      look();
      return (pressedAt() ?? madeAt(e.nativeEvent)) >= since.current + least;
    },
  };
}
