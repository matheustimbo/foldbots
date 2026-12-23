// The removal of a device, which cannot be taken back: the button asks at the first press, in its own place, and does
// it at a second one on the same button. A nervous double tap is one press: the second counts only `ARM_MS` after the
// question was on screen. It asks until the owner cancels, so nothing here runs out while they read.
import { useContext, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import type { ClientId } from "@foldbots/client-contract";
import { useClient } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { madeAt, onceShown, pressedAt } from "./press.ts";

export const ARM_MS = 500;

export interface Removing {
  /** The device whose removal waits for the second press. */
  readonly armed: ClientId | null;
  readonly disarm: () => void;
  /** They go on the button of a device. */
  readonly control: (clientId: ClientId) => { readonly onClick: (e: MouseEvent) => void; readonly onKeyDown: (e: KeyboardEvent) => void };
}

export function useRemoving(onRemove: (clientId: ClientId) => void): Removing {
  const client = useClient();
  const wait = Math.min(ARM_MS, useContext(GuardContext));
  const [armed, setArmed] = useState<ClientId | null>(null);
  /** Since when a press counts as the second. */
  const from = useRef(Infinity);
  useEffect(() => {
    if (armed === null) return;
    return onceShown((at) => {
      from.current = at + wait;
    });
  }, [armed, wait]);
  return {
    armed,
    disarm: () => setArmed(null),
    control: (clientId) => ({
      onKeyDown: (e) => {
        if (e.repeat) e.preventDefault(); // a held key presses once
      },
      onClick: (e) => {
        if (armed !== clientId) {
          from.current = Infinity;
          client.forgetRemoval(clientId);
          setArmed(clientId);
        } else if ((pressedAt() ?? madeAt(e.nativeEvent)) >= from.current) {
          setArmed(null);
          onRemove(clientId);
          client.removeDevice(clientId);
        }
      },
    }),
  };
}
