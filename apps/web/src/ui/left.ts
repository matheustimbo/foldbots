// What is left of the time of a link, or of a pause.
import { useCallback, useSyncExternalStore } from "react";
import { useClient } from "./client-context.ts";

/** How long a link lasts (the contract's), in seconds. */
const LASTS = 300;
/** More often than the seconds it counts, so that none is skipped on screen. */
const LOOK_MS = 250;

export interface Left {
  readonly seconds: number;
  /** Of the whole time of a link, from 0 to 1. */
  readonly part: number;
}

/** Counts down to `until`, on the client's clock. Null while there is nothing to wait for. */
export function useSecondsLeft(until: number | null): Left | null {
  const client = useClient();
  const subscribe = useCallback(
    (notify: () => void) => {
      if (until === null) return () => {};
      const timer = setInterval(notify, LOOK_MS);
      return () => clearInterval(timer);
    },
    [until],
  );
  const seconds = useSyncExternalStore(subscribe, () => (until === null ? null : Math.max(0, Math.ceil((until - client.clock()) / 1000))));
  return seconds === null ? null : { seconds, part: Math.min(1, seconds / LASTS) };
}
