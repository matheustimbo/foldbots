// The one place that keeps a click, a touch or a key from acting on another thing than the one the owner aimed at.
//
// What acts (answers, refuses, cancels, dismisses, publishes, or says where the owner's words go) acts only where it
// was armed. The owner arms it: by opening the conversation or the letter it is in, or by asking for its buttons
// back. At the act itself its place on screen is compared with that one, less only what the owner scrolled since, and
// anywhere else it does nothing, whatever moved it. A letter seen to move loses its buttons at once, and has one
// button in their place that only brings them back (`Acts`).
//
// Two things keep that rare. A letter in view keeps its place (`useLog`), and a request that arrives is closed until
// the owner opens it (`ClosedLetter`). And for `ANSWER_GUARD_MS` after any letter moves, no button or option of any
// letter does anything: a finger may be on its way, and a double click has a second half. The client has its own
// guard of the same length (`#justAnswered`), for what no screen can see.
import { createContext, useContext, useEffect, useMemo, useState, type RefObject, type SyntheticEvent } from "react";
import { ANSWER_GUARD_MS } from "../core/client.ts";

/** How long the letters must stand still. With 0, which is for tests about something else, nothing here is on. */
export const SteadyContext = createContext(ANSWER_GUARD_MS);

/** The open letters that wait for an answer, each with its request's id. */
export const OPEN_LETTERS = "[data-asks]";
/** The letters that wait, closed. */
export const CLOSED_LETTERS = "[data-closed]";
/** What opens, answers, refuses, dismisses, cancels or publishes, or changes where the owner's words go. */
const GUARDED = [".letter button", ".letter label", ".letter input", "[data-acts] button", ".going-to button"].join(", ");
/** Those of them that a screen reader is told of. */
const TOLD = [".letter button", ".letter input", ".going-to button"].join(", ");
/** What acts on one thing: a letter, a message that was not sent, and the field, which only its own use arms. */
const TARGETS = `${OPEN_LETTERS}, [data-unsent], .writing`;
const ACTS = "[data-acts] button:not(.rearm)";
const FIELD = "";
const ALL = "all";
const FIELD_INPUT = ".composer input";

/** A position is a fraction of a pixel: less than this is no move, in px. */
const STILL = 1;
/** What the owner opened goes on settling for this long after its buttons are drawn, in ms. Nobody aims at them sooner. */
const SETTLES_MS = 500;
/** How long the owner is told why a press did nothing, in ms. */
const TELL_MS = 2500;

/** Why buttons are not there: they moved, or they came by themselves. */
export type Unarmed = "moved" | "came";
/** Why a press did nothing. */
export type Refused = "steadying" | "moved" | "fieldMoved" | "notTaken";

type Box = readonly [left: number, top: number, right: number, bottom: number];

const boxOf = (el: Element): Box => {
  const { left, top, right, bottom } = el.getBoundingClientRect();
  return [left, top, right, bottom];
};
const lower = ([left, top, right, bottom]: Box, by: number): Box => [left, top + by, right, bottom + by];
const at = (a: Box, b: Box | undefined) => b !== undefined && a.every((edge, i) => Math.abs(edge - (b[i] ?? 0)) < STILL);
const heightWithin = (a: Box, b: Box) => Math.max(0, Math.min(a[3], b[3]) - Math.max(a[1], b[1]));
const meet = (a: Box, b: Box) => a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];

/** Where a box was scrolled to when it was last asked, how much there was to scroll then, and how much of it all was the owner's. */
interface Scrolled {
  readonly top: number;
  readonly content: number;
  readonly view: number;
  readonly byOwner: number;
  /** What may have been theirs, and may have been the browser's. */
  readonly unsure: number;
}
const scrolls = new WeakMap<Element, Scrolled>();

const keepScroll = (box: Element, byOwner: number, unsure: number): Scrolled => {
  const { scrollHeight: content, clientHeight: view } = box;
  const now = { top: Math.min(box.scrollTop, Math.max(0, content - view)), content, view, byOwner, unsure };
  scrolls.set(box, now);
  return now;
};
const scrolledSince = (box: Element): Scrolled => {
  const was = scrolls.get(box);
  const now = keepScroll(box, was?.byOwner ?? 0, was?.unsure ?? 0);
  const by = was === undefined ? 0 : now.top - was.top;
  if (was === undefined || by === 0) return now;
  const changed = now.content !== was.content || now.view !== was.view;
  if (by > 0 || !changed) return keepScroll(box, was.byOwner + by, was.unsure);
  // From the end there is now, at least: what lies past it the browser took back.
  return keepScroll(box, was.byOwner, was.unsure + now.top - Math.min(was.top, Math.max(0, now.content - now.view)));
};

/**
 * How far the owner scrolled a box since it was first asked, in px. What the app does with `scrollTo` is not theirs.
 * Nor is what the browser takes back when there is less to scroll. It says nothing of that, and there may be more
 * again by now, so going back while what is in the box changed is not put down to the owner.
 */
export const scrolledByOwner = (box: Element): number => scrolledSince(box).byOwner;

/** The same, with what may have been theirs: for what follows the owner, and is not to pull them back. */
export function scrolledPerhapsByOwner(box: Element): number {
  const { byOwner, unsure } = scrolledSince(box);
  return byOwner + unsure;
}

/** The app scrolls it. `forOwner`: the owner pressed what does only that. */
export function scrollTo(box: Element, top: number, forOwner = false) {
  const { byOwner, unsure } = scrolledSince(box);
  const was = box.scrollTop;
  box.scrollTop = top;
  keepScroll(box, byOwner + (forOwner ? box.scrollTop - was : 0), unsure);
}

/** Where something would be had the owner not scrolled. It changes only when something else moves it. */
function placeOf(el: Element, log: Element): Box {
  let by = 0;
  for (let box = el.parentElement; box !== null && log.contains(box); box = box.parentElement) {
    if (box === log || box.matches(".letter, .request-detail")) by += scrolledByOwner(box);
  }
  return lower(boxOf(el), by);
}

interface Control {
  /** Where it was armed, as `placeOf` says. */
  readonly place: Box;
  /** Where it was last seen on screen. */
  seen: Box;
  /** The most of its height that was in view since the owner last scrolled, in px. More of it in view later was under something. */
  inView: number;
}
interface Armed {
  controls: Map<Element, Control>;
  /** When the owner opened it. */
  readonly since: number;
  /** It was on screen long enough to be aimed at. */
  settled: boolean;
}

export interface Steady {
  /** Call after anything may have moved a letter. */
  readonly look: () => void;
  /** The owner scrolled the log: what was where says nothing now. */
  readonly scrolled: () => void;
  /**
   * The owner does something to all of the conversation: what moves with it is where they put it, until this event is
   * over. It brings buttons under the pointer, so none does anything for a moment.
   */
  readonly doesAll: () => void;
  /** The owner opens this letter, or asks for its buttons back. */
  readonly arm: (target: string) => void;
  /** The letter's answers were there long enough to be aimed at. */
  readonly settled: (target: string) => boolean;
}

/** Goes on what holds every guarded button: each comes in the capture phase, before anything is done. */
export interface SteadyHandlers {
  /** Pointer, touch and keyboard all click. */
  readonly onClickCapture: (e: SyntheticEvent) => void;
  readonly onInputCapture: (e: SyntheticEvent) => void;
  readonly onFocusCapture: (e: SyntheticEvent) => void;
  readonly onKeyDownCapture: (e: SyntheticEvent) => void;
  readonly onPointerDownCapture: (e: SyntheticEvent) => void;
}

/** The letters without their buttons, and what brings them back. */
export interface Arms {
  readonly unarmed: ReadonlyMap<string, Unarmed>;
  readonly rearm: (target: string) => void;
  /** Tells the owner why what they pressed did nothing. */
  readonly tell: (why: Refused) => void;
}
export const ArmsContext = createContext<Arms>({ unarmed: new Map(), rearm: () => {}, tell: () => {} });

/** `ref` is the log. `there`: what waits as the conversation opens. `refused`: the owner just pressed something that did nothing. */
export function useSteady(ref: RefObject<HTMLElement | null>, there: readonly string[]): { steady: Steady; handlers: SteadyHandlers; arms: Arms; refused: Refused | null } {
  const ms = useContext(SteadyContext);
  const [told, setTold] = useState<{ why: Refused } | null>(null);
  const [unarmed, setUnarmed] = useState<Arms["unarmed"]>(() => new Map());
  const [first] = useState(there);
  const { stop, steady, handlers } = useMemo(() => lettersIn(ref, ms, first, (why) => setTold({ why }), setUnarmed), [ref, ms, first]);
  useEffect(() => stop, [stop]);
  useEffect(() => {
    if (told === null) return;
    const over = setTimeout(() => setTold(null), TELL_MS);
    return () => clearTimeout(over);
  }, [told]);
  const arms = useMemo(() => ({ unarmed, rearm: steady.arm, tell: (why: Refused) => setTold({ why }) }), [unarmed, steady]);
  return { steady, handlers, arms, refused: told?.why ?? null };
}

type Places = ReadonlyMap<string, Box>;

const lettersOf = (log: HTMLElement): Places =>
  new Map([...log.querySelectorAll<HTMLElement>(`${OPEN_LETTERS}, ${CLOSED_LETTERS}`)].map((el) => [el.dataset.asks ?? `closed ${el.dataset.closed ?? ""}`, placeOf(el, log)]));
const same = (a: Places, b: Places) => a.size === b.size && [...a].every(([id, place]) => at(place, b.get(id)));

const targetOf = (el: Element | null): string => (el instanceof HTMLElement ? (el.dataset.asks ?? el.dataset.unsent) : undefined) ?? FIELD;

function lettersIn(
  ref: RefObject<HTMLElement | null>,
  ms: number,
  there: readonly string[],
  onRefused: (why: Refused) => void,
  onUnarmed: (unarmed: Arms["unarmed"]) => void,
): { steady: Steady; handlers: SteadyHandlers; stop: () => void } {
  let letters: Places = new Map();
  let moving: ReturnType<typeof setTimeout> | undefined;
  const armed = new Map<string, Armed>();
  const unarmed = new Map<string, Unarmed>();
  /** What the owner opened and when, whose buttons are still to come. */
  const awaited = new Map(there.map((target) => [target, performance.now()]));
  /** Where buttons were that are there no more, since the owner last did something. */
  let left: Box[] = [];
  /** What the owner is doing something to now. */
  const doing = new Set<string>();
  /** How far they had scrolled the log at the last look. */
  let scrolled = 0;

  const does = (target: string) => {
    doing.add(target);
    // React draws what an event did before the event is over.
    setTimeout(() => doing.delete(target));
  };
  const isDoing = (target: string) => doing.has(target) || doing.has(ALL);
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
  const lock = (log: HTMLElement) => {
    clearTimeout(moving);
    log.dataset.moved = ""; // the stylesheet shows it
    moving = setTimeout(release, ms);
  };
  const disarm = (target: string, why: Unarmed) => {
    armed.delete(target);
    unarmed.set(target, why);
    onUnarmed(new Map(unarmed));
  };
  const controlsIn = (el: Element, log: Element) => {
    const around = el.matches(".writing") ? boxOf(el) : boxOf(log);
    return new Map(
      [...el.querySelectorAll(ACTS)].map((control): [Element, Control] => {
        const seen = boxOf(control);
        return [control, { place: placeOf(control, log), seen, inView: heightWithin(seen, around) }];
      }),
    );
  };
  /** It is where it was armed, and no more of it is in view than the owner saw or scrolled to. */
  const stands = (now: Control, was: Control | undefined, log: Element) => was !== undefined && at(now.place, was.place) && (now.inView < was.inView + STILL || scrolledByOwner(log) !== scrolled);
  /** One of them is where another was. Right after the owner opened it that is no surprise: they look at what they opened. */
  const onAnother = (controls: ReadonlyMap<Element, Control>, since = -Infinity) =>
    performance.now() > since + ms && [...controls.values()].some(({ seen }) => left.some((box) => meet(box, seen)));

  const settle = (target: string, now: Armed) => {
    armed.set(target, now);
    // A slow device draws late, and nobody aims at what is not drawn.
    setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(() => (now.settled = true))), SETTLES_MS);
  };
  const leave = ({ settled, controls }: Armed) => {
    if (settled) left.push(...[...controls.values()].map(({ seen }) => seen));
  };

  /** The field is armed by using it, and loses nothing when it moves: what is not where it was does nothing. */
  const lookAtField = (el: Element, log: Element) => {
    const controls = controlsIn(el, log);
    const was = armed.get(FIELD);
    if (was === undefined || isDoing(FIELD)) armed.set(FIELD, { controls, since: 0, settled: true });
    else for (const [control, now] of controls) if (!was.controls.has(control) && !onAnother(new Map([[control, now]]))) was.controls.set(control, now);
  };

  const lookAt = (el: Element, log: Element) => {
    const target = targetOf(el);
    if (unarmed.has(target)) return;
    const controls = controlsIn(el, log);
    if (controls.size === 0) return;
    const was = armed.get(target);
    if (was === undefined) {
      const since = awaited.get(target);
      awaited.delete(target);
      if (since !== undefined && !onAnother(controls, since)) settle(target, { controls, since, settled: false });
      else disarm(target, "came");
      return;
    }
    const still = [...controls].every(([control, now]) => stands(now, was.controls.get(control), log));
    const inView = [...was.controls.values(), ...controls.values()].some((control) => control.inView > 0);
    const settling = !was.settled && !onAnother(controls, was.since);
    if (still) {
      for (const [control, now] of controls) {
        const before = was.controls.get(control);
        if (before === undefined) continue;
        before.seen = now.seen;
        before.inView = scrolledByOwner(log) === scrolled ? Math.max(before.inView, now.inView) : now.inView;
      }
    } else if (settling || !inView || isDoing(target)) was.controls = controls;
    else {
      leave(was);
      disarm(target, "moved");
    }
  };

  const look = () => {
    const log = ref.current;
    if (log === null || ms === 0) return;
    const next = lettersOf(log);
    if (!same(letters, next)) lock(log);
    letters = next;
    if (moving !== undefined) tell(log);

    const targets = [...(log.parentElement?.querySelectorAll(TARGETS) ?? [])];
    const waiting = new Set(targets.map(targetOf));
    for (const [target, was] of armed) {
      if (waiting.has(target)) continue;
      leave(was);
      armed.delete(target);
    }
    for (const target of awaited.keys()) if (!waiting.has(target)) awaited.delete(target);
    const gone = [...unarmed.keys()].filter((target) => !waiting.has(target));
    for (const target of gone) unarmed.delete(target);
    if (gone.length > 0) onUnarmed(new Map(unarmed));
    // Those that were there first: where they were is where no other is to come.
    for (const el of targets.toSorted((a, b) => Number(armed.has(targetOf(b))) - Number(armed.has(targetOf(a))))) {
      if (targetOf(el) === FIELD) lookAtField(el, log);
      else lookAt(el, log);
    }
    doing.clear();
    scrolled = scrolledByOwner(log);
  };

  /** Why what was pressed is not to act, or null. */
  const refusal = (control: Element, log: HTMLElement): Refused | null => {
    const target = targetOf(control.closest(TARGETS));
    if (moving !== undefined && !control.matches(".send")) return "steadying";
    if (!control.matches(ACTS)) return null;
    const el = control.closest(TARGETS);
    const now = el && controlsIn(el, log).get(control);
    if (now && stands(now, armed.get(target)?.controls.get(control), log)) return null;
    if (target === FIELD) return "fieldMoved";
    disarm(target, "moved");
    return "moved";
  };

  /** The owner uses the field: it is where they see it now. */
  const usesField = (e: SyntheticEvent) => {
    const log = ref.current;
    if (log === null || ms === 0 || !(e.target instanceof Element) || !e.target.matches(FIELD_INPUT)) return;
    const el = e.target.closest(TARGETS);
    if (el !== null) armed.set(FIELD, { controls: controlsIn(el, log), since: 0, settled: true });
    does(FIELD);
  };

  return {
    steady: {
      look,
      scrolled: () => {
        left = [];
      },
      doesAll: () => {
        does(ALL);
        if (ref.current !== null && ms > 0) lock(ref.current);
      },
      arm: (target) => {
        const log = ref.current;
        if (log === null || ms === 0) return;
        left = [];
        awaited.set(target, performance.now());
        lock(log);
        if (unarmed.delete(target)) onUnarmed(new Map(unarmed));
      },
      settled: (target) => armed.get(target)?.settled ?? unarmed.has(target),
    },
    handlers: {
      onClickCapture: (e) => {
        const log = ref.current;
        const control = e.target instanceof Element ? e.target.closest(GUARDED) : null;
        if (log === null || ms === 0 || control === null) return;
        const why = refusal(control, log);
        if (why === null) {
          const el = control.closest(TARGETS);
          left = [];
          // They aimed, so they see what is on screen, however few frames this device has drawn.
          for (const target of armed.values()) target.settled = true;
          if (el !== null) does(targetOf(el));
          return;
        }
        e.preventDefault();
        e.stopPropagation();
        onRefused(why);
      },
      onInputCapture: (e) => {
        if (e.target instanceof Element && !e.target.matches(FIELD_INPUT)) does(targetOf(e.target.closest(OPEN_LETTERS)));
        else usesField(e);
      },
      onFocusCapture: usesField,
      onKeyDownCapture: usesField,
      onPointerDownCapture: usesField,
    },
    stop: release,
  };
}
