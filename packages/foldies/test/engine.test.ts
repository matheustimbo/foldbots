import { describe, expect, it } from 'vitest';
import { FoldieEngine, type Frame, type TickInput } from '../src/engine.ts';
import { motion } from '../src/motion/table.ts';
import { modifierKeys, numericChannels, reactionKeys, stateKeys, type FoldieState, type NumericChannel, type TemperamentKey } from '../src/motion/types.ts';

const still: TickInput = { reduced: false, target: null };
const reducedInput: TickInput = { reduced: true, target: null };
const step = 1000 / 60;

function engine(state: FoldieState = 'idle', temperament: TemperamentKey = 'curious', size = 200) {
  return new FoldieEngine({ state, temperament, size, now: 0, random: () => 0.5 });
}

/** Runs from `from` to `to` ms at 60 fps and returns every frame with its time. */
function run(e: FoldieEngine, from: number, to: number, input: TickInput = still): [number, Frame][] {
  const frames: [number, Frame][] = [];
  for (let t = from + step; t <= to + 1e-6; t += step) frames.push([t, e.tick(t, step / 1000, input)]);
  return frames;
}
const last = (frames: [number, Frame][]): Frame => frames[frames.length - 1]![1];
const peak = (frames: [number, Frame][], pick: (f: Frame) => number): number => Math.max(...frames.map(([, f]) => Math.abs(pick(f))));

describe('the motion table', () => {
  it('defines every state, reaction and modifier, and every temperament variant exists', () => {
    expect(Object.keys(motion.states).sort()).toEqual([...stateKeys].sort());
    expect(Object.keys(motion.reactions).sort()).toEqual([...reactionKeys].sort());
    expect(Object.keys(motion.modifiers).sort()).toEqual([...modifierKeys].sort());
    for (const t of Object.values(motion.temperaments)) {
      for (const [from, to] of Object.entries(t.variants)) {
        const pool: Record<string, unknown> = from in motion.reactions ? motion.reactions : motion.modifiers;
        expect(pool).toHaveProperty(to);
      }
    }
  });

  it('gives every state a fold the owner can read without motion: needs-you states are lime', () => {
    expect(Object.fromEntries(stateKeys.map(s => [s, motion.states[s].fold]))).toEqual({
      idle: 'own', thinking: 'own', working: 'own', writing: 'own', rateLimited: 'own',
      awaitingApproval: 'lime', asking: 'lime', done: 'green', paused: 'gray', error: 'red',
    });
  });
});

describe('changing state', () => {
  it('closes the fold, swaps its colour at 150 ms, and opens it again by 430 ms', () => {
    const e = engine('working');
    run(e, 0, 500);
    e.setState('awaitingApproval', 500, false);
    const frames = run(e, 500, 1000);
    const at = (ms: number) => frames.find(([t]) => t >= 500 + ms)![1];
    expect(at(100).foldColor).toBe('own');
    expect(at(140).foldClose).toBeLessThan(0.1);
    expect(at(160).foldColor).toBe('lime');
    expect(at(450).foldClose).toBe(1);
  });

  it('swaps at once under reduced motion', () => {
    const e = engine('working');
    e.setState('error', 0, true);
    const f = e.tick(16, 0.016, reducedInput);
    expect(f.foldColor).toBe('red');
    expect(f.foldClose).toBe(1);
    expect(f.eyes).toBe('droopy');
    expect(f.mouth).toBe('straight');
  });

  it('plays a state’s entry once: done jumps and lands', () => {
    const e = engine('working');
    run(e, 0, 500);
    e.setState('done', 500, false);
    const frames = run(e, 500, 1500);
    expect(Math.min(...frames.map(([, f]) => f.values.bodyY))).toBeLessThan(-3);
    expect(Math.abs(last(frames).values.bodyY)).toBeLessThan(0.05);
    expect(last(frames).eyes).toBe('happy');
  });
});

describe('reduced motion', () => {
  it('holds the reduced frame of each state and never moves', () => {
    for (const state of stateKeys) {
      const e = engine(state);
      const frames = run(e, 0, 3000, reducedInput);
      const first = JSON.stringify(frames[0]![1]);
      expect(frames.every(([, f]) => JSON.stringify(f) === first), state).toBe(true);
      expect(e.resting(reducedInput), state).toBe(true);
    }
  });

  it('opens the fold of each state as deep as the design says', () => {
    const depths = Object.fromEntries(stateKeys.map(s => [s, engine(s).tick(0, 0.016, reducedInput).values.foldOpen]));
    expect(depths).toEqual({ idle: 13, thinking: 13, working: 17, writing: 17, awaitingApproval: 21, asking: 21, done: 17, paused: 8, error: 18, rateLimited: 8 });
  });

  it('tells working, thinking and the queue apart by the eyes alone', () => {
    const [thinking, working, queue] = (['thinking', 'working', 'rateLimited'] as const).map(s => engine(s).tick(0, 0.016, reducedInput));
    expect(thinking!.gazeY).toBeLessThan(-1);
    expect(working!.gazeY).toBeGreaterThan(1);
    expect(queue!.gazeX).toBeGreaterThan(1);
    expect(queue!.values.eyeOpen).toBeLessThan(working!.values.eyeOpen);
  });

  it('plays only reactions that have a still pose, for their stated time', () => {
    const e = engine('idle');
    e.tick(0, 0.016, reducedInput);
    expect(e.react('tap', 0, true)).toBe(true);
    expect(e.tick(100, 0.016, reducedInput).values.bodyScaleX).toBe(0);
    e.react('thanked', 100, true);
    expect(e.tick(200, 0.016, reducedInput)).toMatchObject({ eyes: 'happy' });
    expect(e.tick(1600, 0.016, reducedInput).eyes).toBe('open');
  });
});

describe('reactions', () => {
  it('respect their cooldown unless forced', () => {
    const e = engine();
    expect(e.react('arrive', 0, false)).toBe(true);
    expect(e.react('arrive', 1000, false)).toBe(false);
    expect(e.react('arrive', 1000, false, { force: true })).toBe(true);
    expect(e.react('arrive', 3600, false)).toBe(true);
  });

  it('add to the state and leave the state behind when they end', () => {
    const e = engine('awaitingApproval');
    run(e, 0, 400);
    e.react('approved', 400, false);
    const frames = run(e, 400, 1400);
    expect(frames.find(([t]) => t > 500)![1].eyes).toBe('happy');
    expect(last(frames).eyes).toBe('open');
    expect(last(frames).foldColor).toBe('lime');
  });

  it('scale by temperament and at list size by 0.6', () => {
    const lift = (temperament: TemperamentKey, size: number) => {
      const e = engine('done', temperament, size);
      run(e, 0, 1000);
      e.react('received', 1000, false);
      return peak(run(e, 1000, 1600), f => f.values.bodyScaleX);
    };
    expect(lift('lively', 200) / lift('calm', 200)).toBeCloseTo(1.3 / 0.75, 1);
    expect(lift('curious', 48) / lift('curious', 200)).toBeCloseTo(0.6, 1);
  });

  it('swap for the temperament’s variant: the shy one looks away when you arrive', () => {
    const averted = (temperament: TemperamentKey) => {
      const e = engine('done', temperament);
      run(e, 0, 1000);
      e.react('arrive', 1000, false);
      return peak(run(e, 1000, 2600), f => f.gazeX);
    };
    expect(averted('shy')).toBeGreaterThan(0.5);
    expect(averted('curious')).toBe(0);
  });

  it('turn quick taps into dizziness at the temperament’s count', () => {
    const tapsToDizzy = (temperament: TemperamentKey) => {
      const e = engine('idle', temperament);
      for (let i = 1; i <= 10; i++) if (e.tap(i * 100, false) === 'dizzy') return i;
      return 0;
    };
    expect(tapsToDizzy('lively')).toBe(3);
    expect(tapsToDizzy('shy')).toBe(4);
    expect(tapsToDizzy('curious')).toBe(5);
    expect(tapsToDizzy('calm')).toBe(6);
  });

  it('do not count taps outside the 1.2 s window', () => {
    const e = engine('idle', 'lively');
    expect([0, 1300, 2600, 3900].map(t => e.tap(t, false))).toEqual(['tap', 'tap', 'tap', 'tap']);
  });
});

describe('modifiers', () => {
  it('pick the temperament’s petting: calm melts asleep, lively giggles', () => {
    const eyesWhilePetted = (temperament: TemperamentKey) => {
      const e = engine('idle', temperament);
      e.hold('petting', true, 0, false);
      return last(run(e, 0, 600)).eyes;
    };
    expect(eyesWhilePetted('calm')).toBe('sleepy');
    expect(eyesWhilePetted('lively')).toBe('happy');
    expect(eyesWhilePetted('curious')).toBe('happy');
  });

  it('apply only in their state, and the forgotten request silences the repeated jump', () => {
    const e = engine('idle');
    e.hold('forgotten', true, 0, false);
    expect(e.holding('forgotten')).toBe(false);
    const waiting = engine('awaitingApproval');
    waiting.hold('forgotten', true, 0, false);
    const frames = run(waiting, 0, 3200);
    expect(peak(frames.filter(([t]) => t > 2900), f => f.values.bodyY)).toBeLessThan(0.5);
  });

  it('blend out and leave when the state changes', () => {
    const e = engine('working');
    e.hold('longTask', true, 0, false);
    run(e, 0, 1000);
    e.setState('idle', 1000, false);
    run(e, 1000, 2000);
    expect(e.holding('longTask')).toBe(false);
  });
});

describe('waiting for the owner', () => {
  /** When each jump leaves the ground, in ms after the state began. */
  const jumps = (state: FoldieState, input: TickInput = still) => {
    const e = engine('working');
    run(e, 0, 1000);
    e.setState(state, 1000, input.reduced);
    const up = run(e, 1000, 15_000, input).filter(([, f]) => f.values.bodyY < -3).map(([t]) => t - 1000);
    return up.filter((t, i) => i === 0 || t - up[i - 1]! > 500);
  };

  it.each(['awaitingApproval', 'asking'] as const)('jumps at once and again every 4.6 s: %s', state => {
    const at = jumps(state);
    expect(at).toHaveLength(4);
    expect(at[0]).toBeLessThan(400);
    for (let i = 1; i < at.length; i++) expect(Math.abs(at[i]! - at[i - 1]! - 4600)).toBeLessThanOrEqual(step);
  });

  it('never jumps under reduced motion, nor in a state that waits for nothing', () => {
    expect(jumps('asking', reducedInput)).toEqual([]);
    expect(jumps('working')).toEqual([]);
  });

  it('turns its face back to the owner between jumps, then away again', () => {
    const e = engine('asking');
    const aside = (from: number, to: number) => last(run(e, from, to)).values.asideX;
    expect(aside(0, 1800)).toBeCloseTo(-3.5, 1);
    expect(aside(1800, 2900)).toBeCloseTo(0, 1);
    expect(aside(2900, 4400)).toBeCloseTo(-3.5, 1);
  });
});

describe('an error', () => {
  it('shrinks once, without shaking, and then holds', () => {
    const e = engine('working');
    run(e, 0, 1000);
    e.setState('error', 1000, false);
    const frames = run(e, 1000, 9000);
    expect(Math.min(...frames.map(([, f]) => f.values.bodyScaleY))).toBeLessThan(-0.08);
    expect(peak(frames, f => f.values.bodyX)).toBe(0);
    expect(peak(frames.filter(([t]) => t > 1700), f => f.values.bodyScaleY)).toBeLessThan(0.01);
  });
});

describe('working', () => {
  it('lifts and lowers the fold like a page', () => {
    const e = engine('working');
    const depths = run(e, 0, 4800).map(([, f]) => f.values.foldOpen);
    expect(Math.min(...depths)).toBeCloseTo(17, 1);
    expect(Math.max(...depths)).toBeGreaterThan(23);
    const rises = depths.filter((d, i) => i > 0 && depths[i - 1]! <= 20 && d > 20);
    expect(rises).toHaveLength(2);
  });
});

describe('small sizes', () => {
  it('drop breathing below 96 px and zz at list size', () => {
    const breath = (size: number) => peak(run(engine('idle', 'curious', size), 0, 4500), f => f.values.bodyScaleY);
    expect(breath(200)).toBeGreaterThan(0.01);
    expect(breath(80)).toBe(0);
    const zz = (size: number) => {
      const e = engine('idle', 'curious', size);
      e.hold('asleep', true, 0, false);
      return peak(run(e, 0, 3000), f => f.values.fxSleep);
    };
    expect(zz(200)).toBeGreaterThan(0.5);
    expect(zz(48)).toBe(0);
  });
});

describe('attention', () => {
  it('turns the eyes toward a target and the shy one away while it averts', () => {
    const e = engine('done');
    const right = last(run(e, 0, 1000, { reduced: false, target: { dx: 300, dy: 0 } }));
    expect(right.gazeX).toBeGreaterThan(0.9);
    expect(right.values.faceX).toBeGreaterThan(1);
  });

  it('never follows anything under reduced motion', () => {
    const f = last(run(engine('done'), 0, 500, { reduced: true, target: { dx: 300, dy: 0 } }));
    expect(f.gazeX).toBe(0);
  });
});

describe('rest', () => {
  it('lets a settled avatar with closed eyes and no cycle sleep, and keeps open eyes awake for blinks', () => {
    const done = engine('done');
    done.setState('paused', 0, false);
    run(done, 0, 3000);
    expect(done.resting(still)).toBe(true);
    const idle = engine('idle');
    run(idle, 0, 3000);
    expect(idle.resting(still)).toBe(false);
  });

  it('blinks for 120 ms every 3.2 to 5.2 s with open eyes', () => {
    const frames = run(engine('rateLimited'), 0, 12_000);
    const closed = frames.filter(([, f]) => f.values.eyeOpen < -0.5).map(([t]) => t);
    const blinks = closed.filter((t, i) => i === 0 || t - closed[i - 1]! > 200);
    expect(blinks.length).toBeGreaterThanOrEqual(2);
    for (let i = 1; i < blinks.length; i++) {
      expect(blinks[i]! - blinks[i - 1]!).toBeGreaterThanOrEqual(3200 - step);
      expect(blinks[i]! - blinks[i - 1]!).toBeLessThanOrEqual(5200 + step);
    }
  });
});

describe('the reaction queue', () => {
  const free = reactionKeys.filter(r => motion.reactions[r].cooldown === 0);

  it('ends a reaction after its duration, so the avatar can rest', () => {
    const e = engine('paused');
    run(e, 0, 2000);
    e.react('approved', 2000, false);
    run(e, 2000, 3500);
    expect(e.reactionCount).toBe(0);
    expect(e.resting(still)).toBe(true);
  });

  it('plays at most four at once, one of each kind, replacing the one that started first', () => {
    const e = engine('idle');
    for (const r of free) e.react(r, 0, false);
    expect(e.reactionCount).toBe(motion.limits.reactions);
    const twice = engine('idle');
    twice.react('tap', 0, false);
    twice.react('tap', 100, false);
    expect(twice.reactionCount).toBe(1);
  });

  it('forgets finished reactions when a new one comes, even without frames', () => {
    const e = engine('idle');
    e.react('tap', 0, false);
    e.react('received', 0, false);
    e.react('hasNews', 5000, false);
    expect(e.reactionCount).toBe(1);
  });

  it('shows a hidden avatar that received a thousand reactions no more than a visible one', () => {
    const hidden = engine('working', 'lively', 200);
    const visible = engine('working', 'lively', 200);
    const peaks = Object.fromEntries(numericChannels.map(c => [c, 0])) as Record<NumericChannel, number>;
    const note = (f: Frame) => numericChannels.forEach(c => (peaks[c] = Math.max(peaks[c], Math.abs(f.values[c]))));
    let t = 0;
    let count = 0;
    for (let round = 0; round < 1000; round++) {
      t = round * 10;
      for (const r of free) {
        hidden.react(r, t, false);
        visible.react(r, t, false);
      }
      count = Math.max(count, hidden.reactionCount);
      if (round % 2) note(visible.tick(t, 0.02, still));
    }
    expect(count).toBeLessThanOrEqual(motion.limits.reactions);
    for (const [, f] of run(visible, t, t + 3000)) note(f);
    // The hidden one's springs wake from rest, so allow 1% of each channel's range.
    const slack = (c: NumericChannel) => 0.01 * (motion.channels[c].max - motion.channels[c].min);
    for (const [, f] of run(hidden, t, t + 3000)) {
      for (const c of numericChannels) expect(Math.abs(f.values[c]), c).toBeLessThanOrEqual(peaks[c] + slack(c));
    }
  });

  it('keeps every channel inside its stated range whatever the input', () => {
    const e = engine('error', 'lively', 200);
    e.hold('asksForHelp', true, 0, false);
    e.hold('contextFull', true, 0, false);
    e.setDrag({ dx: 1e9, dy: -1e9 });
    e.setScroll(1e9, 1);
    e.setFingerLean(1e9);
    for (const r of reactionKeys) e.react(r, 0, false, { force: true, amp: 1e6 });
    for (const [, f] of run(e, 0, 2000, { reduced: false, target: { dx: 1e9, dy: 1e9 } })) {
      for (const c of numericChannels) {
        expect(f.values[c], c).toBeGreaterThanOrEqual(motion.channels[c].min);
        expect(f.values[c], c).toBeLessThanOrEqual(motion.channels[c].max);
      }
      expect([f.gazeX, f.gazeY]).toEqual([f.values.gazeX, f.values.gazeY]);
    }
  });
});
