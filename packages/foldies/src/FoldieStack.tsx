import type { ReactElement } from 'react';
import { Foldie } from './Foldie.tsx';
import type { FoldieLook } from './look.ts';
import type { FoldieState } from './motion/types.ts';
import { boundedName } from './names.ts';
import { stateOrFallback } from './state.ts';
import { ptBR, type FoldieStrings } from './strings.pt-BR.ts';

export interface StackBot {
  readonly id: string;
  readonly name: string;
  readonly look: FoldieLook;
  readonly state: FoldieState;
}

/** Channel activity sizes: 24 px faces that advance 17 px, up to seven, then +N in up to 36 px. */
export const stack = { face: 24, advance: 17, max: 7, moreWidth: 36, gap: 6, nameLimit: 24 } as const;

export interface FoldieStackProps {
  /** In display order: whoever waits for an answer first, oldest question at the left. */
  readonly bots: readonly StackBot[];
  /** The surface behind the stack, drawn as the separation outline between faces. */
  readonly background: string;
  readonly reducedMotion?: boolean;
  readonly strings?: Pick<FoldieStrings, 'more' | 'moreLabel' | 'stack' | 'states' | 'unnamed'>;
}

/** The strip reads as one group naming each shown bot and its state; names are cut at stack.nameLimit. */
export function FoldieStack({ bots, background, reducedMotion, strings = ptBR }: FoldieStackProps): ReactElement {
  const shown = bots.slice(0, stack.max);
  const extra = bots.length - shown.length;
  const width = shown.length ? stack.face + (shown.length - 1) * stack.advance : 0;
  const label = strings.stack(
    shown.map(bot => ({ name: boundedName(bot.name, strings.unnamed, stack.nameLimit), state: strings.states[stateOrFallback(bot.state)].name })),
  );
  return (
    <span role="group" aria-label={label} style={{ display: 'inline-flex', alignItems: 'center', gap: stack.gap, height: 32 }}>
      <span style={{ position: 'relative', width, height: stack.face, flex: 'none' }}>
        {shown.map((bot, i) => (
          <span key={bot.id} style={{ position: 'absolute', left: i * stack.advance, top: 0, zIndex: i }}>
            <Foldie
              look={bot.look}
              state={bot.state}
              name={bot.name}
              size={stack.face}
              decorative
              attention="none"
              gestures="none"
              outline={i ? background : undefined}
              {...(reducedMotion === undefined ? {} : { reducedMotion })}
            />
          </span>
        ))}
      </span>
      {extra > 0 ? (
        <span role="img" aria-label={strings.moreLabel(extra)} style={{ maxWidth: stack.moreWidth, font: '600 13px/17px Geist, system-ui, sans-serif', color: '#C5CAD1', whiteSpace: 'nowrap' }}>
          {strings.more(extra)}
        </span>
      ) : null}
    </span>
  );
}
