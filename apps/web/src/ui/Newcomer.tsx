// A device that came in, until the owner says that they know it: a strip over the list, and over the conversation when
// that has the whole screen. The oldest one first.
import type { ClientId } from "@foldbots/client-contract";
import { useRef } from "react";
import { newcomers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { useClient } from "./client-context.ts";
import { isolate } from "./text.tsx";
import { cameInAt, useNow } from "./time.ts";

export function Newcomer({ state, onUnknown }: { state: ClientState; /** The owner does not know it. */ onUnknown: (clientId: ClientId) => void }) {
  const client = useClient();
  const now = useNow();
  const strip = useRef<HTMLElement>(null);
  const waiting = newcomers(state);
  const [device] = waiting;
  if (device === undefined) return null;
  const { clientId, name, addedBy, addedAt } = device;
  const author = state.devices?.find((d) => d.clientId === addedBy);
  const when = cameInAt(addedAt, now);
  return (
    <section ref={strip} className="strip" data-talk="channel" aria-label={t.newcomer.label}>
      <div className="strip-text" role="status">
        <b className="fb-text-strong wraps">{t.newcomer.says(isolate(name))}</b>
        <span className="fb-text-strip wraps">
          {waiting.length > 1 && `${t.newcomer.oneOf(waiting.length)} `}
          {author === undefined ? when : t.newcomer.by(when, isolate(author.name))}
        </span>
      </div>
      <div className="strip-answers">
        <button
          type="button"
          className="fb-text-hint-strong"
          onClick={() => {
            // With no other newcomer the strip goes, and the focus with it.
            if (waiting.length === 1) strip.current?.parentElement?.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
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
