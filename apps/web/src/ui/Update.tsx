// The page of updates: which version runs, whether there is a newer one, and how far the owner's update is. What it says
// comes from `updateView`; what the owner can press comes from the contract, by the same state. The page never says that
// something went by itself: each step is what the service said last.
import type { UpdateDevice, UpdateOffer, UpdateProblem, UpdateRunId } from "@foldbots/client-contract";
import { Fragment, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import type { ClientState } from "../core/model.ts";
import { atWork, updateView, whoOf, type UpdateView } from "../core/update.ts";
import { t } from "../i18n/index.ts";
import { useArming } from "./arming.ts";
import { Avatar } from "./Avatar.tsx";
import { Card, CopyBox, Dots, Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { namesOf } from "./groups.ts";
import { Icon } from "./Icon.tsx";
import { ARM_MS } from "./second-press.ts";
import { useStill } from "./still.ts";
import { Said, displayName, inFull, isolate } from "./text.tsx";
import { beganAt, useNow, versionDate } from "./time.ts";
import { useToast } from "./toast.ts";

/** The faces of the bots at work: as many as fit beside what is said of them. */
const FACES = 3;
/** What is left under the button that takes the question back, in px. */
const ROOM = 14;

export interface UpdateProps {
  state: ClientState;
  /** The list of settings is beside it. */
  beside: boolean;
  onBack: () => void;
  notice: ReactNode;
}

/** The dates of the version that runs and of the one offered, told apart when they are of the same day. */
export function useVersionDates({ update: { now } }: ClientState): { readonly running: string; readonly offered: string | null } {
  const today = useNow();
  if (now === null) return { running: "", offered: null };
  const { running, offer } = now;
  return { running: versionDate(running.madeAt, today, offer?.madeAt), offered: offer === undefined ? null : versionDate(offer.madeAt, today, running.madeAt) };
}

export function Update({ state, beside, onBack, notice }: UpdateProps) {
  const client = useClient();
  const say = useToast();
  const title = useRef<HTMLHeadingElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const { running, offered } = useVersionDates(state);
  const { last, offer } = state.update.now ?? {};
  /** The end of an update that the owner read and goes on from. */
  const [passed, setPassed] = useState<UpdateRunId | null>(null);
  const view = updateView(state.update, last !== undefined && passed === last.run.runId);
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => client.showUpdate(), [client]);

  // Another version came out while the owner read about this one.
  const shown = view?.is === "offer" ? view.offer.offerId : null;
  const before = useRef(shown);
  useEffect(() => {
    if (before.current !== null && shown !== null && before.current !== shown) say(t.update.offer.newer);
    before.current = shown;
  }, [shown, say]);

  // What had the focus went with the card before. The page keeps it, or the keyboard would begin again from its top.
  const step = view === null ? "" : view.is === "preparing" ? `preparing ${view.step}` : view.is;
  useLayoutEffect(() => {
    if (document.activeElement === document.body) scroller.current?.focus({ preventScroll: true });
  }, [step]);

  if (view === null) return null;
  const look = () => {
    if (!client.lookForUpdate()) say(t.update.tooSoon);
  };
  const goOn = () => {
    if (offer === undefined) look();
    else setPassed(last?.run.runId ?? null);
  };
  const says = saysOf(view, running, offered);
  return (
    <section className="page update-page" data-talk="channel" aria-label={t.update.title}>
      <header className="conversation-header page-header">
        {!beside && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={t.devices.back}>
            <Icon name="arrowLeft" size={23} />
          </button>
        )}
        <span className="conversation-title">
          <h1 ref={title} tabIndex={-1} className="fb-text-title ellipsis">
            {t.update.title}
          </h1>
          <span className="page-under fb-text-situation">{t.update.version(running)}</span>
        </span>
      </header>
      <div className="page-scroll" ref={scroller} tabIndex={-1}>
        <div className="page-column page-cards">
          {notice}
          <ViewCard key={view.is} view={view} says={says} state={state} running={running} offered={offered} scroller={scroller} onLook={look} onGoOn={goOn} />
        </div>
      </div>
      <Aloud says={says} />
    </section>
  );
}

/** Says each step once, by the title of its card. The region is there before what it says, for the screen readers that need it. */
function Aloud({ says }: { says: string }) {
  const [there, setThere] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() => setThere(true));
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <p className="visually-hidden" role="status" data-aloud="update">
      {there && says}
    </p>
  );
}

/** The title of the card. */
function saysOf(view: UpdateView, running: string, offered: string | null): string {
  const words = t.update;
  switch (view.is) {
    case "looking":
      return words.looking.says;
    case "current":
      return words.current.says;
    case "neverLooked":
      return words.neverLooked.says;
    case "lookFailed":
      return words.noAnswer.says;
    case "offer":
      return words.offer.says(offered ?? "");
    case "preparing":
      return view.step === 1 ? words.going.fetching : words.going.building;
    case "changing":
      return view.late ? words.late.says : words.going.changing;
    case "underWay":
      return words.going.other;
    case "leaving":
      return words.leaving.says;
    case "left":
      return words.left.says;
    case "done":
      return words.done.says(running);
    case "failed":
      return words.failed.says;
    case "historyChanged":
      return words.history.says;
    case "failedThreeTimes":
      return words.threeTimes.says;
    case "wentBack":
      return words.wentBack.says(running);
    case "ended":
      return words.ended.says;
    case "needsComputer":
      return words.computer.says;
  }
}

interface ViewProps {
  view: UpdateView;
  says: string;
  state: ClientState;
  running: string;
  offered: string | null;
  scroller: React.RefObject<HTMLDivElement | null>;
  onLook: () => void;
  onGoOn: () => void;
}

function ViewCard({ view, says, state, running, offered, scroller, onLook, onGoOn }: ViewProps) {
  const words = t.update;
  const live = state.status === "live";
  const dots = <Dots />;
  switch (view.is) {
    case "looking":
      return (
        <Card sign={dots} head={words.looking.head} says={says} brief>
          {null}
        </Card>
      );
    case "current":
      return (
        <Card icon="check" head={words.current.head} says={says} brief>
          <p>{words.current.hint(running)}</p>
          <Act says={words.lookAgain} ready={live} onAct={onLook} />
        </Card>
      );
    case "neverLooked":
      return (
        <Card icon="update" head={words.neverLooked.head} says={says} brief>
          <p>{words.neverLooked.hint}</p>
          <Act says={words.look} ready={live} onAct={onLook} />
        </Card>
      );
    case "lookFailed":
      return (
        <Card icon="network" head={words.noAnswer.head} says={says}>
          <p>{view.computer ? words.noAnswer.computer : words.noAnswer.hint}</p>
          <Act says={words.tryAgain} ready={live} strong onAct={onLook} />
        </Card>
      );
    case "offer":
      return <OfferCard says={says} offer={view.offer} old={view.lookFailed} state={state} scroller={scroller} />;
    case "preparing":
      return (
        <Card sign={dots} head={words.going.head} aside={words.going.step(view.step)} says={says}>
          <p>{words.going.stillWorks}</p>
          <Began state={state} />
          <Steps now={view.step} />
          <Leave state={state} />
        </Card>
      );
    case "leaving":
      return (
        <Card sign={dots} head={words.leaving.head} says={says} brief>
          <p>{words.leaving.hint}</p>
        </Card>
      );
    case "left":
      return (
        <Card icon="check" head={words.left.head} says={says}>
          <p>{words.left.hint(running)}</p>
          <WhoLeft state={state} view={view} />
          {offered === null ? <Act says={words.lookAgain} ready={live} onAct={onLook} /> : <SeeOffer />}
        </Card>
      );
    case "changing":
      if (view.late) {
        return (
          <Card icon="clock" head={words.going.head} aside={words.going.step(3)} says={says}>
            <p>{words.late.hint}</p>
            <CopyBox code text={words.status} copied={words.commandCopied} />
            <p className="aside-text">{words.late.then}</p>
          </Card>
        );
      }
      return (
        <Card sign={dots} head={words.going.head} aside={words.going.step(3)} says={says}>
          <p>{words.going.comesBack}</p>
          <Began state={state} />
          <Steps now={3} />
        </Card>
      );
    case "underWay":
      return (
        <Card sign={dots} head={words.going.head} says={says}>
          <Began state={state} />
        </Card>
      );
    case "done":
      return (
        <Card icon="check" head={words.done.head} aside={t.time.now} says={says}>
          <p>{words.done.hint}</p>
        </Card>
      );
    case "failed": {
      const why = whyFailed(view.problem);
      return (
        <Card icon="stop" head={words.failed.head} says={says}>
          <p>{words.failed.stays(running)}</p>
          <div className="way">
            <b>{why.says}</b>
            <span className="trail">{why.then}</span>
          </div>
          <Act says={words.tryAgain} ready onAct={onGoOn} />
        </Card>
      );
    }
    case "historyChanged":
      return (
        <Card icon="stop" head={words.failed.head} says={says} wrong>
          <p>{words.history.hint}</p>
          <p>{words.failed.stays(running)}</p>
          <div className="way">
            <b>{words.history.first}</b>
            <span className="trail">{words.history.run}</span>
            <CopyBox code text={words.status} copied={words.commandCopied} />
          </div>
        </Card>
      );
    case "failedThreeTimes":
      return (
        <Card icon="computer" head={words.computer.head} says={says}>
          <p>{words.threeTimes.hint(running)}</p>
          <CopyBox code text={words.bring} copied={words.commandCopied} />
          <p className="aside-text">{words.threeTimes.then}</p>
        </Card>
      );
    case "wentBack":
      return (
        <Card icon="update" head={words.failed.head} says={says}>
          <p>{words.wentBack.hint}</p>
          <Act says={words.lookAgain} ready={live} onAct={onLook} />
        </Card>
      );
    case "ended":
      return (
        <Card icon="update" head={words.ended.head} says={says}>
          <p>{words.ended.hint(running)}</p>
          <Act says={words.lookAgain} ready={live} onAct={onLook} />
        </Card>
      );
    case "needsComputer":
      return (
        <Card icon="computer" head={words.computer.head} says={says}>
          <p>{words.computer.hint(view.offer === null ? null : offered)}</p>
          <CopyBox code text={words.bring} copied={words.commandCopied} />
        </Card>
      );
  }
}

function whyFailed(problem: UpdateProblem | null): { readonly says: string; readonly then: string } {
  const { why, unknown } = t.update.failed;
  return typeof problem === "string" && problem in why ? why[problem as keyof typeof why] : unknown;
}

/** One press that loses nothing. `ready`: there is a connection to ask by. */
function Act({ says, ready, strong = false, onAct }: { says: string; ready: boolean; strong?: boolean; onAct: () => void }) {
  return (
    <div className="answers">
      <button type="button" className={`answer fb-text-strong${strong ? " answer-recommended" : ""}`} aria-disabled={!ready || undefined} onClick={() => ready && onAct()}>
        {says}
      </button>
    </div>
  );
}

function SeeOffer() {
  const client = useClient();
  return <Act says={t.update.left.see} ready onAct={() => client.passLeft()} />;
}

/** Who did it, as the end of a sentence. Of this device nothing is said. */
function whom(by: UpdateDevice | undefined, { clientId }: ClientState): string {
  const who = whoOf(by, clientId);
  if (who === "here") return "";
  return who === "computer" ? t.update.whom.computer : t.update.whom.device(isolate(displayName(who.device) || t.devices.unnamed));
}

/** When the update began, and who began it when it was not this device. */
function Began({ state }: { state: ClientState }) {
  const now = useNow();
  const run = state.update.now?.run;
  return run === undefined ? null : <p className="aside-text">{t.update.going.began(beganAt(run.at, now), whom(run.by, state))}</p>;
}

/** When it was left and by whom. Whoever left it here knows. */
function WhoLeft({ state, view: { left } }: { state: ClientState; view: Extract<UpdateView, { is: "left" }> }) {
  const now = useNow();
  const by = whom(left.by, state);
  return by !== "" && <p className="aside-text">{t.update.left.at(beganAt(left.at, now), by)}</p>;
}

/** What is done, what goes on and what comes. No bar and no percentage: nobody knows one. */
function Steps({ now }: { now: 1 | 2 | 3 }) {
  const { fetch, build, change, done, now: goesOn, later } = t.update.steps;
  return (
    <ol className="steps">
      {[fetch, build, change].map(({ says, hint }, i) => {
        const is = i + 1 < now ? "done" : i + 1 === now ? "now" : "later";
        return (
          <li key={says} data-step={is} aria-current={is === "now" ? "step" : undefined}>
            <span className="step-mark">{is === "done" ? <Icon name="check" size={15} stroke={2.8} /> : is === "now" && <Dots />}</span>
            <div>
              <span className={is === "now" ? "fb-text-strong" : ""}>{says}</span>
              <span className="visually-hidden">{is === "done" ? done : is === "now" ? goesOn : later}</span>
              {hint !== null && is !== "done" && <span className="step-hint">{hint}</span>}
            </div>
          </li>
        );
      })}
    </ol>
  );
}

/** One press leaves the update: nothing is lost. The button comes near where the finger said yes, so an early press on it does nothing. */
function Leave({ state }: { state: ClientState }) {
  const client = useClient();
  const runId = state.update.now?.run?.runId;
  const { ref, saw } = useStill(runId ?? null, ARM_MS);
  const ready = state.status === "live";
  return (
    <div className="answers">
      <button ref={ref} type="button" className="answer fb-text-strong" aria-disabled={!ready || undefined} onClick={(e) => ready && saw(e) && runId !== undefined && client.leaveUpdate(runId)}>
        {t.update.going.leave}
      </button>
    </div>
  );
}

function OfferCard({ says, offer, old, state, scroller }: { says: string; offer: UpdateOffer; old: boolean; state: ClientState; scroller: ViewProps["scroller"] }) {
  const client = useClient();
  const words = t.update.offer;
  const { asked } = state.update;
  const starting = asked?.command.type === "startUpdate" && asked.status !== "failed";
  const ready = state.status === "live" && !starting;
  const arming = useArming(offer.offerId, () => client.startUpdate(offer.offerId), { onAsk: () => client.forgetUpdateAsked() });
  const { asking, withdrawn, disarm, button } = arming;
  const actions = useRef<HTMLDivElement>(null);
  // What takes the question back comes under it, and may be past the foot of the page.
  useLayoutEffect(() => {
    const [box, el] = [scroller.current, actions.current];
    if (!asking || box === null || el === null) return;
    const over = el.getBoundingClientRect().bottom - box.getBoundingClientRect().bottom + ROOM;
    if (over > 0) box.scrollTop += over;
  }, [asking, scroller]);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || !asking) return;
    e.preventDefault();
    disarm();
  };
  const refusal = asked?.command.type === "startUpdate" && asked.status === "failed" ? asked.refusal : null;
  const { changes, moreChanges } = offer;
  return (
    <Card icon="update" head={words.head} says={says} onKeyDown={onKeyDown}>
      {changes.length + moreChanges === 0 ? (
        <p>{words.internal}</p>
      ) : (
        <>
          <h3 className="changes-title fb-text-hint-strong">{words.changes}</h3>
          <ul className="changes">
            {changes.map((change, i) => (
              <li key={i}>
                <Said>{inFull(change)}</Said>
              </li>
            ))}
            {moreChanges > 0 && <li>{words.more(moreChanges)}</li>}
          </ul>
        </>
      )}
      <AtWork state={state} />
      <p className="aside-text offer-rule">{words.then}</p>
      {old && <p className="aside-text">{words.old}</p>}
      {refusal !== null && (refusal === "computerUnreachable" || retried(refusal)) && <Wrong>{refusal === "computerUnreachable" ? words.silent : words.refused}</Wrong>}
      <div ref={actions} className="device-actions">
        <button
          type="button"
          className="fb-text-strong"
          aria-disabled={!ready || undefined}
          {...button}
          onClick={(e) => {
            if (ready) button.onClick(e);
          }}
        >
          {asking || starting ? words.confirm : words.start}
        </button>
        {asking && (
          <button type="button" className="take-back fb-text-strong" onClick={disarm}>
            {words.cancel}
          </button>
        )}
        <span className="visually-hidden" role="status">
          {asking ? t.devices.again : withdrawn && t.confirm.withdrawn}
        </span>
      </div>
    </Card>
  );
}

/** A refusal that the state does not explain by itself. */
const retried = (refusal: unknown): boolean => refusal !== "offerGone" && refusal !== "updateOpen" && refusal !== "needsComputer";

/** Who works now, and the rule for whoever works then. The number is of now, and no promise. */
function AtWork({ state }: { state: ClientState }) {
  const words = t.update.offer;
  const { working, waiting } = atWork(state.bots);
  const [n, w] = [working.length, waiting.length];
  const all = [...working, ...waiting];
  const says = n > 0 && w > 0 ? words.both(n, w) : n > 0 ? words.working(n) : w > 0 ? words.waiting(w) : words.nobody;
  return (
    <div className="at-work">
      {all.length > 0 && (
        <span className="at-work-faces" aria-hidden="true">
          {all.slice(0, FACES).map((bot) => (
            <Fragment key={bot.botId}>
              <Avatar bot={bot} size={36} />
            </Fragment>
          ))}
        </span>
      )}
      <div>
        <b>{says}</b>
        {all.length > 0 && <span className="aside-text wraps">{namesOf(all.map((bot) => isolate(bot.name)))}</span>}
      </div>
      <p>{w > 0 ? words.stopsWaiting : words.stops}</p>
    </div>
  );
}
