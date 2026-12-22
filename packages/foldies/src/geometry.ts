import { geometryData } from './generated/geometry.ts';
import type { EyeStyle, Mouth, Paint, Shape } from './look.ts';
import type { EyeShape, FoldColor } from './motion/types.ts';

export type Point = readonly [number, number];

interface BodyRest {
  /** Where the fold line cuts. */
  readonly fold: 'corner' | 'bottom';
  readonly foldScale: number;
  /** x between the eyes, y of the eyes. */
  readonly face: Point;
  /** Half the distance between the eyes. */
  readonly eyeGap: number;
  readonly tilt: number;
  /** x of the crease's right edge. */
  readonly crease: number;
}
export type BodyShape = BodyRest &
  (
    | { readonly corners: readonly (readonly [x: number, y: number, radius: number])[] }
    | { readonly circle: { readonly center: Point; readonly r: number; readonly wobble: number; readonly phase: number } }
  );

export type EyeDrawing =
  | { readonly kind: 'fill'; readonly d: string; readonly highlight: boolean }
  | { readonly kind: 'stroke'; readonly half: number; readonly width: number };

export type MouthShape =
  | { readonly kind: 'none' }
  | { readonly kind: 'dot' }
  | { readonly kind: 'stroke'; readonly from: Point; readonly control: Point; readonly to: Point };

type BrowEnd = readonly [x: number, y: number, lift: number];
type Brow = readonly [BrowEnd, BrowEnd];

/** The shapes and colours of data/geometry.json, typed so every closed set is covered. */
export interface Geometry {
  readonly colors: Record<'ink' | 'highlight' | 'white' | 'paused', string>;
  readonly paints: Record<Paint, string>;
  readonly foldColors: Record<Exclude<FoldColor, 'own'>, string>;
  readonly ownFoldWhite: number;
  readonly swell: { readonly sides: number; readonly ends: number };
  readonly shapes: Record<Shape, BodyShape>;
  readonly folds: Record<BodyRest['fold'], { readonly toward: Point; readonly room: Point }>;
  /** How much further than the face the eyes travel at a gaze of 1. */
  readonly gazeTravel: Point;
  readonly eyes: Record<EyeStyle, EyeDrawing>;
  readonly highlight: { readonly cx: number; readonly cy: number; readonly r: number };
  readonly drawnEyes: Record<Exclude<EyeShape, 'open'>, { readonly left: string; readonly right: string; readonly width: number }>;
  readonly mouthY: number;
  readonly mouthStroke: { readonly width: number; readonly bend: number };
  readonly mouths: Record<Mouth, MouthShape>;
  readonly mouthDot: { readonly cy: number; readonly rx: number; readonly ry: number };
  readonly mouthOpen: { readonly rx: Point; readonly ry: Point; readonly threshold: number };
  readonly mouthlessSize: number;
  readonly glasses: { readonly r: number; readonly width: number; readonly happyEyes: number };
  readonly brows: { readonly left: Brow; readonly right: Brow; readonly width: number };
  readonly crease: { readonly ink: number };
  readonly band: { readonly from: number; readonly to: number; readonly white: number };
  readonly spot: { readonly dx: number; readonly dy: number; readonly r: number };
  readonly separation: number;
  readonly sleep: readonly { readonly d: string; readonly width: number }[];
}

export const geometry: Geometry = geometryData;
export const colors = geometry.colors;
export const paintHex: Record<Paint, string> = geometry.paints;

export const round2 = (n: number): number => Math.round(n * 100) / 100;

const rgb = (hex: string): number[] => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
export function mixHex(a: string, b: string, t: number): string {
  const A = rgb(a);
  const B = rgb(b);
  return '#' + A.map((v, i) => Math.round(v + ((B[i] ?? v) - v) * t).toString(16).padStart(2, '0')).join('');
}

/** Whether an avatar of this size in px draws no mouth: the small faces of a channel. */
export const mouthless = (size: number): boolean => size <= geometry.mouthlessSize;
