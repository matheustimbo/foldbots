import { motion } from './table.ts';
import type { CurveName, EyeShape, NumberTrack, ShapeTrack, Track } from './types.ts';

const cubic = (u: number, a: number, b: number): number => 3 * (1 - u) * (1 - u) * u * a + 3 * (1 - u) * u * u * b + u * u * u;

function bezier([x1, y1, x2, y2]: readonly [number, number, number, number]): (t: number) => number {
  return t => {
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    let lo = 0;
    let hi = 1;
    let u = t;
    for (let i = 0; i < 22; i++) {
      u = (lo + hi) / 2;
      if (cubic(u, x1, x2) < t) lo = u;
      else hi = u;
    }
    return cubic(u, y1, y2);
  };
}

const curves = new Map<CurveName, (t: number) => number>();
/** The easing function of a named curve, built on first use. */
export function ease(name: CurveName): (t: number) => number {
  let curve = curves.get(name);
  if (!curve) curves.set(name, (curve = bezier(motion.curves[name])));
  return curve;
}

export const isShapeTrack = (track: Track): track is ShapeTrack => track.channel === 'eyeShape';

/** The value of a track at time t (ms). Between two keys the value follows the arriving key's curve. */
export function sampleNumber(track: NumberTrack, t: number): number {
  const keys = track.keys;
  const first = keys[0];
  if (!first) return 0;
  if (t <= first[0]) return first[1];
  for (let i = 1; i < keys.length; i++) {
    const b = keys[i]!;
    if (t < b[0]) {
      const a = keys[i - 1]!;
      const curve = ease(b[2] ?? track.ease ?? 'smooth');
      return a[1] + (b[1] - a[1]) * curve((t - a[0]) / (b[0] - a[0]));
    }
  }
  return keys[keys.length - 1]![1];
}

/** A shape track holds each value until the next key; null hands the shape back to the state. */
export function sampleShape(track: ShapeTrack, t: number): EyeShape | null {
  let value: EyeShape | null = null;
  for (const [at, shape] of track.keys) {
    if (t >= at) value = shape;
  }
  return value;
}

export const trackEnd = (tracks: readonly Track[]): number =>
  Math.max(0, ...tracks.map(track => track.keys[track.keys.length - 1]?.[0] ?? 0));
