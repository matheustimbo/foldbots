// The page that makes a channel, and the one that changes or removes it: its name, the bots in it, and at the top how
// the home will show it.
import type { Bot, Channel, ChannelId } from "@foldbots/client-contract";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { CHANNEL_BOTS_MAX, CHANNEL_BOTS_MIN, CHANNEL_NAME_MAX, botsFor, channelNamed, isChanged, isFull, missingIn, toggled, type ChannelDraft } from "../core/channels.ts";
import { tidy } from "../core/bots.ts";
import type { ChannelAct, ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Line } from "./BotFields.tsx";
import { Card, Dots, Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { calledChannel, whyNotDone } from "./channels.ts";
import { Icon } from "./Icon.tsx";
import { Page } from "./Page.tsx";
import { ARM_MS } from "./second-press.ts";
import { useStill, type Still } from "./still.ts";
import { BotName, Said, displayName, isolate, spokenName } from "./text.tsx";
import { useToast } from "./toast.ts";
import { Fold } from "./Work.tsx";

/** From this many letters on the field says how many there are. */
const NAME_NEAR = 60;
/** How many bots the preview names before it says how many more there are. */
const NAMED = 3;

export interface ChannelPageProps {
  state: ClientState;
  /** Null: a new one. */
  channelId: ChannelId | null;
  /** Its buttons are at the top, not at the foot. */
  side: boolean;
  onBack: () => void;
  /** Null: the service makes none. */
  onNewBot: (() => void) | null;
  notice: ReactNode;
}

export function ChannelPage(props: ChannelPageProps) {
  const { state, channelId, onBack, onNewBot, notice } = props;
  const words = t.channelPage;
  const draft = state.channelDraft;
  const page = { title: words.title, back: t.newBot.back, onBack, notice };
  const act = state.channelActs.get(channelId);
  // One that is being made, or was a moment ago, has its place.
  if (channelId === null && (act === undefined || act.status === "failed")) {
    if (isFull(state)) {
      const { head, says, what, go } = words.limit;
      return (
        <Page {...page}>
          <OneCard icon="stop" head={head} says={says} what={what} go={go} onGo={onBack} />
        </Page>
      );
    }
    const here = botsFor(state, null);
    if (here.length < CHANNEL_BOTS_MIN) {
      const { head, says, what, make } = words.few;
      const found = what(here[0] === undefined ? null : isolate(here[0].name));
      return (
        <Page {...page}>
          {onNewBot === null ? (
            <OneCard icon="talk" head={head} says={says} what={found} go={words.limit.go} onGo={onBack} />
          ) : (
            <OneCard icon="talk" head={head} says={says} what={`${found} ${make(here.length)}`} go={t.newBot.title} onGo={onNewBot} />
          )}
        </Page>
      );
    }
  }
  // It opens in a moment.
  if (draft === null) return <Page {...page} children={null} />;
  return <Form {...props} draft={draft} />;
}

const OneCard = ({ icon, head, says, what, go, onGo }: { icon: "stop" | "talk"; head: string; says: string; what: string; go: string; onGo: () => void }) => (
  <div className="page-column page-cards one-card">
    <Card icon={icon} head={head} says={says}>
      <p className="fb-text-body">{what}</p>
      <button type="button" className="enter fb-text-strong" onClick={onGo}>
        {go}
      </button>
    </Card>
  </div>
);

/** What still misses, in one sentence. Empty: nothing. */
function missingText(draft: ChannelDraft): string {
  const { name, bots } = missingIn(draft);
  const words = t.channelPage.missing;
  if (name) return bots > 0 ? words.both : words.name;
  return bots > 0 ? words.bots(bots) : "";
}

function Form({ state, channelId, side, onBack, notice, draft }: ChannelPageProps & { draft: ChannelDraft }) {
  const client = useClient();
  const say = useToast();
  const words = t.channelPage;
  const { of } = draft;
  const act = state.channelActs.get(channelId);
  const removes = act?.command.type === "removeChannel";
  // One that was made is not on this page any more, as soon as the space has it.
  const sending = act?.status === "sending" || (act?.status === "done" && !removes);
  /** The service has something of the channel's to answer: until then nothing here changes. */
  const busy = act?.status === "sending" || sending;
  const failed = act?.status === "failed" && !removes ? act : null;
  const refusal = failed?.refusal ?? null;
  const asking = useAsking(of);
  /** The owner tried to save it with this name as it is. */
  const [tried, setTried] = useState(false);
  const name = useRef<HTMLInputElement>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const isNew = channelId === null;
  useEffect(() => {
    // On a phone the keyboard does not jump up by itself.
    if (isNew && window.matchMedia("(hover: hover)").matches) name.current?.focus({ preventScroll: true });
  }, [isNew]);
  useEffect(() => {
    if (refusal === "nameTaken") name.current?.focus();
  }, [refusal]);

  const missing = missingText(draft);
  const holder = channelNamed(state, of, draft.name);
  const nameWrong =
    refusal === "nameTaken" || (tried && holder !== undefined) ? (holder?.name == null ? t.refusal.nameTaken : words.taken(calledChannel(holder.name))) : tried && missingIn(draft).name ? t.newBot.wrong.name.quick : null;
  const change = (next: (draft: ChannelDraft) => ChannelDraft) => client.changeChannel(next);
  const save = () => {
    if (busy) return;
    if (missingIn(draft).name || holder !== undefined) {
      setTried(true);
      name.current?.focus();
    } else if (missing !== "") say(missing);
    else client.saveChannel();
  };
  const reset = () => {
    if (busy) return;
    client.resetChannel();
    setTried(false);
    scroll.current?.focus({ preventScroll: true });
    say(words.wasReset);
  };

  /** The name says by itself that it is taken. */
  const isStopped = failed !== null && refusal !== "nameTaken";
  const missingLine = <p className="missing fb-text-hint">{missing}</p>;
  const main = (
    <button type="button" className={`main-button fb-text-strong${missing === "" ? "" : " main-button-faint"}`} aria-disabled={busy || undefined} onClick={save}>
      {sending ? (
        <>
          <Dots />
          {isNew ? words.making : words.saving}
        </>
      ) : isStopped ? (
        t.newBot.again
      ) : isNew ? (
        words.make
      ) : (
        words.save
      )}
    </button>
  );
  const back = !isNew && (
    <button type="button" className="quiet-button fb-text-strong" aria-disabled={busy || undefined} onClick={reset}>
      {words.reset}
    </button>
  );
  const hasButtons = isNew || isChanged(draft);

  return (
    <Page
      title={of === null ? words.title : words.edit(calledChannel(of.name ?? ""))}
      under={sending ? (isNew ? words.making : words.saving) : busy ? words.removing : of === null ? undefined : t.channel.members(of.botIds.length)}
      back={t.newBot.back}
      onBack={onBack}
      notice={notice}
      className="make-page channel-page"
      scroll={scroll}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !asking.asks) return;
        e.preventDefault();
        asking.withdraw();
      }}
      aside={
        side &&
        hasButtons && (
          <>
            {missingLine}
            {back}
            {main}
          </>
        )
      }
      foot={
        !side &&
        hasButtons && (
          <>
            {missing !== "" && missingLine}
            {main}
            {back}
          </>
        )
      }
    >
      <div className="channel-column">
        {isStopped && <Stopped key={failed.commandId} act={failed} />}
        <Preview state={state} draft={draft} />
        <div className="fields">
          <Line
            ref={name}
            id="channel-name"
            label={words.name}
            prefix="#"
            value={draft.name}
            max={CHANNEL_NAME_MAX}
            near={NAME_NEAR}
            wrong={nameWrong}
            fixed={busy}
            onChange={(value) => {
              setTried(false);
              change((d) => ({ ...d, name: value }));
            }}
            // On a phone the keyboard gives its room to the bots.
            onEnter={() => {
              if (!window.matchMedia("(hover: hover)").matches) name.current?.blur();
            }}
          />
        </div>
        <Members state={state} draft={draft} fixed={busy} onToggle={(bot) => change((d) => toggled(d, bot.botId))} />
        {of !== null && <Removal channel={of} act={act} fixed={busy} asking={asking} />}
      </div>
    </Page>
  );
}

/** Why the service did not save it, and what to do now. It is at the top, and the owner may be at the end of the bots. */
function Stopped({ act }: { act: Extract<ChannelAct, { status: "failed" }> }) {
  const { failed } = t.channelPage;
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => box.current?.scrollIntoView({ block: "nearest" }), []);
  const kept = act.command.type === "makeChannel" ? failed.notMade : failed.notSaved;
  return (
    <div ref={box} className="not-made">
      <Wrong>{whyNotDone(act)}</Wrong>
      <p className="fb-text-hint">{act.refusal === "tooMany" ? `${kept} ${failed.makeRoom}` : kept}</p>
    </div>
  );
}

/** The channel as a row of the home. */
function Preview({ state, draft }: { state: ClientState; draft: ChannelDraft }) {
  const words = t.channelPage;
  const bots = draft.botIds.flatMap((id) => state.bots.find((b) => b.botId === id) ?? []);
  const [only] = bots;
  const called = displayName(tidy(draft.name));
  const named = bots.slice(0, NAMED).map((b) => isolate(b.name));
  return (
    <div className="rows preview" role="group" aria-label={words.preview}>
      <div className="row">
        <span className="row-face">{only === undefined ? <NoFace /> : bots.length === 1 ? <Avatar bot={atRest(only)} size={42} still /> : <ChannelFaces state={state} channel={{ botIds: draft.botIds }} />}</span>
        <span className="row-text">
          {called === "" ? <span className="unnamed fb-text-strong ellipsis">{words.placeholder}</span> : <Said className="fb-text-strong ellipsis">{t.channel.named(called)}</Said>}
          <span className="row-hint fb-text-hint ellipsis">{bots.length === 0 ? words.nobody : t.newBot.list(bots.length > NAMED ? [...named, words.more(bots.length - NAMED)] : named)}</span>
        </span>
      </div>
    </div>
  );
}

/** Where the faces will be: an empty sheet. */
const NoFace = () => (
  <svg className="no-face" width="38" height="38" viewBox="0 0 38 38" fill="none" strokeWidth="1.6" strokeDasharray="3.4 3.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
    <path d="M9 3h20a6 6 0 0 1 6 6v17l-9 9H9a6 6 0 0 1-6-6V9a6 6 0 0 1 6-6Z" />
    <path d="M35 26h-6a3 3 0 0 0-3 3v6" />
  </svg>
);

/** What a bot does now is not what the page is about. One that is paused may not answer here. */
const atRest = (bot: Bot): Bot => (bot.activity === "paused" ? bot : { ...bot, activity: "idle" });

const byJob = (a: Bot, b: Bot): number => (a.job ?? a.name).localeCompare(b.job ?? b.name, t.locale) || a.name.localeCompare(b.name, t.locale);

function Members({ state, draft, fixed, onToggle }: { state: ClientState; draft: ChannelDraft; fixed: boolean; onToggle: (bot: Bot) => void }) {
  const words = t.channelPage.members;
  const n = draft.botIds.length;
  const isFullNow = n >= CHANNEL_BOTS_MAX;
  return (
    <section className="page-part">
      <h2 className="part-name fb-text-hint-strong">
        <span id="channel-members">{words.title}</span>
        <span className="field-count fb-text-situation">{words.count(n, CHANNEL_BOTS_MAX)}</span>
      </h2>
      <div role="status">{isFullNow && <p className="part-says fb-text-hint">{words.full}</p>}</div>
      <ul className="rows" aria-labelledby="channel-members">
        {[...botsFor(state, draft.of)].sort(byJob).map((bot) => {
          const isIn = draft.botIds.includes(bot.botId);
          return (
            <li key={bot.botId}>
              <label className="row member">
                <span className="row-face">
                  <Avatar bot={atRest(bot)} size={42} still />
                </span>
                <BotName bot={bot} className="member-name fb-text-strong" />
                <input type="checkbox" value={bot.botId} aria-label={spokenName(bot)} checked={isIn} disabled={!isIn && isFullNow} aria-disabled={fixed || undefined} onChange={() => !fixed && onToggle(bot)} />
                <span className="member-box">
                  <Icon name="check" size={16} stroke={3.2} />
                </span>
              </label>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

interface Asking extends Still {
  /** The next press removes it. */
  readonly asks: boolean;
  /** The question was taken back because its button moved. */
  readonly moved: boolean;
  readonly ask: () => void;
  readonly end: () => void;
  /** Ends it. The focus goes to the button when it was on what goes with the question. */
  readonly withdraw: () => void;
}

/** The question before a channel is removed. It is about all that the page shows of the channel: when that changes, it has to be asked again. */
function useAsking(channel: Channel | null): Asking {
  const about = channel === null ? null : JSON.stringify([channel.channelId, calledChannel(channel.name ?? ""), [...channel.botIds].sort()]);
  const [asked, setAsked] = useState<string | null>(null);
  const [moved, setMoved] = useState(false);
  if (asked !== null && asked !== about) setAsked(null);
  const asks = asked !== null && asked === about;
  const end = () => setAsked(null);
  const endAt = (el: HTMLElement | null) => {
    end();
    // "Cancelar" goes, and must not take the focus with it.
    if (el?.parentElement?.contains(document.activeElement) === true) el.focus({ preventScroll: true });
  };
  const { ref, saw } = useStill(asks ? about : null, ARM_MS, (el) => {
    endAt(el);
    setMoved(true);
  });
  return {
    ref,
    saw,
    asks,
    moved,
    ask: () => {
      setAsked(about);
      setMoved(false);
    },
    end,
    withdraw: () => endAt(ref.current),
  };
}

/** Removing the channel: what goes, what stays, and the button that asks for a second press. */
function Removal({ channel, act, fixed, asking }: { channel: Channel; act: ChannelAct | undefined; fixed: boolean; asking: Asking }) {
  const client = useClient();
  const words = t.channelPage.removal;
  const { channelId, botIds } = channel;
  const { ref, saw, asks, moved, ask, end } = asking;
  const [open, setOpen] = useState(false);
  const mine = act?.command.type === "removeChannel" ? act : undefined;
  const removing = mine?.status === "sending";
  const failed = mine?.status === "failed" && !asks ? mine : null;
  const press = () => {
    if (asks) {
      end();
      client.removeChannel(channelId);
      return;
    }
    client.endChannelAct(channelId);
    ask();
  };
  return (
    <section className="page-part">
      <h2 className="part-name fb-text-hint-strong">{words.title}</h2>
      <ul className="rows removal">
        <Fold
          icon="bin"
          name={words.name}
          says={words.says}
          open={open}
          onToggle={() => {
            setOpen(!open);
            end();
          }}
        >
          <dl className="goes-stays fb-text-hint">
            <dt className="danger fb-text-hint-strong">{words.goes}</dt>
            <dd>{words.goesWhat}</dd>
            {botIds.length > 0 && (
              <>
                <dt className="fb-text-hint-strong">{words.stays}</dt>
                <dd>{words.staysWhat(botIds.length)}</dd>
              </>
            )}
          </dl>
          {failed !== null && <Wrong>{words.failed(whyNotDone(failed))}</Wrong>}
          <div className="channel-actions">
            <button
              type="button"
              className="fb-text-strong"
              ref={ref}
              data-asks={asks || undefined}
              aria-disabled={removing || fixed || undefined}
              onKeyDown={(e) => {
                if (e.repeat) e.preventDefault(); // a held key presses once
              }}
              onClick={(e) => {
                if (removing || fixed) return;
                if (!asks || saw(e)) press();
              }}
            >
              {removing ? (
                <>
                  <Dots />
                  {t.channelPage.removing}
                </>
              ) : (
                <span className="wraps">{asks ? words.confirm : failed === null ? words.remove(calledChannel(channel.name ?? "")) : words.again}</span>
              )}
            </button>
            {asks && (
              <button
                type="button"
                className="take-back fb-text-strong"
                onClick={() => {
                  end();
                  ref.current?.focus({ preventScroll: true });
                }}
              >
                {words.cancel}
              </button>
            )}
            <span className="visually-hidden" role="status">
              {asks ? t.devices.again : moved && t.confirm.withdrawn}
            </span>
          </div>
        </Fold>
      </ul>
    </section>
  );
}

/** A channel where nothing was said yet: who reads what the owner writes. */
export function ChannelArrived({ state, channel }: { state: ClientState; channel: Channel }) {
  const names = channel.botIds.flatMap((id) => state.bots.find((b) => b.botId === id) ?? []).map((b) => isolate(b.name));
  return (
    <div className="arrived">
      <ChannelFaces state={state} channel={channel} />
      <b className="fb-text-title wraps">
        <Said>{t.channel.named(channel.name ?? "")}</Said>
      </b>
      <p className="fb-text-body wraps">{t.channelPage.reads(t.newBot.list(names), names.length)}</p>
    </div>
  );
}
