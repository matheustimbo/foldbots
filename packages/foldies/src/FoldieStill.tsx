import { useMemo, type CSSProperties, type ReactElement } from 'react';
import { stillFrame, smallSize, type Frame } from './engine.ts';
import { smallSigns } from './geometry.ts';
import type { FoldieLook } from './look.ts';
import type { FoldieState, TemperamentKey } from './motion/types.ts';
import { boundedName } from './names.ts';
import { firstPaint, FoldieSkeleton } from './paint.tsx';
import { stateOrFallback } from './state.ts';
import { ptBR, type FoldieStrings } from './strings.pt-BR.ts';

export interface FoldieStillProps {
  readonly look: FoldieLook;
  /** An unknown state draws as fallbackState. */
  readonly state: FoldieState;
  readonly name: string;
  /** Edge of the square, in px. */
  readonly size: number;
  readonly decorative?: boolean;
  readonly strings?: Pick<FoldieStrings, 'states' | 'label' | 'unnamed'>;
  readonly className?: string;
  readonly style?: CSSProperties;
}

/** A still frame depends only on the state, the temperament and the size class: one engine tick each, ever. */
const frames = new Map<string, Frame>();
function cachedStillFrame(state: FoldieState, temperament: TemperamentKey, size: number): Frame {
  const key = `${state} ${temperament} ${size <= smallSize}`;
  let frame = frames.get(key);
  if (!frame) frames.set(key, (frame = stillFrame(state, temperament, size)));
  return frame;
}

/**
 * A face that never moves: the state's still frame, painted once. It keeps no engine, joins no
 * animation loop and takes no reactions or gestures, so a long list of them costs only its markup.
 */
export function FoldieStill({ look, state: told, name, size, decorative = false, strings = ptBR, className, style }: FoldieStillProps): ReactElement {
  const state = stateOrFallback(told);
  const small = smallSigns(size);
  const first = useMemo(() => firstPaint(cachedStillFrame(state, look.temperament, size), look, small), [state, look, size, small]);
  const label = strings.label(boundedName(name, strings.unnamed), strings.states[state].name);
  return (
    <svg
      className={className}
      style={{ display: 'block', overflow: 'visible', userSelect: 'none', ...style }}
      width={size}
      height={size}
      viewBox="0 0 100 100"
      overflow="visible"
      role={decorative ? undefined : 'img'}
      aria-label={decorative ? undefined : label}
      aria-hidden={decorative ? true : undefined}
      data-state={state}
    >
      <FoldieSkeleton look={look} small={small} first={first} />
    </svg>
  );
}
