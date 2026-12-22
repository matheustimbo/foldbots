import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { FoldieStill, lookParts, stateKeys, type FoldieLook, type FoldieState, type Shape } from '../src/index.ts';

const look: FoldieLook = { version: 2, shape: 'sheet', paint: 'sky', eyes: 'oval', mouth: 'smile', cheek: 'plain', temperament: 'curious' };

function draw(change: Partial<FoldieLook> = {}, state: FoldieState = 'idle', size = 100) {
  const box = document.createElement('div');
  box.innerHTML = renderToStaticMarkup(<FoldieStill look={{ ...look, ...change }} state={state} name="Bento" size={size} />);
  const get = (part: string, attr: string) => box.querySelector(`[data-part="${part}"]`)?.getAttribute(attr) ?? null;
  return { html: box.innerHTML, get, has: (part: string) => box.querySelector(`[data-part="${part}"]`) !== null };
}

/** Points along a path of cubics, as [x, y]. */
function trace(d: string): [number, number][] {
  const n = d.match(/-?\d+(?:\.\d+)?/g)!.map(Number);
  const out: [number, number][] = [];
  for (let i = 0; i + 7 < n.length; i += 6) {
    for (let u = 0; u < 1; u += 0.1) {
      const v = 1 - u;
      const b = (j: number) => v ** 3 * n[i + j]! + 3 * v * v * u * n[i + j + 2]! + 3 * v * u * u * n[i + j + 4]! + u ** 3 * n[i + j + 6]!;
      out.push([b(0), b(1)]);
    }
  }
  return out;
}
/** The fold goes to the right corner, on the kite to the bottom. */
const outward = (shape: Shape, [x, y]: [number, number]): number => (shape === 'kite' ? y : (x + y) / Math.SQRT2);
const reach = (shape: Shape, d: string): number => Math.max(...trace(d).map(p => outward(shape, p)));
const area = (d: string): number => {
  const p = trace(d);
  return Math.abs(p.reduce((sum, [x, y], i) => sum + x * p[(i + 1) % p.length]![1] - p[(i + 1) % p.length]![0] * y, 0)) / 2;
};

describe('every shape in every state', () => {
  it('draws a body, a fold and two eyes, with no broken number', () => {
    for (const shape of lookParts.shape) {
      for (const state of stateKeys) {
        const { html, get } = draw({ shape }, state);
        const where = `${shape} ${state}`;
        expect(html, where).not.toMatch(/NaN|Infinity|undefined/);
        expect(area(get('skin', 'd')!), where).toBeGreaterThan(1500);
        expect(area(get('fold', 'd')!), where).toBeGreaterThan(10);
        expect(get('eye0', 'transform'), where).toMatch(/^translate/);
        expect(get('eye1', 'transform'), where).toMatch(/^translate/);
      }
    }
  });

  it('keeps the body and the turned corner inside the drawing box’s reach', () => {
    for (const shape of lookParts.shape) {
      for (const [x, y] of trace(draw({ shape }, 'asking').get('skin', 'd')!)) {
        expect(Math.min(x, y), shape).toBeGreaterThan(-3);
        expect(Math.max(x, y), shape).toBeLessThan(103);
      }
    }
  });
});

describe('the fold', () => {
  const widest = Object.fromEntries(lookParts.shape.map(shape => [shape, 0])) as Record<Shape, number>;
  // The kite's fold cuts 1.05 as deep as the state's opening, the round shapes' 0.86.
  const scale: Record<Shape, number> = { sheet: 1, pebble: 0.86, arch: 1, tent: 1, kite: 1.05, ears: 1, drop: 0.86, loaf: 0.86 };
  const depth: Partial<Record<FoldieState, number>> = { idle: 13, thinking: 13, rateLimited: 8, working: 17, asking: 21, awaitingApproval: 21, error: 18, done: 17, paused: 8 };

  it('is the corner past a line, as deep as the state opens it', () => {
    for (const shape of lookParts.shape) {
      const cuts = Object.entries(depth).map(([state, opening]) => ({ state, opening, at: reach(shape, draw({ shape }, state as FoldieState).get('skin', 'd')!) }));
      // The uncut edge, from any state's line and depth: every state must agree on it.
      const edges = cuts.map(c => c.at + c.opening * scale[shape]);
      for (const [i, edge] of edges.entries()) expect(Math.abs(edge - edges[0]!), `${shape} ${cuts[i]!.state}`).toBeLessThan(0.12);
      widest[shape] = edges[0]!;
    }
    expect(widest.kite).toBeLessThan(100);
  });

  it('turns the cut corner inward: the flap lies on the body side of the line', () => {
    for (const shape of lookParts.shape) {
      const { get } = draw({ shape }, 'asking');
      expect(reach(shape, get('fold', 'd')!), shape).toBeCloseTo(reach(shape, get('skin', 'd')!), 1);
    }
  });

  it('has the state’s colour, or the bot’s own mixed with 52% of white', () => {
    const fill = (state: FoldieState) => draw({}, state).get('fold', 'fill')!.toUpperCase();
    expect([fill('asking'), fill('awaitingApproval'), fill('error'), fill('done')]).toEqual(['#BDE384', '#BDE384', '#EB8080', '#86CFA0']);
    for (const state of ['idle', 'thinking', 'working', 'writing', 'rateLimited'] as const) expect(fill(state), state).toBe('#BFDDF6');
  });
});

describe('the face', () => {
  const at = (part: string, change: Partial<FoldieLook>, state?: FoldieState) =>
    draw(change, state).get(part, 'transform')!.match(/-?[\d.]+/g)!.slice(0, 2).map(Number);

  it('sits where each shape says', () => {
    const faces: Record<Shape, [number, number]> = { sheet: [47, 48], pebble: [48, 47], arch: [48, 46], tent: [48, 62], kite: [50, 39], ears: [47, 52], drop: [47, 49], loaf: [46, 57] };
    for (const shape of lookParts.shape) expect(at('face', { shape }), shape).toEqual(faces[shape]);
  });

  it('makes room for the open fold: up and left of a corner, straight up on the kite', () => {
    expect(at('face', { shape: 'sheet' }, 'asking')).toEqual([43.5, 45]);
    expect(at('face', { shape: 'kite' }, 'asking')).toEqual([50, 36.99]);
  });
});

describe('the parts', () => {
  it('each draw something of their own', () => {
    for (const part of ['shape', 'paint', 'eyes', 'mouth', 'cheek'] as const) {
      const drawn = lookParts[part].map(value => draw({ [part]: value }).html);
      expect(new Set(drawn).size, part).toBe(lookParts[part].length);
    }
  });

  it('draw no mouth for a bot without one, even while it writes, but an error’s straight one', () => {
    const mouthOf = (state: FoldieState) => {
      const { get } = draw({ mouth: 'none' }, state);
      return [get('mouthLine', 'd'), get('mouthDot', 'visibility')];
    };
    expect(mouthOf('idle')).toEqual(['', 'hidden']);
    expect(mouthOf('writing')).toEqual(['', 'hidden']);
    expect(mouthOf('error')).toEqual(['M-4 0Q0 0 4 0', 'hidden']);
  });

  it('draw the crease and the band from the body’s own colour, gray while paused', () => {
    expect(draw({ cheek: 'plain' }).has('trim')).toBe(false);
    expect(draw({ cheek: 'crease' }).get('trim', 'fill')).toBe('#6da3d1');
    expect(draw({ cheek: 'band' }).get('trim', 'fill')).toBe('#b2d6f4');
    expect(draw({ cheek: 'band' }, 'paused').get('trim', 'fill')).toBe('#bcbac0');
  });

  it('raise the brows while waiting', () => {
    expect(draw({ cheek: 'brows' }, 'asking').get('worn', 'd')).not.toBe(draw({ cheek: 'brows' }).get('worn', 'd'));
  });
});
