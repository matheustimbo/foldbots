export const numericChannels = [
  'bodyX', 'bodyY', 'bodyScaleX', 'bodyScaleY', 'bodyTilt', 'bodySpin',
  'faceX', 'faceY', 'gazeX', 'gazeY', 'gazeAvert', 'rightEyeX', 'rightEyeY',
  'eyeOpen', 'eyeSize', 'eyeSpin', 'mouthCurve', 'mouthOpen', 'mouthX', 'blush',
  'foldOpen', 'foldPeek', 'foldClose', 'signTilt', 'signScale', 'signY', 'signPhase',
  'pauseTint', 'fxSleep', 'fxSweat', 'fxHeart', 'fxSparkle',
] as const;
export type NumericChannel = (typeof numericChannels)[number];

export const stateKeys = [
  'idle', 'thinking', 'working', 'writing', 'awaitingApproval', 'asking', 'done', 'paused', 'error', 'rateLimited',
] as const;
export type FoldieState = (typeof stateKeys)[number];

export const reactionKeys = [
  'arrive', 'arriveShy', 'tap', 'dizzy', 'shakeOff', 'released', 'typingPause', 'received', 'seek', 'wake',
  'allCaps', 'erasedAll', 'pastedLong', 'attached', 'stroke', 'thanked', 'mentioned', 'approved', 'declined',
  'failedAgain', 'streak', 'sendsNote', 'calledInChannel', 'wokeByRoutine', 'reconnected', 'welcomeBack',
  'hasNews', 'noticesNeighbour',
] as const;
export type Reaction = (typeof reactionKeys)[number];

export const modifierKeys = [
  'typing', 'petting', 'pettingMelt', 'pettingGiggle', 'dragged', 'drowsy', 'asleep', 'forgotten', 'longTask',
  'asksForHelp', 'contextFull',
] as const;
export type Modifier = (typeof modifierKeys)[number];

export type EyeShape = 'open' | 'happy' | 'sleepy' | 'cross' | 'squeeze' | 'spiral';
export type CurveName = 'linear' | 'smooth' | 'out' | 'in' | 'overshoot';
export type FoldColor = 'cream' | 'lime' | 'green' | 'gray' | 'red';
export type Sign = 'dots' | 'exclamation' | 'question' | 'check' | 'bars' | 'cross' | 'bubble' | 'lines' | 'hourglass';
export type TemperamentKey = 'calm' | 'shy' | 'lively' | 'curious';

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
  readonly mouth: 'dot' | null;
  readonly fold: { readonly color: FoldColor; readonly sign: Sign | null };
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

export interface MotionTable {
  readonly curves: Record<CurveName, readonly [number, number, number, number]>;
  readonly springs: Record<'pose' | 'gaze' | 'jelly', { readonly k: number; readonly c: number }>;
  readonly foldColors: Record<FoldColor, string>;
  readonly fold: { readonly rest: readonly number[]; readonly open: readonly number[] };
  readonly flip: { readonly track: NumberTrack; readonly swapAt: number };
  readonly blink: { readonly interval: readonly [number, number]; readonly tracks: readonly NumberTrack[] };
  readonly smallAmp: number;
  readonly guided: {
    readonly longPressMs: number;
    readonly longPressLean: number;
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
