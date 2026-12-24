// What came of the owner's last press about an update, said in passing when nothing on screen says it: they may have left
// the page, or the card that was there may be gone.
import { useEffect } from "react";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { useClient } from "./client-context.ts";
import { useToast } from "./toast.ts";

/** Longer than most: it says which version runs now. */
const ARRIVED_MS = 5_000;

/** `here`: the page of updates is on screen. `running`: the date of the version that runs. */
export function useUpdateNews({ status, update: { asked, arrived, now } }: ClientState, here: boolean, running: string): void {
  const client = useClient();
  const say = useToast();
  const offerId = now?.offer?.offerId;
  const last = now?.last;
  useEffect(() => {
    if (asked?.status !== "failed") return;
    const { command, refusal } = asked;
    const words = t.update;
    if (command.type === "startUpdate") {
      if (refusal === "offerGone") say(offerId === undefined || offerId === command.offerId ? words.offer.gone : words.offer.newer);
      else if (refusal !== "updateOpen" && refusal !== "needsComputer") {
        if (here) return; // the card says it
        say(refusal === "computerUnreachable" ? words.offer.silent : words.offer.refused);
      }
    } else if (command.type === "leaveUpdate") {
      // Sent again after the change, it names an update that is over.
      const changed = refusal === "notFound" && last?.run.runId === command.runId && (last.result === "updated" || last.result === "wentBack");
      if (refusal === "updateChanging" || changed) say(words.tooLate);
      else if (refusal !== "notFound") say(words.notLeft); // that one ended already, and the state says how
    } else if (here && refusal !== "updateOpen") return;
    client.forgetUpdateAsked();
  }, [client, say, asked, offerId, last, here]);
  const isBack = arrived && status === "live";
  useEffect(() => {
    if (!isBack || here) return;
    say(t.update.arrived(running), ARRIVED_MS);
    client.knowArrival();
  }, [client, say, isBack, here, running]);
}
