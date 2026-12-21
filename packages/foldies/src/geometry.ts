import { geometryData } from './generated/geometry.ts';
import type { Cheek, EyeStyle, Mouth, Paint, Shape } from './look.ts';
import type { EyeShape, FoldColor, Sign } from './motion/types.ts';

export type ColorName = keyof typeof geometryData.colors;
type Point = readonly [number, number];

export type Mark =
  | { readonly kind: 'circle'; readonly cx: number; readonly cy: number; readonly r: number; readonly fill: ColorName }
  | { readonly kind: 'fill'; readonly d: string; readonly fill: ColorName }
  | { readonly kind: 'stroke'; readonly d: string; readonly width: number; readonly color: ColorName }
  | { readonly kind: 'ring'; readonly cx: number; readonly cy: number; readonly r: number; readonly width: number }
  | { readonly kind: 'line'; readonly x: number; readonly y: number; readonly length: number; readonly width: number; readonly color: ColorName };

export type MouthShape =
  | { readonly kind: 'arc'; readonly from: Point; readonly control: Point; readonly to: Point; readonly bend: number; readonly width: number }
  | { readonly kind: 'double'; readonly from: Point; readonly span: number; readonly bend: number; readonly width: number }
  | { readonly kind: 'frown'; readonly from: Point; readonly control: Point; readonly to: Point; readonly bend: number; readonly below: number; readonly width: number }
  | { readonly kind: 'dot' };

export interface SignShape {
  readonly pivot: Point;
  readonly marks: readonly Mark[];
  /** bubble grows the ring's radius and lines draws each line in turn, both by signPhase. */
  readonly sequence?: 'bubble' | 'lines';
  /** The same shapes, heavier, drawn at and below smallSigns px where the regular marks blur together. */
  readonly small?: readonly Mark[];
}

/** The shapes and colours of data/geometry.json, typed so every closed set is covered. */
export interface Geometry {
  readonly colors: Record<ColorName, string>;
  readonly paints: Record<Paint, string>;
  readonly foldColors: Record<FoldColor, string>;
  readonly fold: { readonly rest: readonly number[]; readonly open: readonly number[] };
  readonly outlines: Record<Shape, string>;
  readonly eyeCentres: readonly [Point, Point];
  readonly eyes: Record<EyeStyle, { readonly pupil: Mark; readonly highlight: Mark }>;
  readonly drawnEyes: Record<Exclude<EyeShape, 'open'>, readonly [{ readonly d: string; readonly width: number }, { readonly d: string; readonly width: number }]>;
  readonly mouths: Record<Mouth, MouthShape>;
  readonly mouthDot: { readonly cx: number; readonly cy: number; readonly r: number };
  readonly mouthOpen: { readonly cx: number; readonly cy: number; readonly rx: Point; readonly ry: Point; readonly threshold: number };
  readonly cheeks: Record<Cheek, readonly Mark[]>;
  readonly blush: { readonly cx: number; readonly cy: number; readonly rx: number; readonly ry: number; readonly opacity: number };
  readonly signs: Record<Sign, SignShape>;
  readonly signOffset: Point;
  readonly smallSigns: number;
  readonly separation: number;
  readonly fx: {
    readonly sleep: readonly Mark[];
    readonly sweat: { readonly d: string; readonly fill: ColorName; readonly stroke: ColorName; readonly width: number };
    readonly heart: { readonly d: string; readonly fill: ColorName };
    readonly sparkle: { readonly count: number; readonly r: number; readonly fills: readonly ColorName[]; readonly stroke: ColorName; readonly width: number };
  };
}

export const geometry: Geometry = geometryData;
export const colors = geometry.colors;
export const paintHex: Record<Paint, string> = geometry.paints;

export const round2 = (n: number): number => Math.round(n * 100) / 100;

export function foldPath(open: number): string {
  const { rest, open: wide } = geometry.fold;
  const p = rest.map((v, i) => round2(v + ((wide[i] ?? v) - v) * open));
  return `M${p[0]} ${p[1]}Q${p[2]} ${p[3]} ${p[4]} ${p[5]}Q${p[6]} ${p[7]} ${p[8]} ${p[9]}Q${p[10]} ${p[11]} ${p[12]} ${p[13]}Q${p[14]} ${p[15]} ${p[16]} ${p[17]}Z`;
}

/** The mouth line for a curve offset, or null when the mouth is the dot. An empty path draws nothing. */
export function mouthLine(mouth: Mouth, curve: number): { readonly d: string; readonly width: number } | null {
  const m = geometry.mouths[mouth];
  switch (m.kind) {
    case 'arc':
      return { d: `M${m.from[0]} ${m.from[1]}Q${m.control[0]} ${round2(m.control[1] + m.bend * (1 + curve))} ${m.to[0]} ${m.to[1]}`, width: m.width };
    case 'double': {
      const h = round2(m.bend * (1 + curve));
      const half = m.span / 2;
      return { d: `M${m.from[0]} ${m.from[1]}q${half} ${h} ${m.span} 0q${half} ${h} ${m.span} 0`, width: m.width };
    }
    case 'frown':
      return { d: curve < m.below ? `M${m.from[0]} ${m.from[1]}Q${m.control[0]} ${round2(m.control[1] + m.bend * curve)} ${m.to[0]} ${m.to[1]}` : '', width: m.width };
    case 'dot':
      return null;
  }
}

const rgb = (hex: string): number[] => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
export function mixHex(a: string, b: string, t: number): string {
  const A = rgb(a);
  const B = rgb(b);
  return '#' + A.map((v, i) => Math.round(v + ((B[i] ?? v) - v) * t).toString(16).padStart(2, '0')).join('');
}

/** Whether an avatar of this size in px draws the small sign marks. */
export const smallSigns = (size: number): boolean => size <= geometry.smallSigns;

/** The marks a sign draws at one size class. */
export const signMarks = (sign: Sign, small: boolean): readonly Mark[] => (small && geometry.signs[sign].small) || geometry.signs[sign].marks;

/** The path of a line mark drawn to `length`. */
export const linePath = (mark: { readonly x: number; readonly y: number }, length: number): string => `M${mark.x} ${mark.y}H${round2(mark.x + length)}`;
