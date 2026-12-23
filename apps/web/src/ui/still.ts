// The rule for one tap that cannot be taken back: it does nothing to what the owner did not see under the finger. The
// press counts when it began a least time after its button was on screen, in the same place and about the same thing.
// Whatever moves the button, or makes it about something else, starts that time again. A press that does nothing is not
// left without a word: the button is faint until one counts, and the page says why. An act that asks first and
// withdraws its question when it moves has `useConfirm`; the letters of a conversation have `useLock`.
import { useContext, useEffect, useLayoutEffect, useRef, type MouseEvent, type RefObject } from "react";
import { GuardContext } from "./lock.ts";
import { t } from "../i18n/index.ts";
import { madeAt, onceShown, pressedAt } from "./press.ts";
import { useToast } from "./toast.ts";

/** How often the button is looked at, in ms. A move between two looks is found at the press. */
const LOOK_MS = 100;
/** The least time that a button is faint after a press that did nothing, or nobody would see it, and how long the page says why, in ms. */
const FAINT_MS = 400;
const TELL_MS = 2500;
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

/**
 * `of`: all of what the act is about, or null while there is none. `most`: the least time is no longer than this, in ms.
 * `onMoved` is told when the button moved, for an act that is then not asked about any more.
 */
export function useStill(of: string | null, most = Infinity, onMoved?: (el: HTMLElement) => void): Still {
  const least = Math.min(most, useContext(GuardContext));
  const ref = useRef<HTMLDivElement & HTMLButtonElement>(null);
  const place = useRef<Box | null>(null);
  /** Since when it is on screen as it is now. */
  const since = useRef(Infinity);
  const cancel = useRef(() => {});
  const told = useRef(onMoved);
  useLayoutEffect(() => {
    told.current = onMoved;
  });
  /** Returns whether the button moved since it was last looked at. */
  const look = (): boolean => {
    if (ref.current === null) return false;
    const now = placeOf(ref.current);
    if (place.current !== null && samePlace(now, place.current)) return false;
    const moved = place.current !== null;
    place.current = now;
    since.current = Infinity;
    cancel.current();
    cancel.current = onceShown((at) => {
      since.current = at;
    });
    if (moved) told.current?.(ref.current);
    return moved;
  };
  const say = useToast();
  /** Until when the button is faint is looked at again. */
  const faint = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** The press that is made now does nothing. */
  const refuse = (el: HTMLElement) => {
    el.dataset.early = ""; // the stylesheet shows it
    const clear = () => {
      const left = since.current + least - performance.now();
      if (left > 0) faint.current = setTimeout(clear, Math.min(left, LOOK_MS));
      else delete el.dataset.early;
    };
    clearTimeout(faint.current);
    faint.current = setTimeout(clear, FAINT_MS);
    say(t.early, TELL_MS);
  };
  useLayoutEffect(() => {
    place.current = null; // about something else, or gone: seen from now on
    since.current = Infinity;
    const el = ref.current;
    return () => {
      clearTimeout(faint.current);
      delete el?.dataset.early;
    };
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
      const moved = look();
      const counts = (pressedAt() ?? madeAt(e.nativeEvent)) >= since.current + least;
      // A question that was taken back shows by itself that nothing was done.
      if (!counts && ref.current !== null && !(moved && onMoved !== undefined)) refuse(ref.current);
      return counts;
    },
  };
}
