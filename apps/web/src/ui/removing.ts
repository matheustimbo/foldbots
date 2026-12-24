// The removal of a device, which cannot be taken back: its button asks first (second-press.ts).
import { useState } from "react";
import type { ClientId } from "@foldbots/client-contract";
import { useClient } from "./client-context.ts";
import { useSecondPress, type SecondPress } from "./second-press.ts";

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
export const useRemoveButton = (clientId: ClientId, { armed, arm, remove, withdraw }: Removing): SecondPress =>
  useSecondPress(armed === clientId ? clientId : null, { ask: () => arm(clientId), confirm: () => remove(clientId), withdraw: () => withdraw(clientId) });
