import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToString } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FoldieEngine } from '../src/engine.ts';
import { Foldie, FoldieSchedulerContext } from '../src/Foldie.tsx';
import { FoldieStill, type FoldieLook, type FoldieState } from '../src/index.ts';
import { createScheduler } from '../src/scheduler.ts';
import { fakeHost } from './host.ts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const look: FoldieLook = { version: 1, shape: 'cat', paint: 'peach', eyes: 'sparkle', mouth: 'double', cheek: 'freckles', temperament: 'calm' };
let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const render = (node: React.ReactNode) => act(() => root.render(node));
const svg = () => host.querySelector('svg')!;

/** The package's loop on a hand-driven page, counting what asks it for anything. */
function countingScheduler() {
  const scheduler = createScheduler(fakeHost().host);
  return { scheduler, register: vi.spyOn(scheduler, 'register'), wake: vi.spyOn(scheduler, 'wake') };
}

describe('<FoldieStill>', () => {
  it('draws what a Foldie draws before any script runs, for every state and both sign sizes', () => {
    for (const state of ['idle', 'working', 'awaitingApproval', 'error', 'paused'] satisfies FoldieState[]) {
      for (const size of [24, 36, 48]) {
        const still = renderToString(<FoldieStill look={look} state={state} name="Bento" size={size} />);
        const live = renderToString(<Foldie look={look} state={state} name="Bento" size={size} gestures="none" />);
        expect(still, `${state} at ${size}`).toBe(live);
      }
    }
  });

  it('names the bot and its state, or hides beside a visible name', () => {
    render(<FoldieStill look={look} state="working" name="Bento" size={36} />);
    expect(svg().getAttribute('role')).toBe('img');
    expect(svg().getAttribute('aria-label')).toBe('Bento, Trabalhando');
    render(<FoldieStill look={look} state="working" name="Bento" size={36} decorative />);
    expect(svg().getAttribute('aria-hidden')).toBe('true');
    expect(svg().hasAttribute('aria-label')).toBe(false);
  });

  it('follows a new state', () => {
    render(<FoldieStill look={look} state="working" name="Bento" size={36} />);
    render(<FoldieStill look={look} state="error" name="Bento" size={36} />);
    expect(svg().getAttribute('data-state')).toBe('error');
    expect(svg().querySelector('[data-part="fold"]')!.getAttribute('fill')).toBe('#F2777A');
  });

  it('joins no loop and computes a state’s frame once, however many faces show it', () => {
    const { scheduler, register, wake } = countingScheduler();
    const ticks = vi.spyOn(FoldieEngine.prototype, 'tick');
    const many = (n: number, state: FoldieState) =>
      render(
        <FoldieSchedulerContext value={scheduler}>
          {Array.from({ length: n }, (_, i) => (
            <FoldieStill key={i} look={{ ...look, temperament: 'lively' }} state={state} name="Bento" size={36} decorative />
          ))}
        </FoldieSchedulerContext>,
      );
    many(1, 'asking');
    const one = ticks.mock.calls.length;
    many(300, 'asking');
    expect(host.querySelectorAll('svg')).toHaveLength(300);
    expect(ticks.mock.calls.length).toBe(one);
    expect(register).not.toHaveBeenCalled();
    expect(wake).not.toHaveBeenCalled();
  });
});
