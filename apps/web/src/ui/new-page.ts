// The service came back on another version, and this page is of the one before: it loads itself again. It does so by itself
// when that loses nothing, and else once the owner sent, copied or gave up what they had written.
import { useEffect, useState } from "react";
import { awaitsAnswer, type ClientState } from "../core/model.ts";
import { hasNewPage } from "../core/update.ts";
import { noteArrival } from "./arrival.ts";
import { useClient } from "./client-context.ts";
import { hasUnsent, type Memory } from "./memory.ts";
import { reloadPage } from "./reload.ts";

/** How often the page looks whether the owner still has something to lose, in ms: what they write is in no state. */
const LOOK_MS = 1_000;
/** It loads again only after finding nothing this often in a row. An owner who erased a text may be about to write another. */
const LOOKS = 2;

export function loadNewPage(): void {
  noteArrival();
  reloadPage();
}

/** Loads the page again when it is of an older version. Returns whether it waits for the owner. */
export function useNewPage(state: ClientState, memory: Memory): boolean {
  const client = useClient();
  // The service gives the page: without a connection there would be none.
  const isNew = state.status === "live" && hasNewPage(state.update);
  const [waits, setWaits] = useState(false);
  useEffect(() => {
    if (!isNew) return;
    const loses = () => hasUnsent(memory, client.getState()) || client.losesDraft();
    /** An answer on its way is not a text, and would be lost with no word. */
    const isBusy = () => awaitsAnswer(client.getState());
    if (!loses() && !isBusy()) {
      loadNewPage();
      return;
    }
    let found = 0;
    const look = () => {
      setWaits(loses());
      found = loses() || isBusy() ? 0 : found + 1;
      if (found === LOOKS) loadNewPage();
    };
    const first = setTimeout(() => setWaits(loses()));
    const looks = setInterval(look, LOOK_MS);
    return () => {
      clearTimeout(first);
      clearInterval(looks);
      setWaits(false);
    };
  }, [client, isNew, memory]);
  return isNew && waits;
}
