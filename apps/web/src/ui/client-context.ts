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
