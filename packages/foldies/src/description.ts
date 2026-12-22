// The avatar's description as data: the look and its closed sets, and the state. Importing this entry
// pulls in no engine, scheduler, painter or React, and does nothing at import time.
export {
  cheeks,
  eyeStyles,
  lookCount,
  lookFromJson,
  lookJsonMaxBytes,
  lookParts,
  lookToJson,
  mouths,
  paints,
  parseLook,
  shapes,
  temperaments,
  upgradeLook,
  type Cheek,
  type EverLookParts,
  type EverPart,
  type EyeStyle,
  type FoldieLook,
  type LookPart,
  type LookResult,
  type Mouth,
  type Paint,
  type Shape,
  type Temperament,
} from './look.ts';
export { modifierKeys, reactionKeys, stateKeys } from './generated/keys.ts';
export type { FoldieState, Modifier, Reaction } from './motion/types.ts';
export { fallbackState, isFoldieState, stateOrFallback } from './state.ts';
