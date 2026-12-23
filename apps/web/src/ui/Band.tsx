// What the app says over everything while the service changes its version, and when it is back on another one and the owner
// still has something to send. What was open stays in sight under it.
import { useState } from "react";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { useArming } from "./arming.ts";
import { CopyBox, Dots } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { Icon } from "./Icon.tsx";
import { unsentText, type Memory } from "./memory.ts";
import { loadNewPage } from "./new-page.ts";
import { useToast } from "./toast.ts";

export type BandKind = "changing" | "late" | "back";

export function Band({ is, state, memory }: { is: BandKind | null; state: ClientState; memory: Memory }) {
  const words = t.update.band;
  return (
    <>
      {/* There before what it says: not every screen reader reads what a region brings as it comes. */}
      <p className="visually-hidden" role="status" data-aloud="band">
        {is !== null && words[is].says}
      </p>
      {is === "back" ? (
        <Back state={state} memory={memory} />
      ) : (
        is !== null && (
          <section className="band" data-talk="channel" aria-label={words.label}>
            {is === "late" ? <Icon name="clock" size={21} stroke={1.9} /> : <Dots />}
            <div className="band-text">
              <b className="fb-text-strong">{words[is].says}</b>
              <span className="fb-text-strip">{words[is].hint}</span>
            </div>
            {is === "late" && <CopyBox code text={t.update.status} copied={t.update.commandCopied} />}
          </section>
        )
      )}
    </>
  );
}

/** The page is of the version before, and waits for what the owner wrote. */
function Back({ state, memory }: { state: ClientState; memory: Memory }) {
  const client = useClient();
  const say = useToast();
  const words = t.update.band;
  const [copied, setCopied] = useState<string | null>(null);
  const text = () => unsentText(memory, client.getState());
  const reload = () => {
    // The service gives the page: without a connection what is here would go for nothing.
    if (client.getState().status === "live") loadNewPage();
  };
  // What the owner has in their hand is not lost. A bot or a channel being made is more than its texts.
  const { asking, disarm, button } = useArming("page", reload, { asks: () => text() !== copied || client.losesDraft() });
  const copy = () => {
    const now = text();
    navigator.clipboard.writeText(now).then(
      () => {
        setCopied(now);
        say(words.copied);
      },
      () => say(t.copy.failed),
    );
  };
  return (
    <section
      className="band"
      data-talk="channel"
      aria-label={words.label}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !asking) return;
        e.preventDefault();
        disarm();
      }}
    >
      <Icon name="check" size={21} stroke={2.2} />
      <div className="band-text">
        <b className="fb-text-strong">{words.back.says}</b>
        <span className="fb-text-strip">{asking ? words.back.loses : words.back.hint}</span>
      </div>
      <div className="band-answers">
        {asking ? (
          <button type="button" className="fb-text-hint-strong" onClick={disarm}>
            {t.update.offer.cancel}
          </button>
        ) : (
          <button type="button" className="fb-text-hint-strong" onClick={copy}>
            {copied !== null && copied === unsentText(memory, state) ? t.copy.copied : words.copy}
          </button>
        )}
        <button type="button" className="fb-text-hint-strong" {...button}>
          {asking ? words.confirm : words.reload}
        </button>
        <span className="visually-hidden" role="status">
          {asking && t.devices.again}
        </span>
      </div>
    </section>
  );
}
