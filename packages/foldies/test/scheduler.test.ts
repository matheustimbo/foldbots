import { describe, expect, it } from 'vitest';
import { createScheduler, type Animated, type Box } from '../src/scheduler.ts';
import { fakeHost, placed } from './host.ts';

/** An avatar that records its steps; it rests after `restAfter` steps, never when null. */
function avatar(opts: { reach?: number; restAfter?: number | null; fail?: boolean; measures?: boolean } = {}) {
  const steps: number[] = [];
  let since = 0;
  const item: Animated & { steps: number[]; poke(): void; boxes: Box[] } = {
    steps,
    boxes: [],
    poke() {
      since = 0;
    },
    pointerReach: () => opts.reach ?? 0,
    measure(_now, box) {
      if (opts.measures) {
        item.boxes.push(box());
        item.boxes.push(box());
      }
    },
    step(now) {
      if (opts.fail) throw new Error('broken avatar');
      steps.push(now);
      since++;
      return opts.restAfter !== null && since >= (opts.restAfter ?? Infinity);
    },
  };
  return item;
}

describe('the scheduler', () => {
  it('runs an avatar only while the observer reports it on screen', () => {
    const page = fakeHost();
    const s = createScheduler(page.host);
    const a = avatar({ restAfter: null });
    const el = placed(50, 50, 48);
    s.register(a, el);
    page.see(el, false);
    page.frames(5);
    expect(a.steps).toEqual([]);
    expect(page.pending).toBe(0);
    page.see(el, true);
    page.frames(5);
    expect(a.steps.length).toBe(5);
    page.see(el, false);
    page.frames(5);
    expect(a.steps.length).toBe(5);
    expect(page.pending).toBe(0);
  });

  it('asks for no frame in a hidden tab, even when poked, and resumes when shown', () => {
    const page = fakeHost();
    const s = createScheduler(page.host);
    const a = avatar({ restAfter: null });
    const el = placed(50, 50, 48);
    s.register(a, el);
    page.see(el, true);
    page.frames(3);
    page.setHidden(true);
    expect(page.pending).toBe(0);
    s.wake(a);
    page.move(50, 50);
    expect(page.pending).toBe(0);
    const before = a.steps.length;
    page.setHidden(false);
    page.frames(2);
    expect(a.steps.length).toBe(before + 2);
  });

  it('stops asking for frames once the last avatar leaves', () => {
    const page = fakeHost();
    const s = createScheduler(page.host);
    const a = avatar({ restAfter: null });
    const el = placed(50, 50, 48);
    const leave = s.register(a, el);
    page.see(el, true);
    page.frames(2);
    leave();
    page.frames(2);
    expect(page.pending).toBe(0);
    expect(a.steps.length).toBe(2);
    expect(page.observed.has(el)).toBe(false);
  });

  it('contains an avatar that throws: the others keep moving and the error is reported once', () => {
    const page = fakeHost();
    const s = createScheduler(page.host);
    const good = avatar({ restAfter: null });
    const bad = avatar({ restAfter: null, fail: true });
    const [g, b] = [placed(50, 50, 48), placed(150, 50, 48)];
    s.register(bad, b);
    s.register(good, g);
    page.see(b, true);
    page.see(g, true);
    page.frames(10);
    s.wake(bad);
    page.frames(10);
    expect(good.steps.length).toBe(20);
    expect(page.errors).toHaveLength(1);
  });

  it('wakes only the avatars the pointer can reach, and measures each at most once per frame', () => {
    const page = fakeHost();
    const s = createScheduler(page.host);
    const near = avatar({ reach: 100, restAfter: 1, measures: true });
    const far = avatar({ reach: 100, restAfter: 1, measures: true });
    const deaf = avatar({ reach: 0, restAfter: 1, measures: true });
    const els = [placed(100, 100, 100), placed(1000, 100, 100), placed(120, 120, 100)];
    [near, far, deaf].forEach((a, i) => s.register(a, els[i]!));
    els.forEach(el => page.see(el, true));
    page.frame();
    expect([near, far, deaf].map(a => a.steps.length)).toEqual([1, 1, 1]);
    expect(page.pending).toBe(0);

    for (let i = 0; i < 5; i++) page.move(110 + i, 110);
    expect(page.pending).toBe(1);
    page.frame();
    expect([near, far, deaf].map(a => a.steps.length)).toEqual([2, 1, 1]);
    expect(els.map(el => el.measured)).toEqual([1, 1, 1]);

    page.move(130, 110);
    page.frame();
    expect(near.steps.length).toBe(3);
    expect(els.map(el => el.measured)).toEqual([1, 1, 1]);

    page.scroll();
    page.move(131, 110);
    page.frame();
    expect(els.map(el => el.measured)).toEqual([2, 2, 1]);
  });
});
