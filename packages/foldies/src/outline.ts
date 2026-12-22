import { geometry, round2, type BodyShape, type Point } from './geometry.ts';
import type { Shape } from './look.ts';

/** A cubic Bézier: x and y of its start, two controls and end. */
type Cubic = readonly [number, number, number, number, number, number, number, number];
type Curve = (u: number) => Point;

/** An arc is drawn in pieces that turn by at most this much. */
const pieceTurn = Math.PI / 4;
/** Fold depths are drawn in steps of this many box units, so a moving fold reuses its paths. */
const depthStep = 0.1;

/** The cubic that passes through a curve at 0, 1/3, 2/3 and 1. */
function through(curve: Curve): Cubic {
  const [a, p, q, b] = [curve(0), curve(1 / 3), curve(2 / 3), curve(1)];
  const c = (i: 0 | 1) => (-5 * a[i] + 18 * p[i] - 9 * q[i] + 2 * b[i]) / 6;
  const d = (i: 0 | 1) => (2 * a[i] - 9 * p[i] + 18 * q[i] - 5 * b[i]) / 6;
  return [a[0], a[1], c(0), c(1), d(0), d(1), b[0], b[1]];
}

const line = (a: Point, b: Point): Curve => u => [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];

/** The body's rounded corners in order, or its circle, before they swell. Straight sides join them. */
function corners(body: BodyShape): Curve[] {
  if ('circle' in body) {
    const { center, r, wobble, phase } = body.circle;
    const n = 8;
    return Array.from({ length: n }, (_, i): Curve => u => {
      const a = ((i + u) / n) * 2 * Math.PI;
      const k = r * (1 + wobble * Math.sin(2 * a + phase));
      return [center[0] + k * Math.cos(a), center[1] + k * Math.sin(a)];
    });
  }
  const n = body.corners.length;
  return body.corners.flatMap(([x, y, radius], i) => {
    const toward = (j: number) => {
      const [bx, by] = body.corners[j % n]!;
      const length = Math.hypot(bx - x, by - y);
      return { x: (bx - x) / length, y: (by - y) / length, length };
    };
    const before = toward(i + n - 1);
    const after = toward(i + 1);
    const half = Math.acos(before.x * after.x + before.y * after.y) / 2;
    const reach = Math.min(radius / Math.tan(half), before.length * 0.497, after.length * 0.497);
    const r = reach * Math.tan(half);
    const from: Point = [x + before.x * reach, y + before.y * reach];
    const to: Point = [x + after.x * reach, y + after.y * reach];
    const middle = Math.hypot(before.x + after.x, before.y + after.y);
    const out = r / Math.sin(half) / middle;
    const center: Point = [x + (before.x + after.x) * out, y + (before.y + after.y) * out];
    const start = Math.atan2(from[1] - center[1], from[0] - center[0]);
    const turn = Math.atan2(to[1] - center[1], to[0] - center[0]) - start;
    const sweep = turn > Math.PI ? turn - 2 * Math.PI : turn < -Math.PI ? turn + 2 * Math.PI : turn;
    const pieces = Math.ceil(Math.abs(sweep) / pieceTurn);
    return Array.from({ length: pieces }, (_, p): Curve => u => {
      const a = start + (sweep * (p + u)) / pieces;
      return [center[0] + r * Math.cos(a), center[1] + r * Math.sin(a)];
    });
  });
}

/** Joins pieces in order with straight sides where one ends away from the next, and closes them. */
const close = (pieces: readonly Cubic[]): Cubic[] =>
  pieces.flatMap((s, i) => {
    const next = pieces[(i + 1) % pieces.length]!;
    const [end, start]: [Point, Point] = [[s[6], s[7]], [next[0], next[1]]];
    return Math.hypot(start[0] - end[0], start[1] - end[1]) > 1e-3 ? [s, through(line(end, start))] : [s];
  });

/** The body's outline as closed cubics. The corners swell; the sides between them stay straight. */
function outlineOf(body: BodyShape): Cubic[] {
  const curves = corners(body);
  const heights = curves.flatMap(c => Array.from({ length: 12 }, (_, i) => c(i / 12)[1]));
  const top = Math.min(...heights);
  const tall = Math.max(...heights) - top;
  const { sides, ends } = geometry.swell;
  const swell = ([x, y]: Point): Point => [
    50 + (x - 50) * (1 + sides * Math.sin((Math.PI * (y - top)) / tall)),
    y + (y - 50) * ends * Math.sin(Math.PI * Math.min(1, Math.max(0, x / 100))),
  ];
  return close(curves.map(curve => through(u => swell(curve(u)))));
}

const bezier = (a: number, b: number, c: number, d: number, u: number): number => {
  const v = 1 - u;
  return v * v * v * a + 3 * v * v * u * b + 3 * v * u * u * c + u * u * u * d;
};
const at = (s: Cubic, u: number): Point => [bezier(s[0], s[2], s[4], s[6], u), bezier(s[1], s[3], s[5], s[7], u)];
const part = (s: Cubic, from: number, to: number): Cubic => (from === 0 && to === 1 ? s : through(u => at(s, from + (to - from) * u)));

/** What of a closed outline lies where x·nx + y·ny ≤ limit, closed along the cut. */
function cut(outline: readonly Cubic[], [nx, ny]: Point, limit: number): Cubic[] {
  const kept: Cubic[] = [];
  for (const s of outline) {
    const over = (u: number): number => {
      const [x, y] = at(s, u);
      return x * nx + y * ny - limit;
    };
    const crossings = [0];
    const samples = 8;
    for (let i = 0; i < samples; i++) {
      let lo = i / samples;
      let hi = (i + 1) / samples;
      const rising = over(lo) <= 0;
      if (rising === over(hi) <= 0) continue;
      for (let k = 0; k < 30; k++) {
        const mid = (lo + hi) / 2;
        if (over(mid) <= 0 === rising) lo = mid;
        else hi = mid;
      }
      crossings.push(lo);
    }
    crossings.push(1);
    for (let i = 1; i < crossings.length; i++) {
      const [from, to] = [crossings[i - 1]!, crossings[i]!];
      if (to - from > 1e-6 && over((from + to) / 2) <= 0) kept.push(part(s, from, to));
    }
  }
  return close(kept);
}

/** The cubics mirrored over the line x·nx + y·ny = limit, with (nx, ny) of length 1. */
const mirror = (outline: readonly Cubic[], [nx, ny]: Point, limit: number): Cubic[] =>
  outline.map(s => {
    const flip = (i: number): Point => {
      const d = 2 * (s[i]! * nx + s[i + 1]! * ny - limit);
      return [s[i]! - d * nx, s[i + 1]! - d * ny];
    };
    return [...flip(0), ...flip(2), ...flip(4), ...flip(6)] as unknown as Cubic;
  });

const pathOf = (outline: readonly Cubic[]): string =>
  outline.length === 0 ? '' : `M${round2(outline[0]![0])} ${round2(outline[0]![1])}${outline.map(s => `C${s.slice(2).map(round2).join(' ')}`).join('')}Z`;

export interface Folded {
  /** The body with its fold cut off. */
  readonly sheet: string;
  /** What was cut off, turned over the fold line. Empty when nothing is folded. */
  readonly flap: string;
}

interface Body {
  readonly outline: readonly Cubic[];
  readonly normal: Point;
  /** How far the outline reaches along the normal: the fold line starts here. */
  readonly edge: number;
  readonly folded: Map<number, Folded>;
}

const bodies = new Map<Shape, Body>();
function bodyOf(shape: Shape): Body {
  let body = bodies.get(shape);
  if (!body) {
    const def = geometry.shapes[shape];
    const outline = outlineOf(def);
    const [x, y] = geometry.folds[def.fold].toward;
    const length = Math.hypot(x, y);
    const normal: Point = [x / length, y / length];
    const reach = outline.flatMap(s => Array.from({ length: 16 }, (_, i) => at(s, i / 16)).map(p => p[0] * normal[0] + p[1] * normal[1]));
    bodies.set(shape, (body = { outline, normal, edge: Math.max(...reach), folded: new Map() }));
  }
  return body;
}

/** The body folded at a line `depth` units in from its edge. Each depth step is computed once per shape. */
export function folded(shape: Shape, depth: number): Folded {
  const body = bodyOf(shape);
  const step = Math.max(0, Math.round(depth / depthStep));
  let paths = body.folded.get(step);
  if (!paths) {
    const { outline, normal, edge } = body;
    const limit = edge - step * depthStep;
    const flap = step === 0 ? [] : cut(outline, [-normal[0], -normal[1]], -limit);
    paths = { sheet: pathOf(step === 0 ? outline : cut(outline, normal, limit)), flap: pathOf(mirror(flap, normal, limit)) };
    body.folded.set(step, paths);
  }
  return paths;
}

/** The crease: the body left of the shape's crease line. */
export const creasePath = (shape: Shape): string => pathOf(cut(bodyOf(shape).outline, [1, 0], geometry.shapes[shape].crease));

/** The band: the body between two heights above the eyes. */
export function bandPath(shape: Shape): string {
  const eyes = geometry.shapes[shape].face[1];
  const { from, to } = geometry.band;
  return pathOf(cut(cut(bodyOf(shape).outline, [0, 1], eyes + to), [0, -1], -(eyes + from)));
}
