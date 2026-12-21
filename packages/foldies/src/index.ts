export { Foldie, type FoldieHandle, type FoldieProps } from './Foldie.tsx';
export { FoldieStack, stack, type FoldieStackProps, type StackBot } from './FoldieStack.tsx';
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
  type Cheek,
  type EyeStyle,
  type FoldieLook,
  type LookPart,
  type LookResult,
  type Mouth,
  type Paint,
  type Shape,
  type Temperament,
} from './look.ts';
export { modifierKeys, reactionKeys, stateKeys, type FoldieState, type Modifier, type Reaction } from './motion/types.ts';
export { paintHex } from './geometry.ts';
export { fallbackState, isFoldieState, stateOrFallback } from './state.ts';
export { boundedName, nameLimit } from './names.ts';
export { boredom, composerEdit, emptyComposer, isLongPaste, isShouting, isThanks, mentionedNames, type BoredomStage, type ComposerMemory } from './signals.ts';
export { ptBR, type FoldieStrings } from './strings.pt-BR.ts';
