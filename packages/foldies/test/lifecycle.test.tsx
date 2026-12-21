import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Foldie, FoldieSchedulerContext } from '../src/Foldie.tsx';
import type { FoldieLook } from '../src/look.ts';
import type { FoldieState } from '../src/motion/types.ts';
import { createScheduler, type Scheduler } from '../src/scheduler.ts';
import { fakeHost } from './host.ts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const look: FoldieLook = { version: 1, shape: 'cat', paint: 'peach', eyes: 'sparkle', mouth: 'double', cheek: 'freckles', temperament: 'lively' };
let host: HTMLDivElement;
let root: Root;
let page: ReturnType<typeof fakeHost>;
let scheduler: Scheduler;

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  page = fakeHost();
  scheduler = createScheduler(page.host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

function show(state: FoldieState, props: { reducedMotion?: boolean; size?: number } = {}): SVGSVGElement {
  act(() =>
    root.render(
      <FoldieSchedulerContext value={scheduler}>
        <Foldie look={look} state={state} name="Bento" size={props.size ?? 102} reducedMotion={props.reducedMotion ?? false} attention="none" />
      </FoldieSchedulerContext>,
    ),
  );
  const svg = host.querySelector('svg')!;
  act(() => page.see(svg, true));
  return svg;
}
const bodyTransform = (svg: SVGSVGElement) => svg.querySelector('[data-part="body"]')!.getAttribute('transform');

describe('an avatar on the page', () => {
  it('moves through its cycle when motion is allowed', () => {
    const svg = show('thinking');
    const seen = new Set<string | null>();
    for (let i = 0; i < 60; i++) {
      act(() => page.frame());
      seen.add(bodyTransform(svg));
    }
    expect(seen.size).toBeGreaterThan(10);
  });

  it('holds still under reduced motion, at the state’s still frame', () => {
    const svg = show('thinking', { reducedMotion: true });
    const first = bodyTransform(svg);
    for (let i = 0; i < 120; i++) act(() => page.frame());
    expect(bodyTransform(svg)).toBe(first);
    expect(first).toContain('rotate(2.5 50 95)');
  });

  it('leaves the loop when unmounted', () => {
    show('idle');
    act(() => page.frames(5));
    expect(page.pending).toBe(1);
    act(() => root.render(<></>));
    act(() => page.frames(2));
    expect(page.pending).toBe(0);
    expect(page.observed.size).toBe(0);
  });

  it('clears a pending long press when unmounted', () => {
    vi.useFakeTimers();
    const svg = show('idle', { size: 200 });
    const timers = vi.getTimerCount();
    act(() => {
      svg.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 1, button: 0, clientX: 10, clientY: 10 }));
    });
    expect(vi.getTimerCount()).toBe(timers + 1);
    act(() => root.render(<></>));
    expect(vi.getTimerCount()).toBe(timers);
  });
});
