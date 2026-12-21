// Plays one engine fixture case: the script of inputs in, the recorded frames out. The generator
// writes data/fixtures.json with it and the fixture test replays the file's cases through it.
import { FoldieEngine, type Target } from '../../src/engine.ts';
import { numericChannels } from '../../src/generated/keys.ts';
import type { EyeShape, FoldColor, FoldieState, Modifier, NumericChannel, Reaction, Sign, TemperamentKey } from '../../src/motion/types.ts';
import { seeded } from '../../src/random.ts';

/** Every tick advances this many ms; dt is this over 1000. */
export const stepMs = 16;
/** Numeric values are written rounded to this many decimals. */
export const decimals = 6;
/** The largest difference in a numeric value that still matches, in the channel's own unit. */
export const tolerance = 1e-4;

/** One input, applied before the tick at `at` ms, in the order listed. `at` is a multiple of stepMs. */
export type FixtureEvent =
  | { readonly at: number; readonly do: 'setState'; readonly state: FoldieState }
  | { readonly at: number; readonly do: 'react'; readonly name: Reaction; readonly amp?: number; readonly force?: boolean }
  | { readonly at: number; readonly do: 'tap' }
  | { readonly at: number; readonly do: 'hold'; readonly name: Modifier; readonly on: boolean }
  | { readonly at: number; readonly do: 'drag'; readonly offset: Target | null }
  | { readonly at: number; readonly do: 'fingerLean'; readonly lean: number }
  | { readonly at: number; readonly do: 'scroll'; readonly amount: number; readonly direction: number }
  | { readonly at: number; readonly do: 'target'; readonly target: Target | null }
  | { readonly at: number; readonly do: 'reduced'; readonly reduced: boolean }
  | { readonly at: number; readonly do: 'size'; readonly size: number }
  | { readonly at: number; readonly do: 'temperament'; readonly temperament: TemperamentKey };

export interface FixtureScript {
  readonly name: string;
  readonly about: string;
  readonly state: FoldieState;
  readonly temperament: TemperamentKey;
  readonly size: number;
  readonly reduced: boolean;
  readonly seed: number;
  /** The last tick, in ms. Ticks run at 0, stepMs, 2 × stepMs, … up to it. */
  readonly until: number;
  /** Every how many ticks a frame is recorded, starting with the tick at 0. */
  readonly every: number;
  readonly events: readonly FixtureEvent[];
}

/** The recorded frames, one column per field: element i of every column belongs to tick t[i]. */
export interface FixtureFrames {
  readonly t: number[];
  readonly eyes: EyeShape[];
  readonly mouthDot: boolean[];
  readonly foldColor: FoldColor[];
  readonly sign: (Sign | null)[];
  readonly foldClose: number[];
  readonly small: boolean[];
  /** How many reactions play after the tick, the state's entry included. */
  readonly reactions: number[];
  readonly channels: Record<NumericChannel, number[]>;
}

export interface FixtureCase extends FixtureScript {
  readonly frames: StoredFrames;
}

const scale = 10 ** decimals;
/** Rounds to `decimals` places, and writes −0 as 0. */
export const round = (v: number): number => Math.round(v * scale) / scale || 0;

export function runCase(script: FixtureScript): FixtureFrames {
  const engine = new FoldieEngine({ state: script.state, temperament: script.temperament, size: script.size, now: 0, random: seeded(script.seed) });
  let reduced = script.reduced;
  let target: Target | null = null;
  const frames: FixtureFrames = {
    t: [],
    eyes: [],
    mouthDot: [],
    foldColor: [],
    sign: [],
    foldClose: [],
    small: [],
    reactions: [],
    channels: Object.fromEntries(numericChannels.map(c => [c, []])) as unknown as Record<NumericChannel, number[]>,
  };
  for (const e of script.events) if (e.at % stepMs !== 0 || e.at < 0 || e.at > script.until) throw new Error(`${script.name}: event at ${e.at} is not a tick`);
  for (let i = 0, now = 0; now <= script.until; i++, now += stepMs) {
    for (const e of script.events) {
      if (e.at !== now) continue;
      switch (e.do) {
        case 'setState':
          engine.setState(e.state, now, reduced);
          break;
        case 'react':
          engine.react(e.name, now, reduced, { ...(e.amp === undefined ? {} : { amp: e.amp }), ...(e.force === undefined ? {} : { force: e.force }) });
          break;
        case 'tap':
          engine.tap(now, reduced);
          break;
        case 'hold':
          engine.hold(e.name, e.on, now, reduced);
          break;
        case 'drag':
          engine.setDrag(e.offset);
          break;
        case 'fingerLean':
          engine.setFingerLean(e.lean);
          break;
        case 'scroll':
          engine.setScroll(e.amount, e.direction);
          break;
        case 'target':
          target = e.target;
          break;
        case 'reduced':
          reduced = e.reduced;
          break;
        case 'size':
          engine.setSize(e.size);
          break;
        case 'temperament':
          engine.setTemperament(e.temperament);
          break;
      }
    }
    const frame = engine.tick(now, stepMs / 1000, { reduced, target });
    if (i % script.every !== 0) continue;
    frames.t.push(now);
    frames.eyes.push(frame.eyes);
    frames.mouthDot.push(frame.mouthDot);
    frames.foldColor.push(frame.foldColor);
    frames.sign.push(frame.sign);
    frames.foldClose.push(round(frame.foldClose));
    frames.small.push(frame.small);
    frames.reactions.push(engine.reactionCount);
    for (const c of numericChannels) frames.channels[c].push(round(frame.values[c]));
  }
  return frames;
}

type Column<T> = T[] | T;
/** Frames as the file stores them: a column with one value throughout is written once, as that value. */
export type StoredFrames = { readonly t: number[]; readonly channels: Record<NumericChannel, Column<number>> } & {
  readonly [K in Exclude<keyof FixtureFrames, 't' | 'channels'>]: Column<FixtureFrames[K][number]>;
};

const pack = <T>(column: T[]): Column<T> => (column.length > 0 && column.every(v => v === column[0]) ? column[0]! : column);
const unpack = <T>(column: Column<T>, length: number): T[] => (Array.isArray(column) ? column : Array.from({ length }, () => column));

export function storeFrames(f: FixtureFrames): StoredFrames {
  return {
    t: f.t,
    eyes: pack(f.eyes),
    mouthDot: pack(f.mouthDot),
    foldColor: pack(f.foldColor),
    sign: pack(f.sign),
    foldClose: pack(f.foldClose),
    small: pack(f.small),
    reactions: pack(f.reactions),
    channels: Object.fromEntries(numericChannels.map(c => [c, pack(f.channels[c])])) as Record<NumericChannel, Column<number>>,
  };
}

export function loadFrames(f: StoredFrames): FixtureFrames {
  const n = f.t.length;
  return {
    t: f.t,
    eyes: unpack(f.eyes, n),
    mouthDot: unpack(f.mouthDot, n),
    foldColor: unpack(f.foldColor, n),
    sign: unpack(f.sign, n),
    foldClose: unpack(f.foldClose, n),
    small: unpack(f.small, n),
    reactions: unpack(f.reactions, n),
    channels: Object.fromEntries(numericChannels.map(c => [c, unpack(f.channels[c], n)])) as Record<NumericChannel, number[]>,
  };
}

/** Where a replayed case first differs from its recorded frames, or null when it matches. */
export function firstMismatch(expected: FixtureFrames, actual: FixtureFrames): string | null {
  const exact = ['t', 'eyes', 'mouthDot', 'foldColor', 'sign', 'small', 'reactions'] as const;
  for (const field of exact) {
    const a = actual[field];
    const e = expected[field];
    if (a.length !== e.length) return `${field}: ${a.length} frames, expected ${e.length}`;
    for (let i = 0; i < e.length; i++) if (a[i] !== e[i]) return `${field} at ${expected.t[i]} ms: ${String(a[i])}, expected ${String(e[i])}`;
  }
  const numeric: [string, readonly number[], readonly number[]][] = [['foldClose', expected.foldClose, actual.foldClose]];
  for (const c of numericChannels) numeric.push([c, expected.channels[c], actual.channels[c]]);
  for (const [name, e, a] of numeric) {
    if (a.length !== e.length) return `${name}: ${a.length} frames, expected ${e.length}`;
    for (let i = 0; i < e.length; i++) if (!(Math.abs(a[i]! - e[i]!) <= tolerance)) return `${name} at ${expected.t[i]} ms: ${a[i]}, expected ${e[i]}`;
  }
  return null;
}
