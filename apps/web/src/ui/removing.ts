// The removal of a device, which cannot be taken back: the button asks at the first press, in its own place, and does
// it at a second one on the same button. A nervous double tap is one press: the second counts only `ARM_MS` after the
// question was on screen, and after the button last moved (still.ts). It asks until the owner cancels, so nothing here
// runs out while they read.
import { useState, type KeyboardEvent, type MouseEvent } from "react";
import type { ClientId } from "@foldbots/client-contract";
import { useClient } from "./client-context.ts";
import { useStill, type Still } from "./still.ts";

export const ARM_MS = 500;

export interface Removing {
  /** The device whose removal waits for the second press. */
  readonly armed: ClientId | null;
  readonly arm: (clientId: ClientId) => void;
  readonly disarm: () => void;
  readonly remove: (clientId: ClientId) => void;
}

export function useRemoving(onRemove: (clientId: ClientId) => void): Removing {
  const client = useClient();
  const [armed, setArmed] = useState<ClientId | null>(null);
  return {
    armed,
    arm: (clientId) => {
      client.forgetRemoval(clientId);
      setArmed(clientId);
    },
    disarm: () => setArmed(null),
    remove: (clientId) => {
      setArmed(null);
      onRemove(clientId);
      client.removeDevice(clientId);
    },
  };
}

/** What goes on the button that removes `clientId`. */
export function useRemoveButton(clientId: ClientId, { armed, arm, remove }: Removing): { readonly ref: Still["ref"]; readonly onClick: (e: MouseEvent) => void; readonly onKeyDown: (e: KeyboardEvent) => void } {
  const asks = armed === clientId;
  const { ref, saw } = useStill(asks ? clientId : null, ARM_MS);
  return {
    ref,
    onKeyDown: (e) => {
      if (e.repeat) e.preventDefault(); // a held key presses once
    },
    onClick: (e) => {
      if (!asks) arm(clientId);
      else if (saw(e)) remove(clientId);
    },
  };
}
