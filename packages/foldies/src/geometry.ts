import type { Cheek, EyeStyle, Mouth, Paint, Shape } from './look.ts';
import { motion } from './motion/table.ts';
import type { EyeShape, Sign } from './motion/types.ts';

export const ink = '#17141B';
export const cream = '#FFF6E6';
export const blushPink = '#DF4467';
export const pausedGray = '#858B95';

export const outlines: Record<Shape, string> = {
  sprout: 'M57 91 C32 98 4 86 5 65 Q5 48 21 43 C6 14 35 3 48 29 C53 -8 91 1 76 34 Q98 35 94 58 Z',
  cat: 'M57 91 C37 96 3 91 4 62 Q4 44 16 37 Q11 14 29 12 Q40 11 46 21 Q67 17 76 11 Q93 4 88 35 Q98 43 94 58 Z',
  wave: 'M57 91 C21 97 5 82 5 59 Q5 32 29 32 C23 6 43 2 55 21 C74 -4 95 22 81 36 Q96 42 94 58 Z',
  flame: 'M57 91 Q9 100 6 64 C1 37 29 29 36 10 C42 -5 69 15 69 27 Q92 24 94 58 Z',
  clover: 'M57 91 C40 99 26 92 24 84 C-1 91 -1 58 14 52 C-4 33 15 20 28 25 C26 2 55 0 61 19 C75 5 94 22 85 37 Q98 45 94 58 Z',
  bolt: 'M57 91 Q35 101 31 83 C8 98 1 76 13 61 C-6 58 3 37 19 38 C6 19 30 10 38 26 C42 1 62 -3 65 24 C82 5 99 28 83 41 Q101 41 94 58 Z',
  curl: 'M57 91 Q17 99 13 75 C-1 66 1 44 16 40 C5 21 24 9 39 19 C53 -7 84 8 80 31 Q97 36 94 58 Z',
};

export const paintHex: Record<Paint, string> = {
  iris: '#B79CFF',
  peach: '#FF9F6E',
  mint: '#5FD4C0',
  sky: '#76C4FF',
  leaf: '#91D68A',
  sun: '#FFD563',
  pitanga: '#FF89AE',
  sand: '#F2E3C3',
  grape: '#D998FE',
  ice: '#A7E2E8',
};

export type Mark =
  | { readonly kind: 'circle'; readonly cx: number; readonly cy: number; readonly r: number; readonly fill: string }
  | { readonly kind: 'fill'; readonly d: string; readonly fill: string }
  | { readonly kind: 'stroke'; readonly d: string; readonly width: number; readonly color: string }
  | { readonly kind: 'ring'; readonly cx: number; readonly cy: number; readonly r: number; readonly width: number };

const dot = (cx: number, cy: number, r: number, fill = ink): Mark => ({ kind: 'circle', cx, cy, r, fill });
const fill = (d: string, color = ink): Mark => ({ kind: 'fill', d, fill: color });
const stroke = (d: string, width: number, color = ink): Mark => ({ kind: 'stroke', d, width, color });

/** Each eye in its own coordinates, centred on the eye: the pupil and its highlight. */
export const eyeMarks: Record<EyeStyle, { readonly pupil: Mark; readonly highlight: Mark }> = {
  sparkle: { pupil: dot(0, 0, 7.8), highlight: dot(-2, -3, 2.7, cream) },
  moon: { pupil: fill('M-7 4C-13 -10 8 -12 7 4 Q0 1 -7 4Z'), highlight: dot(-2, -3.5, 2.4, cream) },
  star: { pupil: dot(0, 0, 8.6), highlight: fill('M-6 -1 Q-1 -1 -1 -7 Q-1 -1 5 -1 Q-1 0 -1 5 Q-1 0 -6 -1', cream) },
  seed: { pupil: fill('M-6 1 Q-5 -10 3 -8 C11 -6 6 9 -1 8 Q-7 7 -6 1'), highlight: dot(1, -4, 2.3, cream) },
};

const spiral = 'M0 0m-1.6 0a1.6 1.6 0 1 1 3.2 0a3.4 3.4 0 1 1 -6.8 0a5.3 5.3 0 1 1 10.6 0';
/** Drawn eyes that replace the pupil, per eye (left, right): path and stroke width. */
export const drawnEyes: Record<Exclude<EyeShape, 'open'>, readonly [readonly [string, number], readonly [string, number]]> = {
  happy: [['M-6 3q6 -11 12 0', 4], ['M-6 3q6 -11 12 0', 4]],
  sleepy: [['M-6 1q6 6 12 0', 4], ['M-6 1q6 6 12 0', 4]],
  cross: [['M-5 -4l10 10m0 -10l-10 10', 4.5], ['M-5 -4l10 10m0 -10l-10 10', 4.5]],
  squeeze: [['M-5 -5L4 0L-5 5', 4], ['M5 -5L-4 0L5 5', 4]],
  spiral: [[spiral, 3], [spiral, 3]],
};

export const cheekMarks: Record<Cheek, readonly Mark[]> = {
  dashes: [stroke('M18 59l-2 4M24 59l-2 4', 3.3, blushPink)],
  freckles: [dot(16, 59, 2), dot(23, 62, 2), dot(18, 66, 1.7)],
  spot: [dot(20, 62, 4.8, blushPink)],
  heart: [fill('M20 60C13 53 11 62 20 67C30 60 24 55 20 60', blushPink)],
  plain: [],
};

export const eyeCentres = [[29, 49], [58, 49]] as const;
export const bodyPivot = [50, 95] as const;
export const spinPivot = [50, 55] as const;

/** Sign marks on the fold, before translate(3 4), with their pivot. Sequenced marks reveal with the sign phase. */
export const signs: Record<Sign, { readonly pivot: readonly [number, number]; readonly marks: readonly Mark[]; readonly sequence?: 'bubble' | 'lines' }> = {
  dots: { pivot: [70, 67], marks: [dot(69, 59, 3.8), dot(62, 71, 2.9), dot(76, 71, 2.4)] },
  exclamation: { pivot: [69, 67], marks: [stroke('M69 58V68', 5.6), dot(69, 75, 3)] },
  question: { pivot: [68, 66], marks: [stroke('M62 62C63 54 78 55 74 63Q73 65 68 68L68 69', 4.6), dot(68, 75, 2.8)] },
  check: { pivot: [69, 67], marks: [stroke('M60 67L66 73L78 60', 5)] },
  bars: { pivot: [68.5, 67], marks: [stroke('M64 61V73M73 61V73', 5)] },
  cross: { pivot: [68.5, 66.5], marks: [stroke('M62 60L75 73M75 60L62 73', 5)] },
  bubble: { pivot: [69, 66], marks: [{ kind: 'ring', cx: 69, cy: 66, r: 7, width: 3.4 }], sequence: 'bubble' },
  lines: { pivot: [69, 67], marks: [stroke('M60 60H78', 4), stroke('M60 67H78', 4), stroke('M60 74H71', 4)], sequence: 'lines' },
  hourglass: { pivot: [69.5, 67], marks: [stroke('M62 58H77L62 76H77Z', 3.4), dot(69.5, 67, 1.6)] },
};
export const lineLengths = [18, 18, 11] as const;

export const round2 = (n: number): number => Math.round(n * 100) / 100;

export function foldPath(open: number): string {
  const { rest, open: wide } = motion.fold;
  const p = rest.map((v, i) => round2(v + ((wide[i] ?? v) - v) * open));
  return `M${p[0]} ${p[1]}Q${p[2]} ${p[3]} ${p[4]} ${p[5]}Q${p[6]} ${p[7]} ${p[8]} ${p[9]}Q${p[10]} ${p[11]} ${p[12]} ${p[13]}Q${p[14]} ${p[15]} ${p[16]} ${p[17]}Z`;
}

/** The mouth line for a curve offset, or null when the mouth is not a line. */
export function mouthLine(mouth: Mouth, curve: number): { readonly d: string; readonly width: number } | null {
  switch (mouth) {
    case 'smile':
      return { d: `M39 56Q43.5 ${round2(56 + 7 * (1 + curve))} 48 56`, width: 3.4 };
    case 'double': {
      const h = round2(6 * (1 + curve));
      return { d: `M37 56q3 ${h} 6 0q3 ${h} 6 0`, width: 3.2 };
    }
    case 'none':
      return { d: curve < -0.25 ? `M40 59Q43.5 ${round2(59 + 6 * curve)} 47 59` : '', width: 3 };
    case 'dot':
      return null;
  }
}

const channels = (hex: string): number[] => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
export function mixHex(a: string, b: string, t: number): string {
  const A = channels(a);
  const B = channels(b);
  return '#' + A.map((v, i) => Math.round(v + ((B[i] ?? v) - v) * t).toString(16).padStart(2, '0')).join('');
}
