import { stateKeys } from './generated/keys.ts';
import type { FoldieState } from './motion/types.ts';

/** What an avatar shows when told a state it does not know, such as one a newer server sends. */
export const fallbackState: FoldieState = 'idle';

export function isFoldieState(value: unknown): value is FoldieState {
  return (stateKeys as readonly unknown[]).includes(value);
}

/** The state to draw for any input: the input when it is a known state, else fallbackState. */
export const stateOrFallback = (value: unknown): FoldieState => (isFoldieState(value) ? value : fallbackState);
