// A device that came in, until the owner says that they know it: a strip over the list, and over the conversation when
// that has the whole screen. The oldest one first. That it was answered leaves every device, and cannot be taken back.
import type { ClientId } from "@foldbots/client-contract";
import { useEffect, useState } from "react";
import { authorOf } from "../core/devices.ts";
import { newcomers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { useClient } from "./client-context.ts";
import { useStill } from "./still.ts";
import { isolate } from "./text.tsx";
import { cameInAt, useNow } from "./time.ts";

/** The device to ask about, and what is said of it. */
function useNewcomer(state: ClientState) {
  const now = useNow();
  const waiting = newcomers(state);
  const [device] = waiting;
  if (device === undefined) return null;
  const { clientId, name, addedAt } = device;
  const author = authorOf(device, state.devices ?? [], state.removed);
  const when = cameInAt(addedAt, now);
  return {
    clientId,
    says: t.newcomer.says(isolate(name)),
    under: `${waiting.length > 1 ? `${t.newcomer.oneOf(waiting.length)} ` : ""}${author === null || author === "removed" ? when : t.newcomer.by(when, isolate(author.name))}`,
    last: waiting.length === 1,
  };
}

export function Newcomer({ state, onUnknown }: { state: ClientState; /** The owner does not know it. */ onUnknown: (clientId: ClientId) => void }) {
  const client = useClient();
  const newcomer = useNewcomer(state);
  const { ref, saw } = useStill(newcomer?.clientId ?? null);
  if (newcomer === null) return null;
  const { clientId, says, under, last } = newcomer;
  return (
    <section className="strip" data-talk="channel" aria-label={t.newcomer.label}>
      <div className="strip-text">
        <b className="fb-text-strong wraps">{says}</b>
        <span className="fb-text-strip wraps">{under}</span>
      </div>
      <div ref={ref} className="strip-answers" onClickCapture={(e) => !saw(e) && e.stopPropagation()}>
        <button
          type="button"
          className="fb-text-hint-strong"
          onClick={() => {
            // With no other newcomer the strip goes, and the focus with it.
            if (last) ref.current?.closest(".strip")?.parentElement?.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
            client.noticeDevice(clientId);
          }}
        >
          {t.newcomer.mine}
        </button>
        <button type="button" className="fb-text-hint-strong" onClick={() => onUnknown(clientId)}>
          {t.newcomer.notMine}
        </button>
      </div>
    </section>
  );
}

/** The same, read aloud. Not every screen reader reads what a region brings as it comes, so this one is there before, empty. `shown`: the strip is on screen. */
export function NewcomerAloud({ state, shown }: { state: ClientState; shown: boolean }) {
  const newcomer = useNewcomer(state);
  const [there, setThere] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() => setThere(true));
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <p className="visually-hidden" role="status" data-aloud="newcomer">
      {there && shown && newcomer !== null && `${newcomer.says}. ${newcomer.under}`}
    </p>
  );
}
