// The second in which no letter answers. A letter that arrives, opens, leaves, shrinks or moves brings its buttons
// under a pointer that is already on its way, or a finger, or the focus, and a double click has a second half. For
// `ANSWER_GUARD_MS` after that was on screen, no button or option of any letter does anything. What counts is when the
// owner pressed, and not when a busy page heard of it (press.ts). The client has its own guard of the
// same length (`#justAnswered`), for what no screen can see. What comes later than that is not kept away by time: a
// letter in view keeps its place (`useLog`), a request that arrives is closed until the owner opens it
// (`ClosedLetter`), and what cannot be taken back asks first (`useConfirm`).
import { createContext, useCallback, useContext, useEffect, useMemo, useLayoutEffect, useRef, useState, type MouseEvent, type RefObject } from "react";
import { ANSWER_GUARD_MS } from "../core/client.ts";
import { onceShown, pressedAt } from "./press.ts";
import { scrolledByOwner } from "./scroll.ts";

/** How long that is, also between the two presses of `useConfirm`. With 0, which is for tests about something else, nothing is locked. */
export const GuardContext = createContext(ANSWER_GUARD_MS);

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

/** Why a press did nothing. */
export type Refused = "steadying" | "notTaken";

export interface Lock {
  /** Call after anything may have moved a letter. */
  readonly look: () => void;
  /** Goes on what holds every guarded button, in the capture phase: pointer and keyboard both click. */
  readonly onClickCapture: (e: MouseEvent) => void;
  /** Tells the owner why what they pressed did nothing. */
  readonly tell: (why: Refused) => void;
  /** What they are told now. */
  readonly refused: Refused | null;
}

/** `ref` is the log. */
export function useLock(ref: RefObject<HTMLElement | null>): Lock {
  const ms = useContext(GuardContext);
  const [told, setTold] = useState<{ why: Refused } | null>(null);
  const tell = useCallback((why: Refused) => setTold({ why }), []);
  const { stop, look, onClickCapture } = useMemo(() => lettersIn(ref, ms, () => tell("steadying")), [ref, ms, tell]);
  useEffect(() => stop, [stop]);
  useEffect(() => {
    if (told === null) return;
    const over = setTimeout(() => setTold(null), TELL_MS);
    return () => clearTimeout(over);
  }, [told]);
  return { look, onClickCapture, tell, refused: told?.why ?? null };
}

type Places = ReadonlyMap<string, readonly number[]>;

/** Where each letter would be had the owner not scrolled: it changes only when something else moves it. */
function lettersOf(log: HTMLElement): Places {
  const by = scrolledByOwner(log);
  return new Map(
    [...log.querySelectorAll<HTMLElement>(`${OPEN_LETTERS}, ${CLOSED_LETTERS}`)].map((el) => {
      const { left, top, right, bottom } = el.getBoundingClientRect();
      const { asks, closed = "" } = el.dataset;
      return [asks ?? `closed ${closed}`, [left, top + by, right, bottom + by]];
    }),
  );
}
const same = (a: Places, b: Places) => a.size === b.size && [...a].every(([id, at]) => b.get(id)?.every((edge, i) => Math.abs(edge - (at[i] ?? 0)) < STILL));

function lettersIn(ref: RefObject<HTMLElement | null>, ms: number, onIgnored: () => void): Pick<Lock, "look" | "onClickCapture"> & { stop: () => void } {
  let letters: Places = new Map();
  let locked = false;
  /** A press made before this does nothing. It is not known until what moved was shown. */
  let until = 0;
  let cancel = () => {};
  const mark = (log: HTMLElement | null) => {
    for (const el of log?.parentElement?.querySelectorAll(TOLD) ?? []) {
      if (!locked) el.removeAttribute("aria-disabled");
      else el.setAttribute("aria-disabled", "true");
    }
  };
  const release = () => {
    locked = false;
    delete ref.current?.dataset.moved;
    mark(ref.current);
  };
  return {
    look: () => {
      const log = ref.current;
      if (log === null || ms === 0) return;
      const now = lettersOf(log);
      if (!same(letters, now)) {
        letters = now;
        cancel();
        locked = true;
        until = Infinity;
        log.dataset.moved = ""; // the stylesheet shows it
        cancel = onceShown((at) => {
          until = at + ms;
          const over = setTimeout(release, ms);
          cancel = () => clearTimeout(over);
        });
      }
      if (locked) mark(log);
    },
    onClickCapture: (e) => {
      const at = pressedAt();
      // With no time of its own, a press is refused by either: the time now, or the lock that is still there.
      const early = at === null ? locked || performance.now() < until : at < until;
      if (!early || !(e.target instanceof Element) || e.target.closest(GUARDED) === null) return;
      e.preventDefault();
      e.stopPropagation();
      onIgnored();
    },
    stop: () => {
      cancel();
      until = 0;
      release();
    },
  };
}

/** Done and Use folder leave Create or Save under the next tap. Only that action waits. */
export function useReturnGuard(returned: boolean): () => boolean {
  const ms = useContext(GuardContext);
  const until = useRef(Infinity);
  useLayoutEffect(() => {
    if (!returned || !ms) return;
    return onceShown((at) => { until.current = at + ms; });
  }, [returned, ms]);
  return () => !returned || !ms || (pressedAt() ?? performance.now()) >= until.current;
}
