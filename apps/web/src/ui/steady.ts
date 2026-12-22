// The one place that keeps a click from landing on another letter than the owner aimed at. A letter that
// arrives, opens, leaves, shrinks or moves brings its buttons under a pointer that is already on its way, or a
// finger, or the focus. For `ANSWER_GUARD_MS` after that, no button or option of any letter does anything. The
// client has its own guard of the same length (`#justAnswered`), for what no screen can see. What comes later
// than that is not kept away by time: a letter in view keeps its place (`useLog`), and a request that arrives
// is closed until the owner opens it (`ClosedLetter`).
import { createContext, useContext, useEffect, useMemo, useState, type MouseEvent, type RefObject } from "react";
import { ANSWER_GUARD_MS } from "../core/client.ts";

/** How long the letters must stand still. Tests that are not about it pass 0. */
export const SteadyContext = createContext(ANSWER_GUARD_MS);

/** The open letters that wait for an answer, each with its request's id. */
export const OPEN_LETTERS = "[data-asks]";
/** The letters that wait, closed. */
export const CLOSED_LETTERS = "[data-closed]";
/** What opens, answers, refuses, dismisses or cancels, or changes where the owner's words go. */
const GUARDED = [".letter button", ".letter label", ".letter input", ".going-to button"].join(", ");
/** Those of them that a screen reader is told of. */
const TOLD = [".letter button", ".letter input", ".going-to button"].join(", ");

/** A position is a fraction of a pixel: less than this is no move, in px. */
const STILL = 1;
/** How long the owner is told why a press did nothing, in ms. */
const TELL_MS = 2500;

export interface Steady {
  /** Call after anything may have moved a letter. `scrolled` is how far the owner did it themselves, in px. */
  readonly look: (scrolled?: number) => void;
  /** Goes on what holds every guarded button, in the capture phase: pointer and keyboard both click. */
  readonly onClickCapture: (e: MouseEvent) => void;
}

/** `ref` is the log. `ignored`: the owner just pressed something that did nothing. */
export function useSteady(ref: RefObject<HTMLElement | null>): Steady & { readonly ignored: boolean } {
  const ms = useContext(SteadyContext);
  const [ignored, setIgnored] = useState<object | null>(null);
  const { stop, steady } = useMemo(() => lettersIn(ref, ms, () => setIgnored({})), [ref, ms]);
  useEffect(() => stop, [stop]);
  useEffect(() => {
    if (ignored === null) return;
    const told = setTimeout(() => setIgnored(null), TELL_MS);
    return () => clearTimeout(told);
  }, [ignored]);
  return { ...steady, ignored: ignored !== null };
}

type Places = ReadonlyMap<string, readonly number[]>;

const read = (log: HTMLElement): Places =>
  new Map(
    [...log.querySelectorAll<HTMLElement>(`${OPEN_LETTERS}, ${CLOSED_LETTERS}`)].map((el) => {
      const { left, top, right, bottom } = el.getBoundingClientRect();
      const { asks, closed = "" } = el.dataset;
      return [asks === undefined ? `closed ${closed}` : asks, [left, top, right, bottom]];
    }),
  );
const same = (a: Places, b: Places) => a.size === b.size && [...a].every(([id, at]) => b.get(id)?.every((edge, i) => Math.abs(edge - (at[i] ?? 0)) < STILL));
const movedUp = (places: Places, by: number): Places => new Map([...places].map(([id, [left = 0, top = 0, right = 0, bottom = 0]]) => [id, [left, top - by, right, bottom - by]]));

function lettersIn(ref: RefObject<HTMLElement | null>, ms: number, onIgnored: () => void): { steady: Steady; stop: () => void } {
  let places: Places = new Map();
  let moving: ReturnType<typeof setTimeout> | undefined;
  const tell = (log: HTMLElement | null) => {
    for (const el of log?.parentElement?.querySelectorAll(TOLD) ?? []) {
      if (moving === undefined) el.removeAttribute("aria-disabled");
      else el.setAttribute("aria-disabled", "true");
    }
  };
  const release = () => {
    clearTimeout(moving);
    moving = undefined;
    delete ref.current?.dataset.moved;
    tell(ref.current);
  };
  const steady: Steady = {
    look: (scrolled = 0) => {
      const log = ref.current;
      if (log === null || ms === 0) return;
      const now = read(log);
      const still = same(now, movedUp(places, scrolled));
      if (!still || scrolled !== 0) places = now;
      if (!still) {
        clearTimeout(moving);
        log.dataset.moved = ""; // the stylesheet shows it
        moving = setTimeout(release, ms);
      }
      if (moving !== undefined) tell(log);
    },
    onClickCapture: (e) => {
      if (moving === undefined || !(e.target instanceof Element) || e.target.closest(GUARDED) === null) return;
      e.preventDefault();
      e.stopPropagation();
      onIgnored();
    },
  };
  return { steady, stop: release };
}
