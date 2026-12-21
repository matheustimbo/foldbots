// The engine fixture cases: every state, reaction, modifier and state change, each temperament,
// reduced motion on and off, and scripts of input. Pure data built from the motion table, so the
// list follows the study when it grows.
import { modifierKeys, reactionKeys, stateKeys } from '../../src/generated/keys.ts';
import { temperaments } from '../../src/generated/look.ts';
import { motion } from '../../src/motion/table.ts';
import type { FoldieState, Modifier } from '../../src/motion/types.ts';
import { hash } from '../../src/random.ts';
import { stepMs, type FixtureEvent, type FixtureScript } from './run.ts';

type Draft = Omit<FixtureScript, 'seed' | 'temperament' | 'size' | 'reduced' | 'every' | 'events'> &
  Partial<Pick<FixtureScript, 'temperament' | 'size' | 'reduced' | 'every' | 'events'>>;

/** The seed is the case name's hash, so a case keeps its draws when others are added. */
const make = (d: Draft): FixtureScript => ({
  name: d.name,
  about: d.about,
  state: d.state,
  temperament: d.temperament ?? 'calm',
  size: d.size ?? 100,
  reduced: d.reduced ?? false,
  seed: hash(d.name) >>> 0,
  until: d.until,
  every: d.every ?? 5,
  events: d.events ?? [],
});

/** Rounds a time in ms up to the next tick. */
const tick = (ms: number): number => Math.ceil(ms / stepMs) * stepMs;
const end = (tracks: readonly { readonly keys: readonly (readonly unknown[])[] }[]): number =>
  Math.max(0, ...tracks.map(t => (t.keys[t.keys.length - 1]?.[0] as number | undefined) ?? 0));

/** A modifier tied to one state is held in that state. */
const stateFor = (m: Modifier): FoldieState => motion.modifiers[m].onlyIn ?? 'idle';

export function fixtureCases(): FixtureScript[] {
  const cases: FixtureScript[] = [];
  const add = (d: Draft): void => void cases.push(make(d));

  for (const state of stateKeys) {
    add({ name: `state/${state}`, about: `${state} at rest: pose, cycle and blinks`, state, until: 3200 });
    add({ name: `state/${state}/reduced`, about: `${state} under reduced motion: the still frame`, state, reduced: true, until: 480, every: 15 });
  }

  for (const temperament of temperaments) {
    add({
      name: `temperament/${temperament}`,
      about: `thinking with the ${temperament} temperament: pace, springs and amplitude, then a tap and a pet`,
      state: 'thinking',
      temperament,
      until: 3200,
      events: [
        { at: 480, do: 'tap' },
        { at: 1280, do: 'hold', name: 'petting', on: true },
        { at: 2240, do: 'hold', name: 'petting', on: false },
      ],
    });
  }

  for (const [state, size] of [['working', 48], ['idle', 24], ['writing', 64], ['writing', 65]] as const)
    add({ name: `size/${state}/${size}`, about: `${state} at ${size} px: small avatars draw a jitter and a phase`, state, size, until: 2400 });

  for (const name of reactionKeys) {
    const def = motion.reactions[name];
    add({ name: `reaction/${name}`, about: `${name} on idle`, state: 'idle', until: tick(160 + end(def.tracks) + 320), events: [{ at: 160, do: 'react', name }] });
    if (def.reduced)
      add({
        name: `reaction/${name}/reduced`,
        about: `${name} under reduced motion: its still pose for its duration`,
        state: 'idle',
        reduced: true,
        until: tick(160 + (def.reduced.duration ?? end(def.tracks)) + 160),
        events: [{ at: 160, do: 'react', name }],
      });
  }

  for (const name of modifierKeys) {
    const state = stateFor(name);
    add({
      name: `modifier/${name}`,
      about: `${name} held in ${state}, then let go`,
      state,
      until: 3200,
      events: [
        { at: 160, do: 'hold', name, on: true },
        { at: 1760, do: 'hold', name, on: false },
      ],
    });
    add({
      name: `modifier/${name}/reduced`,
      about: `${name} under reduced motion: on and off at once`,
      state,
      reduced: true,
      until: 960,
      every: 10,
      events: [
        { at: 160, do: 'hold', name, on: true },
        { at: 480, do: 'hold', name, on: false },
      ],
    });
  }

  for (const to of stateKeys) {
    if (to === 'working') continue;
    add({
      name: `transition/working-${to}`,
      about: `working to ${to}: the fold closes, swaps colour and sign, reopens; then ${to}'s entry`,
      state: 'working',
      until: 1440,
      every: 2,
      events: [{ at: 320, do: 'setState', state: to }],
    });
  }
  add({
    name: 'transition/idle-error/reduced',
    about: 'a state change under reduced motion swaps the fold at once',
    state: 'idle',
    reduced: true,
    until: 640,
    every: 2,
    events: [{ at: 320, do: 'setState', state: 'error' }],
  });

  const scripts: [string, string, Partial<Draft> & Pick<Draft, 'state' | 'until'>, FixtureEvent[]][] = [
    ['drag', 'dragged and let go: the jelly spring and its stretch', { state: 'idle', until: 1600, every: 2 }, [
      { at: 160, do: 'hold', name: 'dragged', on: true },
      { at: 160, do: 'drag', offset: { dx: 20, dy: -10 } },
      { at: 320, do: 'drag', offset: { dx: 30, dy: 5 } },
      { at: 640, do: 'drag', offset: null },
      { at: 640, do: 'hold', name: 'dragged', on: false },
      { at: 640, do: 'react', name: 'released' },
    ]],
    ['drag/extreme', 'a drag far past every range: the channels clamp', { state: 'idle', until: 960, every: 2 }, [
      { at: 160, do: 'drag', offset: { dx: 5000, dy: -5000 } },
      { at: 480, do: 'drag', offset: null },
    ]],
    ['scroll', 'scroll inertia down, then up', { state: 'working', until: 1600 }, [
      { at: 160, do: 'scroll', amount: 1, direction: 1 },
      { at: 480, do: 'scroll', amount: 0, direction: 1 },
      { at: 800, do: 'scroll', amount: 0.6, direction: -1 },
      { at: 960, do: 'scroll', amount: 0, direction: -1 },
    ]],
    ['pointer', 'gaze, face and lean follow a target, then let go', { state: 'idle', temperament: 'curious', until: 2400, every: 3 }, [
      { at: 160, do: 'target', target: { dx: 120, dy: -40 } },
      { at: 800, do: 'target', target: { dx: -200, dy: 80 } },
      { at: 1600, do: 'target', target: null },
    ]],
    ['pointer/shy', 'a shy avatar looks away from what it is shown', { state: 'idle', temperament: 'shy', until: 1600, every: 3 }, [
      { at: 0, do: 'react', name: 'arrive' },
      { at: 160, do: 'target', target: { dx: 60, dy: 0 } },
    ]],
    ['petting', 'a long press: petting leans toward the finger', { state: 'idle', until: 2400 }, [
      { at: 160, do: 'hold', name: 'petting', on: true },
      { at: 320, do: 'fingerLean', lean: 0.8 },
      { at: 800, do: 'fingerLean', lean: -0.6 },
      { at: 1440, do: 'hold', name: 'petting', on: false },
    ]],
    ['taps', 'taps inside the window until dizzy', { state: 'idle', temperament: 'lively', until: 3200 }, [
      { at: 160, do: 'tap' },
      { at: 320, do: 'tap' },
      { at: 480, do: 'tap' },
      { at: 640, do: 'tap' },
    ]],
    ['flood', 'every reaction at once: at most limits.reactions play, the latest win', { state: 'working', until: 2400, every: 3 },
      reactionKeys.map(name => ({ at: 160, do: 'react' as const, name, force: true }))],
    ['flood/repeat', 'the same reaction over and over restarts instead of stacking', { state: 'idle', until: 1600, every: 3 },
      Array.from({ length: 20 }, (_, i) => ({ at: 160 + 32 * i, do: 'react' as const, name: 'tap' as const, force: true }))],
    ['reduced/toggle', 'reduced motion turned on mid-cycle and off again', { state: 'working', until: 2400 }, [
      { at: 800, do: 'reduced', reduced: true },
      { at: 1600, do: 'reduced', reduced: false },
    ]],
    ['size/change', 'grows small mid-run: a new jitter and phase are drawn', { state: 'working', until: 1600 }, [{ at: 480, do: 'size', size: 48 }]],
    ['temperament/change', 'calm to lively mid-run', { state: 'thinking', until: 1600 }, [{ at: 480, do: 'temperament', temperament: 'lively' }]],
    ['modifier/variant', 'petting resolves to its temperament variant', { state: 'idle', temperament: 'lively', until: 1600 }, [
      { at: 160, do: 'hold', name: 'petting', on: true },
      { at: 960, do: 'hold', name: 'petting', on: false },
    ]],
    ['modifier/state-bound', 'a modifier tied to a state ends when the state changes', { state: 'working', until: 1600 }, [
      { at: 160, do: 'hold', name: 'longTask', on: true },
      { at: 800, do: 'setState', state: 'done' },
    ]],
    ['cooldown', 'a reaction cooling down does not play again unless forced', { state: 'idle', until: 1600 }, [
      { at: 160, do: 'react', name: 'received' },
      { at: 320, do: 'react', name: 'received' },
      { at: 640, do: 'react', name: 'received', force: true, amp: 0.5 },
    ]],
  ];
  for (const [name, about, draft, events] of scripts) add({ ...draft, name: `events/${name}`, about, events });

  return cases;
}
