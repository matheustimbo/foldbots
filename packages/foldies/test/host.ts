import type { Host } from '../src/scheduler.ts';

/** A page for the scheduler: a clock moved by hand, frames run on demand, and a hand-driven observer. */
export function fakeHost() {
  let time = 1000;
  let nextId = 1;
  const frames = new Map<number, (time: number) => void>();
  const win = new EventTarget();
  const doc = Object.assign(new EventTarget(), { visibilityState: 'visible', documentElement: new EventTarget() });
  const observed = new Set<Element>();
  const errors: unknown[] = [];
  let notify: ((target: Element, visible: boolean) => void) | null = null;

  const host: Host = {
    now: () => time,
    requestFrame: callback => {
      frames.set(nextId, callback);
      return nextId++;
    },
    cancelFrame: id => void frames.delete(id),
    window: win,
    document: doc,
    intersections: onChange => {
      notify = onChange;
      return { observe: el => void observed.add(el), unobserve: el => void observed.delete(el) };
    },
    report: error => void errors.push(error),
  };

  return {
    host,
    errors,
    observed,
    get pending(): number {
      return frames.size;
    },
    /** Runs the frames requested so far, `ms` later. */
    frame(ms = 16): void {
      time += ms;
      const due = [...frames.values()];
      frames.clear();
      for (const callback of due) callback(time);
    },
    frames(count: number, ms = 16): void {
      for (let i = 0; i < count; i++) this.frame(ms);
    },
    see(el: Element, visible: boolean): void {
      notify?.(el, visible);
    },
    setHidden(hidden: boolean): void {
      doc.visibilityState = hidden ? 'hidden' : 'visible';
      doc.dispatchEvent(new Event('visibilitychange'));
    },
    move(x: number, y: number): void {
      win.dispatchEvent(Object.assign(new Event('pointermove'), { pointerType: 'mouse', clientX: x, clientY: y }));
    },
    scroll(): void {
      win.dispatchEvent(new Event('scroll'));
    },
  };
}

/** An element whose box sits at (x, y) with the given size, counting how often it is measured. */
export function placed(x: number, y: number, size: number): Element & { measured: number } {
  const el = document.createElement('div') as unknown as Element & { measured: number };
  el.measured = 0;
  el.getBoundingClientRect = () => {
    el.measured++;
    return { left: x - size / 2, top: y - size / 2, width: size, height: size, right: x + size / 2, bottom: y + size / 2, x: x - size / 2, y: y - size / 2, toJSON: () => ({}) };
  };
  return el;
}
