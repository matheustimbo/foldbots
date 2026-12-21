/**
 * One animation loop for every Foldie on the page. It reads all layout first and writes after,
 * ticks only avatars that are on screen and not at rest, and stops while the tab is hidden.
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
  /** Reads layout and input. Called for every awake avatar before any of them writes. */
  measure(now: number): void;
  /** Advances and paints. Returns true when the avatar is at rest and can sleep until poked. */
  step(now: number, dt: number): boolean;
}

interface Entry {
  readonly item: Animated;
  readonly element: Element;
  visible: boolean;
  awake: boolean;
}

const entries = new Map<Animated, Entry>();
const byElement = new Map<Element, Entry>();
let frameId = 0;
let last = 0;
let manual: { now: number } | null = null;
let observer: IntersectionObserver | null = null;
let listening = false;

export const pointer = {
  mouse: null as Point | null,
  mouseAt: -1e9,
  finger: null as Point | null,
};

export function now(): number {
  return manual ? manual.now : performance.now();
}

const hidden = (): boolean => typeof document !== 'undefined' && document.visibilityState === 'hidden';

function loop(time: number): void {
  frameId = 0;
  run(manual ? manual.now : time);
  schedule();
}

function run(time: number): void {
  const dt = Math.min(0.05, Math.max(0.001, (time - last) / 1000));
  last = time;
  const awake = [...entries.values()].filter(e => e.awake && e.visible);
  for (const e of awake) e.item.measure(time);
  for (const e of awake) if (e.item.step(time, dt)) e.awake = false;
}

function schedule(): void {
  if (frameId || manual || hidden() || typeof requestAnimationFrame === 'undefined') return;
  for (const e of entries.values()) {
    if (e.awake && e.visible) {
      frameId = requestAnimationFrame(loop);
      return;
    }
  }
}

function listen(): void {
  if (listening || typeof window === 'undefined') return;
  listening = true;
  window.addEventListener(
    'pointermove',
    e => {
      if (e.pointerType === 'mouse') {
        pointer.mouse = { x: e.clientX, y: e.clientY };
        pointer.mouseAt = now();
        wakeAll();
      } else pointer.finger = { x: e.clientX, y: e.clientY };
    },
    { passive: true },
  );
  window.addEventListener('pointerdown', e => {
    if (e.pointerType !== 'mouse') {
      pointer.finger = { x: e.clientX, y: e.clientY };
      wakeAll();
    }
  }, { passive: true });
  const lift = (e: PointerEvent) => {
    if (e.pointerType !== 'mouse') pointer.finger = null;
  };
  window.addEventListener('pointerup', lift, { passive: true });
  window.addEventListener('pointercancel', lift, { passive: true });
  document.documentElement.addEventListener('mouseleave', () => {
    pointer.mouse = null;
  });
  document.addEventListener('visibilitychange', () => {
    if (hidden()) {
      if (frameId) cancelAnimationFrame(frameId);
      frameId = 0;
    } else {
      last = now();
      schedule();
    }
  });
  if (typeof IntersectionObserver !== 'undefined') {
    observer = new IntersectionObserver(records => {
      for (const r of records) {
        const e = byElement.get(r.target);
        if (!e) continue;
        e.visible = r.isIntersecting;
        if (e.visible) e.awake = true;
      }
      schedule();
    });
    for (const e of entries.values()) observer.observe(e.element);
  }
}

export function register(item: Animated, element: Element): () => void {
  listen();
  const entry = { item, element, visible: !observer, awake: true };
  entries.set(item, entry);
  byElement.set(element, entry);
  observer?.observe(element);
  if (!frameId) last = now();
  schedule();
  return () => {
    entries.delete(item);
    if (byElement.get(element) === entry) byElement.delete(element);
    observer?.unobserve(element);
  };
}

export function wake(item: Animated): void {
  const e = entries.get(item);
  if (!e) return;
  e.awake = true;
  schedule();
}

function wakeAll(): void {
  for (const e of entries.values()) e.awake = true;
  schedule();
}

export function boxOf(element: Element): Box {
  const r = element.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2, size: r.width };
}

/** For capture and tests: stop the real clock, then move time by hand. */
export const clock = {
  freeze(): void {
    if (frameId) cancelAnimationFrame(frameId);
    frameId = 0;
    manual = { now: performance.now() };
    last = manual.now;
  },
  advance(ms: number, step = 1000 / 60): void {
    if (!manual) throw new Error('clock.advance needs clock.freeze first');
    for (let t = 0; t < ms - 1e-6; t += step) {
      manual.now += step;
      for (const e of entries.values()) e.awake = true;
      run(manual.now);
    }
  },
  release(): void {
    manual = null;
    last = performance.now();
    wakeAll();
  },
  get frozen(): boolean {
    return manual !== null;
  },
};

const reducedQuery = typeof matchMedia === 'undefined' ? null : matchMedia('(prefers-reduced-motion: reduce)');
export const systemReducedMotion = {
  get(): boolean {
    return reducedQuery?.matches ?? false;
  },
  subscribe(callback: () => void): () => void {
    reducedQuery?.addEventListener('change', callback);
    return () => reducedQuery?.removeEventListener('change', callback);
  },
};
