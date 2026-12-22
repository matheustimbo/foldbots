// The one place that keeps a click from landing on another letter than the owner aimed at. A letter that
// arrives, leaves, shrinks or moves brings its buttons under a pointer that is already on its way, or a
// finger, or the focus. For `ANSWER_GUARD_MS` after that, no button of any letter does anything. The client
// has its own guard of the same length (`#guard`), for what no screen can see.
import { createContext, useContext, useEffect, useMemo, type MouseEvent, type RefObject } from "react";
import { ANSWER_GUARD_MS } from "../core/client.ts";

/** How long the letters must stand still. Tests that are not about it pass 0. */
export const SteadyContext = createContext(ANSWER_GUARD_MS);

/** The letters that wait for an answer, each with its request's id. */
export const OPEN_LETTERS = "[data-asks]";
/** What answers, refuses, dismisses or cancels, or changes where the owner's words go. */
const GUARDED = ".letter button, .going-to button";

/** A position is a fraction of a pixel: less than this is no move, in px. */
const STILL = 1;

export interface Steady {
  /** Call after anything but the owner's own scroll may have moved a letter. */
  readonly look: () => void;
  /** Call when the owner scrolled: they moved the letters themselves. */
  readonly scrolled: () => void;
  /** Goes on what holds every guarded button, in the capture phase: pointer and keyboard both click. */
  readonly onClickCapture: (e: MouseEvent) => void;
}

export function useSteady(ref: RefObject<HTMLElement | null>): Steady {
  const ms = useContext(SteadyContext);
  const { stop, steady } = useMemo(() => lettersIn(ref, ms), [ref, ms]);
  useEffect(() => stop, [stop]);
  return steady;
}

type Places = ReadonlyMap<string, readonly number[]>;

const read = (log: HTMLElement): Places =>
  new Map(
    [...log.querySelectorAll<HTMLElement>(OPEN_LETTERS)].map((el) => {
      const { left, top, right, bottom } = el.getBoundingClientRect();
      return [el.dataset.asks ?? "", [left, top, right, bottom]];
    }),
  );
const same = (a: Places, b: Places) => a.size === b.size && [...a].every(([id, at]) => b.get(id)?.every((edge, i) => Math.abs(edge - (at[i] ?? 0)) < STILL));

function lettersIn(ref: RefObject<HTMLElement | null>, ms: number): { steady: Steady; stop: () => void } {
  let places: Places = new Map();
  let moving: ReturnType<typeof setTimeout> | undefined;
  const steady: Steady = {
    look: () => {
      const log = ref.current;
      if (log === null || ms === 0) return;
      const now = read(log);
      if (same(now, places)) return;
      places = now;
      clearTimeout(moving);
      log.dataset.moved = ""; // the stylesheet shows it
      moving = setTimeout(() => {
        moving = undefined;
        delete log.dataset.moved;
      }, ms);
    },
    scrolled: () => {
      if (ref.current !== null) places = read(ref.current);
    },
    onClickCapture: (e) => {
      if (moving === undefined || !(e.target instanceof Element) || e.target.closest(GUARDED) === null) return;
      e.preventDefault();
      e.stopPropagation();
    },
  };
  return {
    steady,
    stop: () => {
      clearTimeout(moving);
      moving = undefined;
      delete ref.current?.dataset.moved;
    },
  };
}
