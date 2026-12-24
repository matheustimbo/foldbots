// What asks at the first press, in its own place, and is done at a second one on the same button. A nervous double tap is
// one press: the second counts only `ARM_MS` after the question was on screen (still.ts). When the button moves, the
// question is taken back, for another may be under the finger. Nothing here runs out while the owner reads.
import { useState, type KeyboardEvent, type MouseEvent } from "react";
import { ARM_MS } from "./second-press.ts";
import { useStill, type Still } from "./still.ts";

export interface Arming {
  /** It waits for the second press. */
  readonly asking: boolean;
  /** The button moved, or what it is about did, and the question was taken back. */
  readonly withdrawn: boolean;
  /** Takes the question back, and gives the focus to the button. */
  readonly disarm: () => void;
  /** They go on the button. */
  readonly button: {
    readonly ref: Still["ref"];
    readonly "data-asks": true | undefined;
    readonly onClick: (e: MouseEvent) => void;
    readonly onKeyDown: (e: KeyboardEvent) => void;
  };
}

/** `of`: all of what the act is about. When it changes, the question is of another thing, and is taken back. `asks`: whether a press asks first. */
export function useArming(of: string, act: () => void, { onAsk, asks = () => true }: { onAsk?: () => void; asks?: () => boolean } = {}): Arming {
  const [armed, setArmed] = useState<string | null>(null);
  const [withdrawn, setWithdrawn] = useState(false);
  if (armed !== null && armed !== of) {
    setArmed(null);
    setWithdrawn(true);
  }
  const asking = armed === of;
  const { ref, saw } = useStill(asking ? of : null, ARM_MS, (el) => {
    setArmed(null);
    setWithdrawn(true);
    // "Cancelar" goes, and must not take the focus with it.
    if (el.parentElement?.contains(document.activeElement)) el.focus({ preventScroll: true });
  });
  return {
    asking,
    withdrawn,
    disarm: () => {
      setArmed(null);
      setWithdrawn(false);
      ref.current?.focus({ preventScroll: true });
    },
    button: {
      ref,
      "data-asks": asking || undefined,
      onKeyDown: (e) => {
        if (e.repeat) e.preventDefault(); // a held key presses once
      },
      onClick: (e) => {
        if (!asking && asks()) {
          setArmed(of);
          setWithdrawn(false);
          onAsk?.();
        } else if (!asking || saw(e)) {
          setArmed(null);
          act();
        }
      },
    },
  };
}
