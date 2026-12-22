import type { geometryData } from '../generated/geometry.ts';
import { eyeShapes, modifierKeys, numericChannels, reactionKeys, stateKeys } from '../generated/keys.ts';
import type { mouths, temperaments } from '../generated/look.ts';
import type { motionData } from '../generated/motion.ts';

export { eyeShapes, modifierKeys, numericChannels, reactionKeys, stateKeys };
export type NumericChannel = (typeof numericChannels)[number];
export type FoldieState = (typeof stateKeys)[number];
export type Reaction = (typeof reactionKeys)[number];
export type Modifier = (typeof modifierKeys)[number];
export type EyeShape = (typeof eyeShapes)[number];
export type CurveName = keyof typeof motionData.curves;
/** The look's temperaments: the motion table must define each. */
export type TemperamentKey = (typeof temperaments)[number];
/** `own` is the bot's colour mixed with white. */
export type FoldColor = keyof typeof geometryData.foldColors | 'own';

export type Pose = Partial<Record<NumericChannel, number>>;
export type NumberKey = readonly [number, number] | readonly [number, number, CurveName];
export interface NumberTrack {
  readonly channel: NumericChannel;
  readonly keys: readonly NumberKey[];
  readonly ease?: CurveName;
  readonly fixed?: boolean;
  readonly minSize?: number;
}
export interface ShapeTrack {
  readonly channel: 'eyeShape';
  readonly keys: readonly (readonly [number, EyeShape | null])[];
}
export type Track = NumberTrack | ShapeTrack;

export interface Cycle {
  readonly period: number;
  readonly reducedFrame?: number;
  readonly tracks: readonly Track[];
}
export interface ReducedPose {
  readonly pose: Pose;
  readonly eyes?: EyeShape;
  readonly duration?: number;
}
export interface StateDef {
  readonly pose: Pose;
  readonly eyes: EyeShape;
  /** Drawn over the look's own mouth, or null. */
  readonly mouth: (typeof mouths)[number] | null;
  readonly fold: FoldColor;
  readonly cycle: Cycle | null;
  readonly entry: readonly Track[] | null;
}
export interface ReactionDef {
  readonly group: 'base' | 'delight' | 'inform';
  readonly duration: number;
  readonly cooldown: number;
  readonly tracks: readonly Track[];
  readonly reduced: ReducedPose | null;
  readonly distance?: number;
}
export interface ModifierDef {
  readonly group: 'base' | 'delight' | 'inform';
  readonly pose: Pose;
  readonly eyes: EyeShape | null;
  readonly cycle: Cycle | null;
  readonly enter: number;
  readonly leave: number;
  readonly reduced: ReducedPose;
  readonly onlyIn?: FoldieState;
  readonly fixedGaze?: readonly [number, number];
  readonly silencesStateCycle?: boolean;
  readonly statePace?: number;
}
export interface Temperament {
  readonly amp: number;
  readonly pace: number;
  readonly spring: number;
  readonly tapsToDizzy: number;
  readonly lean: number;
  readonly patience: number;
  readonly variants: Partial<Record<Reaction | Modifier, Reaction | Modifier>>;
}

export interface Channel {
  readonly unit: string;
  readonly min: number;
  readonly max: number;
  readonly about: string;
}

export interface MotionTable {
  readonly units: Readonly<Record<string, string>>;
  /** Every numeric channel with its unit and the range the engine clamps its sum to. */
  readonly channels: Record<NumericChannel, Channel>;
  readonly eyeShapes: readonly EyeShape[];
  readonly limits: { readonly reactions: number };
  readonly curves: Record<CurveName, readonly [number, number, number, number]>;
  readonly springs: Record<'pose' | 'gaze' | 'jelly', { readonly k: number; readonly c: number }>;
  readonly flip: { readonly track: NumberTrack; readonly swapAt: number };
  readonly blink: { readonly interval: readonly [number, number]; readonly tracks: readonly NumberTrack[] };
  readonly smallAmp: number;
  readonly guided: {
    readonly longPressMs: number;
    readonly longPressLean: number;
    /** How far a gaze of 1 turns the face, right and down, in box units. */
    readonly gazeFace: readonly [number, number];
    readonly tapWindowMs: number;
    readonly dragThresholdPx: number;
    readonly scrollThreshold: number;
    readonly boredom: { readonly demo: readonly [number, number, number]; readonly app: readonly [number, number, number] };
  };
  readonly temperaments: Record<TemperamentKey, Temperament>;
  readonly states: Record<FoldieState, StateDef>;
  readonly reactions: Record<Reaction, ReactionDef>;
  readonly modifiers: Record<Modifier, ModifierDef>;
}
