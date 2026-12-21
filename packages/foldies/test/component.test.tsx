import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Foldie, FoldieStack, type FoldieLook, type FoldieState, type StackBot } from '../src/index.ts';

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

describe('<Foldie>', () => {
  it('names the bot and its state for assistive technology', () => {
    render(<Foldie look={look} state="working" name="Bento" size={48} reducedMotion />);
    expect(svg().getAttribute('role')).toBe('img');
    expect(svg().getAttribute('aria-label')).toBe('Bento, Trabalhando');
  });

  it('follows a state change in its label', () => {
    render(<Foldie look={look} state="working" name="Bento" size={48} reducedMotion />);
    render(<Foldie look={look} state={'awaitingApproval' satisfies FoldieState} name="Bento" size={48} reducedMotion />);
    expect(svg().getAttribute('aria-label')).toBe('Bento, Espera sua aprovação');
  });

  it('hides from assistive technology when decorative', () => {
    render(<Foldie look={look} state="idle" name="Bento" size={24} decorative />);
    expect(svg().getAttribute('aria-hidden')).toBe('true');
    expect(svg().hasAttribute('role')).toBe(false);
    expect(svg().hasAttribute('aria-label')).toBe(false);
  });

  it('paints the state’s fold and sign before the first frame', () => {
    render(<Foldie look={look} state="error" name="Bento" size={48} reducedMotion />);
    const fold = svg().querySelector('[data-part="fold"]')!;
    expect(fold.getAttribute('fill')).toBe('#F2777A');
    expect(svg().querySelector('[data-part="sign"]')!.children.length).toBe(1);
    expect(svg().querySelector('[data-part="skin"]')!.getAttribute('fill')).toBe('#ff9f6e');
  });

  it('greys the body when paused', () => {
    render(<Foldie look={look} state="paused" name="Bento" size={48} reducedMotion />);
    expect(svg().querySelector('[data-part="skin"]')!.getAttribute('fill')).toBe('#858b95');
  });

  it('draws an unknown state as idle instead of failing', () => {
    render(<Foldie look={look} state={'sleeping' as FoldieState} name="Bento" size={48} reducedMotion />);
    expect(svg().getAttribute('aria-label')).toBe('Bento, Livre');
    expect(svg().getAttribute('data-state')).toBe('idle');
  });

  it('draws at the size asked', () => {
    render(<Foldie look={look} state="idle" name="Bento" size={182} reducedMotion />);
    expect(svg().getAttribute('width')).toBe('182');
    expect(svg().getAttribute('viewBox')).toBe('0 0 100 100');
  });
});

describe('<FoldieStack>', () => {
  const bots = (n: number): StackBot[] =>
    Array.from({ length: n }, (_, i) => ({ id: String(i), name: `Bot ${i}`, look, state: 'working' as const }));

  it('shows up to seven faces and counts the rest', () => {
    render(<FoldieStack bots={bots(9)} background="#0E0F11" reducedMotion />);
    expect(host.querySelectorAll('svg').length).toBe(7);
    expect(host.textContent).toBe('+2');
  });

  it('caps the count at 99+', () => {
    render(<FoldieStack bots={bots(120)} background="#0E0F11" reducedMotion />);
    expect(host.textContent).toBe('99+');
  });

  it('shows no count for seven or fewer', () => {
    render(<FoldieStack bots={bots(3)} background="#0E0F11" reducedMotion />);
    expect(host.querySelectorAll('svg').length).toBe(3);
    expect(host.textContent).toBe('');
  });
});
