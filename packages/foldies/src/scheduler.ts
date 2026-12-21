/**
 * One animation loop for every Foldie on the page. It reads all layout first and writes after,
 * ticks only avatars that are on screen and not at rest, and stops while the tab is hidden.
 * Creating a scheduler does nothing; the first registration starts listening.
 */

export interface Point {
  readonly x: number;
  readonly y: number;
}

export interface Box {
  readonly x: number;
  readonly y: number;
  readonly size: number;
}

export interface Animated {
  /** How far from its edge, in px, the pointer moves this avatar; 0 when it cannot. */
  pointerReach(): number;
  /** Reads input. Called for every awake avatar before any of them writes. `box` measures at most once per frame. */
  measure(now: number, box: () => Box): void;
  /** Advances and paints. Returns true when the avatar is at rest and can sleep until poked. */
  step(now: number, dt: number): boolean;
}

/** What a scheduler needs from the page. Tests pass their own. */
export interface Host {
  now(): number;
  requestFrame(callback: (time: number) => void): number;
  cancelFrame(id: number): void;
  readonly window: EventTarget | null;
  readonly document: (EventTarget & { readonly visibilityState: string; readonly documentElement: EventTarget }) | null;
  /** Starts watching elements for whether they are on screen, or null when the page cannot tell. */
  intersections: ((onChange: (target: Element, visible: boolean) => void) => { observe(el: Element): void; unobserve(el: Element): void }) | null;
  report(error: unknown): void;
}

export interface Scheduler {
  register(item: Animated, element: Element): () => void;
  wake(item: Animated): void;
  now(): number;
  report(error: unknown): void;
  readonly pointer: { readonly mouse: Point | null; readonly mouseAt: number; readonly finger: Point | null };
  /** For capture and tests: stop the real clock, then move time by hand. */
  readonly clock: { freeze(): void; advance(ms: number, step?: number): void; release(): void; readonly frozen: boolean };
}

interface Entry {
  readonly item: Animated;
  readonly element: Element;
  visible: boolean;
  awake: boolean;
  broken: boolean;
  box: Box | null;
  boxEpoch: number;
}

/** Boxes are measured again after a scroll or resize, and at least this often. */
const boxLifetimeMs = 500;

export function createScheduler(host: Host): Scheduler {
  const entries = new Map<Animated, Entry>();
  const byElement = new Map<Element, Entry>();
  const pointer = { mouse: null as Point | null, mouseAt: -1e9, finger: null as Point | null };
  let frameId = 0;
  let last = 0;
  let manual: { now: number } | null = null;
  let observer: ReturnType<NonNullable<Host['intersections']>> | null = null;
  let listening = false;
  let pointerMoved = false;
  let epoch = 0;
  let epochAt = -1e9;

  const now = (): number => (manual ? manual.now : host.now());
  const hidden = (): boolean => host.document?.visibilityState === 'hidden';

  function boxOf(e: Entry, time: number): Box {
    if (time - epochAt > boxLifetimeMs) {
      epoch++;
      epochAt = time;
    }
    if (!e.box || e.boxEpoch !== epoch) {
      const r = e.element.getBoundingClientRect();
      e.box = { x: r.left + r.width / 2, y: r.top + r.height / 2, size: r.width };
      e.boxEpoch = epoch;
    }
    return e.box;
  }

  function fail(e: Entry, error: unknown): void {
    e.broken = true;
    e.awake = false;
    host.report(error);
  }

  function wakeNearPointer(live: readonly Entry[], time: number): void {
    const p = pointer.finger ?? pointer.mouse;
    if (!p) return;
    for (const e of live) {
      if (e.awake) continue;
      try {
        const reach = e.item.pointerReach();
        if (reach <= 0) continue;
        const b = boxOf(e, time);
        if (Math.hypot(p.x - b.x, p.y - b.y) <= reach + b.size / 2) e.awake = true;
      } catch (error) {
        fail(e, error);
      }
    }
  }

  function run(time: number): void {
    const dt = Math.min(0.05, Math.max(0.001, (time - last) / 1000));
    last = time;
    const live = [...entries.values()].filter(e => e.visible && !e.broken);
    if (pointerMoved) {
      pointerMoved = false;
      wakeNearPointer(live, time);
    }
    const awake = live.filter(e => e.awake);
    for (const e of awake) {
      try {
        e.item.measure(time, () => boxOf(e, time));
      } catch (error) {
        fail(e, error);
      }
    }
    for (const e of awake) {
      if (e.broken) continue;
      try {
        if (e.item.step(time, dt)) e.awake = false;
      } catch (error) {
        fail(e, error);
      }
    }
  }

  function loop(time: number): void {
    frameId = 0;
    run(manual ? manual.now : time);
    schedule();
  }

  function schedule(): void {
    if (frameId || manual || hidden()) return;
    for (const e of entries.values()) {
      if (e.visible && !e.broken && (e.awake || pointerMoved)) {
        frameId = host.requestFrame(loop);
        return;
      }
    }
  }

  function stop(): void {
    if (frameId) host.cancelFrame(frameId);
    frameId = 0;
  }

  const relayout = (): void => {
    epoch++;
  };

  function listen(): void {
    if (listening) return;
    listening = true;
    const win = host.window;
    const doc = host.document;
    const passive = { passive: true } as const;
    win?.addEventListener(
      'pointermove',
      event => {
        const e = event as PointerEvent;
        const at = { x: e.clientX, y: e.clientY };
        if (e.pointerType === 'mouse') {
          pointer.mouse = at;
          pointer.mouseAt = now();
        } else pointer.finger = at;
        pointerMoved = true;
        schedule();
      },
      passive,
    );
    win?.addEventListener(
      'pointerdown',
      event => {
        const e = event as PointerEvent;
        if (e.pointerType === 'mouse') return;
        pointer.finger = { x: e.clientX, y: e.clientY };
        pointerMoved = true;
        schedule();
      },
      passive,
    );
    const lift = (event: Event) => {
      if ((event as PointerEvent).pointerType !== 'mouse') pointer.finger = null;
    };
    win?.addEventListener('pointerup', lift, passive);
    win?.addEventListener('pointercancel', lift, passive);
    win?.addEventListener('scroll', relayout, { passive: true, capture: true });
    win?.addEventListener('resize', relayout, passive);
    doc?.documentElement.addEventListener('mouseleave', () => {
      pointer.mouse = null;
    });
    doc?.addEventListener('visibilitychange', () => {
      if (hidden()) stop();
      else {
        last = now();
        schedule();
      }
    });
    observer =
      host.intersections?.((target, visible) => {
        const e = byElement.get(target);
        if (!e) return;
        e.visible = visible;
        e.box = null;
        if (visible) e.awake = true;
        schedule();
      }) ?? null;
  }

  return {
    register(item, element) {
      listen();
      const entry: Entry = { item, element, visible: !observer, awake: true, broken: false, box: null, boxEpoch: -1 };
      entries.set(item, entry);
      byElement.set(element, entry);
      observer?.observe(element);
      if (!frameId) last = now();
      schedule();
      return () => {
        entries.delete(item);
        if (byElement.get(element) === entry) byElement.delete(element);
        observer?.unobserve(element);
        if (!entries.size) stop();
      };
    },
    wake(item) {
      const e = entries.get(item);
      if (!e || e.broken) return;
      e.awake = true;
      schedule();
    },
    now,
    report: error => host.report(error),
    pointer,
    clock: {
      freeze() {
        stop();
        manual = { now: host.now() };
        last = manual.now;
      },
      advance(ms, step = 1000 / 60) {
        if (!manual) throw new Error('clock.advance needs clock.freeze first');
        for (let t = 0; t < ms - 1e-6; t += step) {
          manual.now += step;
          for (const e of entries.values()) if (!e.broken) e.awake = true;
          run(manual.now);
        }
      },
      release() {
        manual = null;
        last = host.now();
        for (const e of entries.values()) if (!e.broken) e.awake = true;
        schedule();
      },
      get frozen() {
        return manual !== null;
      },
    },
  };
}

export function browserHost(): Host {
  return {
    now: () => performance.now(),
    requestFrame: callback => requestAnimationFrame(callback),
    cancelFrame: id => cancelAnimationFrame(id),
    window: typeof window === 'undefined' ? null : window,
    document: typeof document === 'undefined' ? null : document,
    intersections:
      typeof IntersectionObserver === 'undefined'
        ? null
        : onChange =>
            new IntersectionObserver(records => {
              for (const r of records) onChange(r.target, r.isIntersecting);
            }),
    report: error => (typeof reportError === 'function' ? reportError(error) : console.error(error)),
  };
}

let shared: Scheduler | null = null;
/** The page's scheduler, made on first use. */
export const defaultScheduler = (): Scheduler => (shared ??= createScheduler(browserHost()));

let reducedQuery: MediaQueryList | null | undefined;
const reducedMotionQuery = (): MediaQueryList | null =>
  reducedQuery === undefined ? (reducedQuery = typeof matchMedia === 'undefined' ? null : matchMedia('(prefers-reduced-motion: reduce)')) : reducedQuery;

export const systemReducedMotion = {
  get(): boolean {
    return reducedMotionQuery()?.matches ?? false;
  },
  subscribe(callback: () => void): () => void {
    const query = reducedMotionQuery();
    query?.addEventListener('change', callback);
    return () => query?.removeEventListener('change', callback);
  },
};
