import { createContext, useContext, useSyncExternalStore } from "react";
import type { FoldClient } from "../core/client.ts";
import type { ClientState } from "../core/model.ts";

export const ClientContext = createContext<FoldClient | null>(null);

export function useClient(): FoldClient {
  const client = useContext(ClientContext);
  if (client === null) throw new Error("useClient needs a ClientContext provider");
  return client;
}

export function useClientState(): ClientState {
  const client = useClient();
  return useSyncExternalStore(client.subscribe, client.getState);
}

/** One part of the state, for what is not to hold the rest: React keeps what a component read the time before. */
export function useClientPart<T>(part: (state: ClientState) => T): T {
  const client = useClient();
  return useSyncExternalStore(client.subscribe, () => part(client.getState()));
}
