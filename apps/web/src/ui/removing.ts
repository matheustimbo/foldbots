// The removal of a device, which cannot be taken back: the button asks at the first press, in its own place, and does
// it at a second one on the same button. A nervous double tap is one press: the second counts only `ARM_MS` after the
// question was on screen (still.ts). When the button moves, the question is withdrawn, as in `useConfirm`: another may be
// under the finger that was on its way to "Cancelar". Nothing here runs out while the owner reads.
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
  /** The button of this one moved, and its question was taken back. */
  readonly withdrawn: ClientId | null;
  readonly withdraw: (clientId: ClientId) => void;
  readonly remove: (clientId: ClientId) => void;
}

export function useRemoving(onRemove: (clientId: ClientId) => void): Removing {
  const client = useClient();
  const [armed, setArmed] = useState<ClientId | null>(null);
  const [withdrawn, setWithdrawn] = useState<ClientId | null>(null);
  return {
    armed,
    arm: (clientId) => {
      client.forgetRemoval(clientId);
      setArmed(clientId);
      setWithdrawn(null);
    },
    disarm: () => {
      setArmed(null);
      setWithdrawn(null);
    },
    withdrawn,
    withdraw: (clientId) => {
      setArmed(null);
      setWithdrawn(clientId);
    },
    remove: (clientId) => {
      setArmed(null);
      onRemove(clientId);
      client.removeDevice(clientId);
    },
  };
}

/** What goes on the button that removes `clientId`. */
export function useRemoveButton(clientId: ClientId, { armed, arm, remove, withdraw }: Removing): { readonly ref: Still["ref"]; readonly onClick: (e: MouseEvent) => void; readonly onKeyDown: (e: KeyboardEvent) => void } {
  const asks = armed === clientId;
  const { ref, saw } = useStill(asks ? clientId : null, ARM_MS, (el) => {
    withdraw(clientId);
    // "Cancelar" goes, and must not take the focus with it.
    if (el.parentElement?.contains(document.activeElement)) el.focus({ preventScroll: true });
  });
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
