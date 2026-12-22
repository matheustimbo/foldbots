import { act } from 'react';
import { createRoot, hydrateRoot, type Root } from 'react-dom/client';
import { renderToString } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { boundedName, Foldie, FoldieStack, nameLimit, stateKeys, type FoldieLook, type FoldieState, type StackBot } from '../src/index.ts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const look: FoldieLook = { version: 2, shape: 'ears', paint: 'peach', eyes: 'round', mouth: 'smile', cheek: 'spot', temperament: 'calm' };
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

  it('paints the state’s fold before the first frame', () => {
    render(<Foldie look={look} state="error" name="Bento" size={48} reducedMotion />);
    const fold = svg().querySelector('[data-part="fold"]')!;
    expect(fold.getAttribute('fill')).toBe('#EB8080');
    expect(fold.getAttribute('d')).not.toBe('');
    expect(svg().querySelector('[data-part="skin"]')!.getAttribute('fill')).toBe('#ee9a6e');
  });

  it('greys the body when paused', () => {
    render(<Foldie look={look} state="paused" name="Bento" size={48} reducedMotion />);
    expect(svg().querySelector('[data-part="skin"]')!.getAttribute('fill')).toBe('#8b8892');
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

describe('small sizes', () => {
  const mouth = () => svg().querySelector('[data-part="mouth"]');

  it('draw no mouth at 32 px and below, in any state', () => {
    for (const state of stateKeys) {
      render(<Foldie key={`${state}-32`} look={look} state={state} name="Bento" size={32} reducedMotion />);
      expect(mouth(), state).toBeNull();
      render(<Foldie key={`${state}-33`} look={look} state={state} name="Bento" size={33} reducedMotion />);
      expect(mouth(), state).not.toBeNull();
    }
  });

  it('redraw when the size crosses 32 px, and paint the new face', () => {
    render(<Foldie look={look} state="asking" name="Bento" size={48} reducedMotion />);
    const before = svg();
    render(<Foldie look={look} state="asking" name="Bento" size={32} reducedMotion />);
    expect(svg()).not.toBe(before);
    expect(mouth()).toBeNull();
    expect(svg().querySelector('[data-part="fold"]')!.getAttribute('fill')).toBe('#BDE384');
    render(<Foldie look={look} state="asking" name="Bento" size={48} reducedMotion />);
    expect(mouth()).not.toBeNull();
  });
});

describe('the label', () => {
  it('reads a fallback for an empty name and cuts a very long one', () => {
    render(<Foldie look={look} state="idle" name="   " size={48} reducedMotion />);
    expect(svg().getAttribute('aria-label')).toBe('Bot sem nome, Livre');
    render(<Foldie look={look} state="idle" name={'Bentinho '.repeat(200)} size={48} reducedMotion />);
    const label = svg().getAttribute('aria-label')!;
    expect(label).toMatch(/^Bentinho Bentinho .*…, Livre$/);
    expect([...label].length).toBeLessThanOrEqual(nameLimit + ', Livre'.length);
  });

  it('never cuts a character a reader sees as one', () => {
    expect(boundedName('👩‍💻'.repeat(50), '?', 5)).toBe('👩‍💻'.repeat(4) + '…');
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

  it('reads as one group naming each shown bot and its state, and +N in words', () => {
    render(<FoldieStack bots={[{ ...bots(1)[0]!, name: 'Íris', state: 'asking' }, ...bots(8).slice(1)]} background="#0E0F11" reducedMotion />);
    const group = host.querySelector('[role="group"]')!;
    expect(group.getAttribute('aria-label')).toBe(
      'Bots em atividade: Íris, Faz uma pergunta; Bot 1, Trabalhando; Bot 2, Trabalhando; Bot 3, Trabalhando; Bot 4, Trabalhando; Bot 5, Trabalhando; Bot 6, Trabalhando',
    );
    const more = host.querySelector('[role="img"]')!;
    expect(more.getAttribute('aria-label')).toBe('e mais 1 bot');
    render(<FoldieStack bots={bots(120)} background="#0E0F11" reducedMotion />);
    expect(host.querySelector('[role="img"]')!.getAttribute('aria-label')).toBe('e mais 113 bots');
  });

  it('keeps the group’s name short whatever the names', () => {
    const long = bots(7).map(b => ({ ...b, name: 'x'.repeat(5000) }));
    render(<FoldieStack bots={long} background="#0E0F11" reducedMotion />);
    expect(host.querySelector('[role="group"]')!.getAttribute('aria-label')!.length).toBeLessThan(400);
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

describe('server-rendered markup', () => {
  const html = (state: FoldieState, size = 48) => renderToString(<Foldie look={look} state={state} name="Bento" size={size} />);
  const parse = (markup: string) => {
    const box = document.createElement('div');
    box.innerHTML = markup;
    return (part: string, attr: string) => box.querySelector(`[data-part="${part}"]`)?.getAttribute(attr) ?? null;
  };

  it('already has the look’s fills and the state’s still pose', () => {
    const at = parse(html('error'));
    expect(at('skin', 'fill')).toBe('#ee9a6e');
    expect(at('fold', 'fill')).toBe('#EB8080');
    expect(at('fold', 'd')).toMatch(/^M/);
    expect(at('drawnEye0', 'd')).not.toBe('');
    expect(at('pupil0', 'visibility')).toBe('hidden');
    expect(at('mouthLine', 'd')).toBe('M-4 0Q0 0 4 0');
    expect(at('body', 'transform')).toContain('translate(0 0)');
    expect(at('sleep', 'opacity')).toBe('0');
  });

  it('draws each state the way reduced motion holds it', () => {
    expect(parse(html('idle'))('body', 'transform')).toContain('rotate(3 50 91)');
    expect(parse(html('thinking'))('body', 'transform')).toContain('rotate(0 50 91)');
    expect(parse(html('paused'))('skin', 'fill')).toBe('#8b8892');
    expect(parse(html('writing'))('mouthDot', 'visibility')).toBe('visible');
  });

  it('hydrates without a mismatch', () => {
    const container = document.createElement('div');
    container.innerHTML = html('asking');
    document.body.append(container);
    const errors: unknown[] = [];
    const spy = vi.spyOn(console, 'error').mockImplementation(e => void errors.push(e));
    let hydrated!: Root;
    act(() => {
      hydrated = hydrateRoot(container, <Foldie look={look} state="asking" name="Bento" size={48} />, { onRecoverableError: e => void errors.push(e) });
    });
    act(() => hydrated.unmount());
    spy.mockRestore();
    container.remove();
    expect(errors).toEqual([]);
  });
});
