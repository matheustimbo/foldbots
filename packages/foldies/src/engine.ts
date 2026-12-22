import { motion as table } from './motion/table.ts';
import { isShapeTrack, sampleNumber, sampleShape, trackEnd } from './motion/sample.ts';
import {
  numericChannels,
  type EyeShape,
  type FoldColor,
  type FoldieState,
  type Modifier,
  type ModifierDef,
  type NumericChannel,
  type Reaction,
  type ReactionDef,
  type ReducedPose,
  type StateDef,
  type TemperamentKey,
  type MotionTable,
  type Temperament,
  type Track,
} from './motion/types.ts';

const motion: MotionTable = table;

/** Sizes up to this many px follow the study's list rules: 60% amplitude, no breathing, no zz. */
export const smallSize = 64;

export type Channels = Record<NumericChannel, number>;

export interface Frame {
  readonly values: Channels;
  readonly gazeX: number;
  readonly gazeY: number;
  readonly eyes: EyeShape;
  /** The mouth the state draws over the look's own, or null. */
  readonly mouth: StateDef['mouth'];
  readonly foldColor: FoldColor;
  readonly foldClose: number;
  readonly small: boolean;
}

/** Where the avatar's attention points, in px from the avatar's centre. */
export interface Target {
  readonly dx: number;
  readonly dy: number;
}

export interface TickInput {
  readonly reduced: boolean;
  readonly target: Target | null;
}

interface SpringState {
  x: number;
  v: number;
}

interface ActiveReaction {
  /** The reaction after the temperament's variant, or null for a state's entry. */
  readonly name: Reaction | null;
  readonly def: { readonly tracks: readonly Track[]; readonly duration: number };
  readonly start: number;
  readonly amp: number;
  readonly entry: boolean;
  readonly reduced: ReducedPose | null;
}

interface ActiveModifier {
  readonly name: Modifier;
  readonly base: Modifier;
  readonly def: ModifierDef;
  readonly start: number;
  on: boolean;
  weight: number;
}

const zeroChannels = (): Channels => Object.fromEntries(numericChannels.map(c => [c, 0])) as Channels;
const clamp = (v: number, a: number, b: number): number => (v < a ? a : v > b ? b : v);

/** Every summed channel ends inside the range data/motion.json states for it. */
function clampChannels(out: Channels): void {
  for (const c of numericChannels) {
    const { min, max } = motion.channels[c];
    out[c] = clamp(out[c], min, max);
  }
}

export function stepSpring(s: SpringState, target: number, k: number, c: number, dt: number): void {
  const steps = Math.max(1, Math.ceil(dt / 0.016));
  const h = dt / steps;
  for (let i = 0; i < steps; i++) {
    s.v += (k * (target - s.x) - c * s.v) * h;
    s.x += s.v * h;
  }
}

const settled = (s: SpringState, target: number): boolean => Math.abs(s.x - target) < 1e-3 && Math.abs(s.v) < 1e-3;

export interface EngineOptions {
  readonly state: FoldieState;
  readonly temperament: TemperamentKey;
  readonly size: number;
  readonly now: number;
  readonly random: () => number;
}

/**
 * One Foldie's motion: the state's pose and cycle, modifiers, reactions, blink, gaze and springs,
 * summed per channel as the study defines. Pure: time and input come in, a frame goes out.
 */
export class FoldieEngine {
  state: FoldieState;
  private def: StateDef;
  private stateStart: number;
  private temperamentKey: TemperamentKey;
  private size: number;
  private readonly random: () => number;
  private readonly springs: Record<NumericChannel, SpringState>;
  private readonly gaze = { x: 0, y: 0, vx: 0, vy: 0 };
  private attentionWeight = 0;
  private reactions: ActiveReaction[] = [];
  private readonly modifiers = new Map<Modifier, ActiveModifier>();
  private readonly cooldowns = new Map<Reaction, number>();
  private taps: number[] = [];
  private nextBlink: number;
  private blinkStart = -1e9;
  private flip: { start: number; to: StateDef['fold']; swapped: boolean } | null = null;
  private fold: StateDef['fold'];
  private jitter = 1;
  private phase = 0;
  private drag: Target | null = null;
  private readonly dragSpring = { x: 0, y: 0, vx: 0, vy: 0 };
  private readonly inertia = { x: 0, v: 0, target: 0, dir: 1 };
  private fingerLean = 0;
  private lastFrame: Frame | null = null;

  constructor(o: EngineOptions) {
    this.random = o.random;
    this.temperamentKey = o.temperament;
    this.size = o.size;
    this.state = o.state;
    this.def = motion.states[o.state];
    this.fold = this.def.fold;
    this.stateStart = o.now;
    this.springs = Object.fromEntries(numericChannels.map(c => [c, { x: this.def.pose[c] ?? 0, v: 0 }])) as Record<NumericChannel, SpringState>;
    this.nextBlink = o.now + 800 + this.random() * 4000;
    this.applySize();
  }

  private get temperament(): Temperament {
    return motion.temperaments[this.temperamentKey];
  }

  get small(): boolean {
    return this.size <= smallSize;
  }

  private applySize(): void {
    this.jitter = this.small ? 0.85 + this.random() * 0.3 : 1;
    this.phase = this.small ? this.random() * 10000 : 0;
  }

  setSize(size: number): void {
    if (size === this.size) return;
    this.size = size;
    this.applySize();
  }

  setTemperament(temperament: TemperamentKey): void {
    this.temperamentKey = temperament;
  }

  setState(state: FoldieState, now: number, reduced: boolean): void {
    if (state === this.state) return;
    this.state = state;
    this.def = motion.states[state];
    this.stateStart = now;
    for (const m of this.modifiers.values()) if (m.def.onlyIn && m.def.onlyIn !== state) m.on = false;
    this.reactions = this.reactions.filter(r => !r.entry);
    if (reduced) {
      this.flip = null;
      this.fold = this.def.fold;
    } else {
      this.flip = { start: now, to: this.def.fold, swapped: false };
    }
    if (this.def.entry && !reduced) {
      this.reactions.push({
        name: null,
        def: { tracks: this.def.entry, duration: trackEnd(this.def.entry) },
        start: now,
        amp: this.amplitude(),
        entry: true,
        reduced: null,
      });
    }
  }

  private amplitude(extra = 1): number {
    return this.temperament.amp * extra * (this.small ? motion.smallAmp : 1);
  }

  private variant<K extends Reaction | Modifier>(name: K): K {
    return (this.temperament.variants[name] as K | undefined) ?? name;
  }

  /** How many reactions play now, the state's entry included. */
  get reactionCount(): number {
    return this.reactions.length;
  }

  private finished(r: ActiveReaction, now: number): boolean {
    if (r.reduced) return now - r.start > (r.reduced.duration ?? r.def.duration);
    return (now - r.start) * (r.entry ? 1 : this.temperament.pace) > r.def.duration;
  }

  /**
   * Plays a reaction once on top of the state. Returns false when it is cooling down. A reaction of
   * the same kind that is still playing starts over instead of playing twice. At most
   * `limits.reactions` play at once besides the state's entry: a new kind replaces the one that
   * started first.
   */
  react(name: Reaction, now: number, reduced: boolean, opts: { amp?: number; force?: boolean } = {}): boolean {
    const resolved = this.variant(name);
    const def: ReactionDef = motion.reactions[resolved];
    if (!opts.force && (this.cooldowns.get(name) ?? 0) > now) return false;
    this.cooldowns.set(name, now + def.cooldown);
    if (reduced && !def.reduced) return true;
    const kept = this.reactions.filter(r => r.name !== resolved && !this.finished(r, now));
    const others = kept.filter(r => !r.entry);
    if (others.length >= motion.limits.reactions) kept.splice(kept.indexOf(others[0]!), 1);
    kept.push(
      reduced
        ? { name: resolved, def, start: now, amp: 1, entry: false, reduced: def.reduced }
        : { name: resolved, def, start: now, amp: this.amplitude(opts.amp ?? 1), entry: false, reduced: null },
    );
    this.reactions = kept;
    return true;
  }

  /** A short tap: a squash, or dizziness after the temperament's count of taps inside the window. */
  tap(now: number, reduced: boolean): Reaction {
    this.taps = this.taps.filter(t => now - t < motion.guided.tapWindowMs);
    this.taps.push(now);
    if (this.taps.length >= this.temperament.tapsToDizzy && this.react('dizzy', now, reduced)) {
      this.taps = [];
      return 'dizzy';
    }
    this.react('tap', now, reduced, { force: true });
    return 'tap';
  }

  /** Turns a modifier on or off. It blends in and out over the study's enter and leave times. */
  hold(name: Modifier, on: boolean, now: number, reduced: boolean): void {
    if (!on) {
      for (const m of this.modifiers.values()) if (m.base === name) m.on = false;
      return;
    }
    const resolved = this.variant(name);
    const def = motion.modifiers[resolved];
    if (def.onlyIn && def.onlyIn !== this.state) return;
    for (const m of this.modifiers.values()) if (m.base === name && m.name !== resolved) m.on = false;
    const existing = this.modifiers.get(resolved);
    if (existing) existing.on = true;
    else this.modifiers.set(resolved, { name: resolved, base: name, def, start: now, on: true, weight: reduced ? 1 : 0 });
  }

  holding(name: Modifier): boolean {
    for (const m of this.modifiers.values()) if (m.base === name && m.on) return true;
    return false;
  }

  /** Finger offset in units while dragged, or null when released. */
  setDrag(offset: Target | null): void {
    this.drag = offset;
  }

  /** −1 to 1: the side of the finger during a long press. */
  setFingerLean(lean: number): void {
    this.fingerLean = clamp(lean, -1, 1);
  }

  /** 0 to 1: how hard the page scrolls, and its direction. */
  setScroll(amount: number, direction: number): void {
    this.inertia.target = clamp(amount, 0, 1);
    this.inertia.dir = direction < 0 ? -1 : 1;
  }

  /** True when another tick with the same input would draw the same frame. */
  resting(input: TickInput): boolean {
    if (input.target && !input.reduced) return false;
    if (this.reactions.length || this.flip) return false;
    if (input.reduced) return [...this.modifiers.values()].every(m => m.on);
    if (this.cycleRunning()) return false;
    for (const m of this.modifiers.values()) if (m.def.cycle || (m.on ? m.weight < 1 : m.weight > 0)) return false;
    if (this.lastFrame?.eyes === 'open') return false;
    if (this.drag || Math.abs(this.dragSpring.x) + Math.abs(this.dragSpring.y) + Math.abs(this.dragSpring.vx) + Math.abs(this.dragSpring.vy) > 0.01) return false;
    if (this.inertia.target || Math.abs(this.inertia.x) + Math.abs(this.inertia.v) > 0.001) return false;
    if (Math.abs(this.gaze.vx) + Math.abs(this.gaze.vy) > 1e-3 || this.attentionWeight > 1e-3) return false;
    const targets = this.poseTargets(false);
    // The gaze has a spring of its own, checked above.
    return numericChannels.every(c => c === 'gazeX' || c === 'gazeY' || settled(this.springs[c], targets[c]));
  }

  private cycleRunning(): boolean {
    if (!this.def.cycle) return false;
    for (const m of this.modifiers.values()) if (m.weight > 0.5 && m.def.silencesStateCycle) return false;
    return true;
  }

  private poseTargets(reduced: boolean): Channels {
    const target = zeroChannels();
    for (const c of numericChannels) target[c] = this.def.pose[c] ?? 0;
    for (const m of this.modifiers.values()) {
      const pose = reduced ? m.def.reduced.pose : m.def.pose;
      for (const [c, v] of Object.entries(pose) as [NumericChannel, number][]) target[c] += v * m.weight;
    }
    return target;
  }

  tick(now: number, dt: number, input: TickInput): Frame {
    const R = input.reduced;
    const t = this.temperament;
    const out = zeroChannels();
    let eyes: EyeShape = this.def.eyes;
    let gazeFix: readonly [number, number] | null = null;
    let statePace = 1;
    let silence = false;

    for (const [key, m] of this.modifiers) {
      const span = m.on ? m.def.enter : m.def.leave;
      m.weight = R ? (m.on ? 1 : 0) : clamp(m.weight + ((m.on ? 1 : -1) * dt * 1000) / Math.max(1, span), 0, 1);
      if (!m.on && m.weight === 0) {
        this.modifiers.delete(key);
        continue;
      }
      if (m.weight > 0.5) {
        const shape = R ? m.def.reduced.eyes : m.def.eyes;
        if (shape) eyes = shape;
        if (m.def.fixedGaze) gazeFix = m.def.fixedGaze;
        if (m.def.silencesStateCycle) silence = true;
        if (m.def.statePace) statePace = m.def.statePace;
      }
    }
    const target = this.poseTargets(R);
    let gx = target.gazeX;
    let gy = target.gazeY;

    const sk = motion.springs.pose.k * t.spring * this.jitter;
    const sc = motion.springs.pose.c * Math.sqrt(t.spring * this.jitter);
    for (const c of numericChannels) {
      if (c === 'gazeX' || c === 'gazeY') continue;
      const s = this.springs[c];
      if (R) {
        s.x = target[c];
        s.v = 0;
      } else stepSpring(s, target[c], sk, sc, dt);
      out[c] = s.x;
    }

    const cycle = this.def.cycle;
    if (cycle && !silence) {
      const at = R ? (cycle.reducedFrame ?? 0) : ((now - this.stateStart) * t.pace * statePace + this.phase) % cycle.period;
      for (const track of cycle.tracks) {
        if (isShapeTrack(track)) continue;
        if (track.minSize && this.size < track.minSize) continue;
        const v = sampleNumber(track, at);
        if (track.channel === 'gazeX') gx += v;
        else if (track.channel === 'gazeY') gy += v;
        else out[track.channel] += v;
      }
    }

    for (const m of this.modifiers.values()) {
      if (R || !m.def.cycle) continue;
      const at = ((now - m.start) * t.pace) % m.def.cycle.period;
      for (const track of m.def.cycle.tracks) {
        if (isShapeTrack(track)) continue;
        if (track.channel === 'fxSleep' && this.small) continue;
        out[track.channel] += sampleNumber(track, at) * (track.fixed ? (m.weight > 0.5 ? 1 : 0) : m.weight);
      }
    }

    let reactionEyes: EyeShape | null = null;
    this.reactions = this.reactions.filter(r => {
      if (this.finished(r, now)) return false;
      if (r.reduced) {
        for (const [c, v] of Object.entries(r.reduced.pose) as [NumericChannel, number][]) out[c] += v;
        if (r.reduced.eyes) reactionEyes = r.reduced.eyes;
        return true;
      }
      const at = (now - r.start) * (r.entry ? 1 : t.pace);
      for (const track of r.def.tracks) {
        if (isShapeTrack(track)) {
          const shape = sampleShape(track, at);
          if (shape) reactionEyes = shape;
          continue;
        }
        const v = sampleNumber(track, at) * (track.fixed ? 1 : r.amp);
        if (track.channel === 'gazeX') gx += v;
        else if (track.channel === 'gazeY') gy += v;
        else out[track.channel] += v;
      }
      return true;
    });
    if (reactionEyes) eyes = reactionEyes;

    if (!R && eyes === 'open') {
      if (now >= this.nextBlink) {
        this.blinkStart = now;
        const [a, b] = motion.blink.interval;
        this.nextBlink = now + a + this.random() * (b - a);
      }
      const since = now - this.blinkStart;
      if (since <= 120) for (const track of motion.blink.tracks) out[track.channel] += sampleNumber(track, since);
    }

    const aim = gazeFix || R ? null : input.target;
    if (gazeFix) {
      gx = gazeFix[0];
      gy = gazeFix[1];
    } else if (aim) {
      const vx = aim.dx + this.size * 0.06;
      const vy = aim.dy + this.size * 0.01;
      const d = Math.hypot(vx, vy) || 1;
      const m = Math.min(1, d / (0.8 * this.size));
      const turn = 1 - 2 * clamp(out.gazeAvert, 0, 1);
      gx = (vx / d) * m * turn;
      gy = (vy / d) * m * turn;
    } else {
      const avert = clamp(out.gazeAvert, 0, 1);
      gx += (0.85 - gx) * avert;
      gy += (0.55 - gy) * avert;
    }
    if (R) {
      this.gaze.x = gx;
      this.gaze.y = gy;
      this.gaze.vx = 0;
      this.gaze.vy = 0;
    } else {
      const k = motion.springs.gaze.k * t.spring;
      const c = motion.springs.gaze.c * Math.sqrt(t.spring);
      const sx = { x: this.gaze.x, v: this.gaze.vx };
      const sy = { x: this.gaze.y, v: this.gaze.vy };
      stepSpring(sx, gx, k, c, dt);
      stepSpring(sy, gy, k, c, dt);
      this.gaze.x = sx.x;
      this.gaze.vx = sx.v;
      this.gaze.y = sy.x;
      this.gaze.vy = sy.v;
    }
    this.attentionWeight += ((aim ? 1 : 0) - this.attentionWeight) * Math.min(1, dt * 6);
    if (this.attentionWeight < 1e-4) this.attentionWeight = 0;
    out.gazeX = this.gaze.x;
    out.gazeY = this.gaze.y;
    out.faceX += this.gaze.x * motion.guided.gazeFace[0];
    out.faceY += this.gaze.y * motion.guided.gazeFace[1];
    const lean = t.lean * this.attentionWeight * (this.small ? 0.5 : 1);
    out.bodyTilt += this.gaze.x * 4 * lean;
    out.faceX += this.gaze.x * 2 * lean;
    out.bodyX += this.gaze.x * 3 * lean;
    if (!R && this.holding('petting')) out.bodyTilt += this.fingerLean * motion.guided.longPressLean;

    const ds = this.dragSpring;
    if (!R && (this.drag || Math.abs(ds.x) + Math.abs(ds.y) + Math.abs(ds.vx) + Math.abs(ds.vy) > 0.01)) {
      const k = motion.springs.jelly.k * t.spring;
      const c = motion.springs.jelly.c * Math.sqrt(t.spring);
      const sx = { x: ds.x, v: ds.vx };
      const sy = { x: ds.y, v: ds.vy };
      stepSpring(sx, this.drag?.dx ?? 0, k, c, dt);
      stepSpring(sy, this.drag?.dy ?? 0, k, c, dt);
      Object.assign(ds, { x: sx.x, vx: sx.v, y: sy.x, vy: sy.v });
      const stretch = clamp(Math.hypot(sx.v, sy.v) / 400, 0, 0.18);
      if (Math.abs(sx.v) > Math.abs(sy.v)) {
        out.bodyScaleX += stretch;
        out.bodyScaleY -= stretch * 0.6;
      } else {
        out.bodyScaleY += stretch;
        out.bodyScaleX -= stretch * 0.6;
      }
      out.bodyX += sx.x;
      out.bodyY += sy.x;
      out.bodyTilt += sx.x * 0.25;
    } else if (R) {
      Object.assign(ds, { x: 0, y: 0, vx: 0, vy: 0 });
    }

    const inert = this.inertia;
    if (!R && (inert.target || Math.abs(inert.x) + Math.abs(inert.v) > 0.001)) {
      stepSpring(inert, inert.target, motion.springs.jelly.k * this.jitter, motion.springs.jelly.c * Math.sqrt(this.jitter), dt);
      out.bodyScaleY += inert.x * 0.12;
      out.bodyScaleX -= inert.x * 0.06;
      out.bodyY += -inert.dir * inert.x * 3;
    }

    let foldClose = 1;
    if (this.flip) {
      const at = now - this.flip.start;
      foldClose = sampleNumber(motion.flip.track, at);
      if (!this.flip.swapped && at >= motion.flip.swapAt) {
        this.flip.swapped = true;
        this.fold = this.flip.to;
      }
      if (at > trackEnd([motion.flip.track])) this.flip = null;
    }

    clampChannels(out);
    const frame: Frame = {
      values: out,
      gazeX: out.gazeX,
      gazeY: out.gazeY,
      eyes,
      mouth: this.def.mouth,
      foldColor: this.fold,
      foldClose,
      small: this.small,
    };
    this.lastFrame = frame;
    return frame;
  }
}

/** A state's still frame, as reduced motion shows it: what the server renders before any script runs. */
export function stillFrame(state: FoldieState, temperament: TemperamentKey, size: number): Frame {
  return new FoldieEngine({ state, temperament, size, now: 0, random: () => 0.5 }).tick(0, 0.016, { reduced: true, target: null });
}
