// The owner's devices: who may open the app, by when each was used or under who let it in. One opens in its place, and
// leaves from there. After a removal, a card shows who had come in by the one that left.
import type { ClientId, Device } from "@foldbots/client-contract";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { aftermath, authorOf, byAuthor, byLastUse, deviceKind, letInBy, type Aftermath, type Author, type Placed } from "../core/devices.ts";
import { newcomers, type ClientState, type Removal } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Card, Dots, TimeRing, Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { Icon } from "./Icon.tsx";
import { useSecondsLeft } from "./left.ts";
import { deviceOrder, keepDeviceOrder, type DeviceOrder } from "./order.ts";
import { useRemoveButton, useRemoving, type Removing } from "./removing.ts";
import { Plate } from "./Settings.tsx";
import { useStill } from "./still.ts";
import { Said, isolate } from "./text.tsx";
import { addedAt, cameIn, dayAdded, lastSeen, minutesLeft, useNow } from "./time.ts";
import { useToast } from "./toast.ts";
import { whyNot } from "./words.ts";

/** Deeper than this a row stops moving right, and says in words who let its device in. */
const DEEPEST = 3;
/** How far right each level goes, and where the line of the first one is, in px. */
const STEP = 26;
const LINE = 29;
/** What is left between what came on screen and the foot and the top of the list, in px. */
const ROOM = 12;
const ROOM_OVER = 8;

const NONE: readonly Device[] = [];

const iconOf = ({ name }: Device) => deviceKind(name) ?? "device";
const seenAs = (device: Device, now: Date) => {
  const when = lastSeen(device.lastSeenAt, now);
  return when === null ? t.devices.inUse : t.devices.seen(when);
};

export interface DevicesProps {
  state: ClientState;
  /** The list of settings is beside it. */
  beside: boolean;
  /** The button that adds a device is at the top, not at the foot. */
  side: boolean;
  /** The device that is open. */
  open: ClientId | null;
  onOpen: (clientId: ClientId | null) => void;
  onBack: () => void;
  onAdd: () => void;
  notice: ReactNode;
}

export function Devices({ state, beside, side, open, onOpen, onBack, onAdd, notice }: DevicesProps) {
  const client = useClient();
  const say = useToast();
  const now = useNow();
  const [order, setOrder] = useState(deviceOrder);
  const title = useRef<HTMLHeadingElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLElement>(null);
  /** The devices the owner removed here, until they leave the list. */
  const leaving = useRef<{ readonly clientId: ClientId; readonly name: string; readonly more: boolean }[]>([]);

  const devices = state.devices ?? NONE;
  const me = state.clientId;
  const after = aftermath(devices, state.removed, me);
  const removing = useRemoving((clientId) => {
    const name = devices.find((d) => d.clientId === clientId)?.name ?? "";
    leaving.current.push({ clientId, name, more: after !== null });
  });

  useEffect(() => {
    title.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    const gone = leaving.current.filter(({ clientId }) => !devices.some((d) => d.clientId === clientId));
    const last = gone.at(-1);
    if (last === undefined) return;
    leaving.current = leaving.current.filter((l) => !gone.includes(l));
    // The button that had the focus is gone with its device.
    if (after === null) {
      say(last.more ? t.devices.leftWithNobody(isolate(last.name)) : t.devices.left(isolate(last.name)));
      scroller.current?.focus({ preventScroll: true });
      return;
    }
    if (scroller.current !== null) scroller.current.scrollTop = 0;
    card.current?.focus({ preventScroll: true });
  }, [devices, after, say]);
  useLayoutEffect(() => {
    if (open !== null) reveal(scroller.current, rowOf(scroller.current, open));
  }, [open]);
  const { armed } = removing;
  // What takes the question back comes under it, and may be past the foot of the list.
  useLayoutEffect(() => {
    if (armed !== null) reveal(scroller.current, rowOf(scroller.current, armed)?.querySelector(".device-actions"));
  }, [armed]);

  const inCard = new Set(after?.left.map(({ device }) => device.clientId));
  const rest = devices.filter((d) => !inCard.has(d.clientId));
  const rows: readonly Placed[] = order === "author" ? byAuthor(rest, state.removed, devices) : byLastUse(rest, me).map((device) => ({ device, depth: 0, more: [] }));
  const fresh = new Set(newcomers(state).map((d) => d.clientId));

  const choose = (to: DeviceOrder) => {
    if (to === order) return;
    setOrder(to);
    keepDeviceOrder(to);
    removing.disarm();
  };
  const focusOn = (clientId: ClientId, control: string) => rowOf(scroller.current, clientId)?.querySelector<HTMLElement>(control)?.focus({ preventScroll: true });
  const disarm = () => {
    removing.disarm();
    if (armed !== null) focusOn(armed, ".remove");
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    if (armed !== null) disarm();
    else if (open !== null) {
      focusOn(open, ".device-row");
      onOpen(null);
    } else return;
    e.preventDefault();
  };
  const toggle = (clientId: ClientId) => {
    removing.disarm();
    if (open !== null) client.forgetRemoval(open);
    onOpen(open === clientId ? null : clientId);
  };
  const add = <AddButton state={state} onAdd={onAdd} />;

  return (
    <section className="page" data-talk="channel" aria-label={t.devices.title} onKeyDown={onKeyDown}>
      <header className="conversation-header page-header">
        {!beside && (
          <button type="button" className="icon-button" onClick={onBack} aria-label={t.devices.back}>
            <Icon name="arrowLeft" size={23} />
          </button>
        )}
        <span className="conversation-title">
          <h1 ref={title} tabIndex={-1} className="fb-text-title ellipsis">
            {t.devices.title}
          </h1>
          <span className="page-under fb-text-situation">{devices.length > 1 ? t.settings.canOpen(devices.length) : t.devices.onlyThis}</span>
        </span>
        {side && add}
      </header>
      <div className="page-scroll" ref={scroller} tabIndex={-1}>
        <div className="page-column">
          {notice}
          {after !== null && (
            <>
              <After
                ref={card}
                after={after}
                state={state}
                now={now}
                removing={removing}
                onDisarm={disarm}
                onKeep={() => {
                  removing.disarm();
                  client.keepRest();
                  scroller.current?.focus({ preventScroll: true });
                }}
              />
              <h2 className="others fb-text-group">{t.devices.others}</h2>
            </>
          )}
          {after === null && devices.length < 2 && <p className="page-hint fb-text-hint">{t.devices.addAnother}</p>}
          {devices.length > 1 && (
            <div className="choice" role="group" aria-label={t.devices.order}>
              {(["use", "author"] as const).map((each) => (
                <button key={each} type="button" className="fb-text-choice" aria-pressed={order === each} onClick={() => choose(each)}>
                  {each === "use" ? t.devices.byUse : t.devices.byAuthor}
                </button>
              ))}
            </div>
          )}
          <ul className="rows devices" aria-label={t.devices.list}>
            {rows.map((row, i) => {
              const { clientId } = row.device;
              return (
                <DeviceRow
                  key={clientId}
                  row={row}
                  tree={order === "author"}
                  branches={(rows[i + 1]?.depth ?? 0) > row.depth}
                  state={state}
                  now={now}
                  fresh={fresh.has(clientId)}
                  open={open === clientId}
                  onToggle={() => toggle(clientId)}
                  removing={removing}
                  onDisarm={disarm}
                />
              );
            })}
          </ul>
        </div>
      </div>
      {!side && <div className="page-foot">{add}</div>}
    </section>
  );
}

const rowOf = (box: HTMLElement | null, clientId: ClientId) => [...(box?.querySelectorAll<HTMLElement>("[data-device]") ?? [])].find((row) => row.dataset.device === clientId);

/** Scrolls `box` until the whole of `el` is in view, or its start when it is taller. */
function reveal(box: HTMLElement | null, el: Element | null | undefined) {
  if (box === null || !el) return;
  const [around, view] = [el.getBoundingClientRect(), box.getBoundingClientRect()];
  if (around.bottom > view.bottom) box.scrollTop += Math.min(around.bottom - view.bottom + ROOM, around.top - view.top - ROOM_OVER);
  else if (around.top < view.top) box.scrollTop += around.top - view.top - ROOM_OVER;
}

/** Adds a device, or goes back to the link that is open. */
function AddButton({ state: { link }, onAdd }: { state: ClientState; onAdd: () => void }) {
  const left = useSecondsLeft(link?.step === "open" ? link.endsAt : null);
  return (
    <button type="button" className="add-device fb-text-strong" onClick={onAdd}>
      {left === null ? <Icon name="plus" size={21} stroke={2.4} /> : <TimeRing part={left.part} />}
      <span>
        {left === null ? (
          t.devices.add
        ) : (
          <>
            {t.devices.seeLink} <span className="ticks">{minutesLeft(left.seconds)}</span>
          </>
        )}
      </span>
    </button>
  );
}

interface RowProps {
  row: Placed;
  /** Each device stands under the one that let it in. */
  tree: boolean;
  /** Others stand under it. */
  branches: boolean;
  state: ClientState;
  now: Date;
  fresh: boolean;
  open: boolean;
  onToggle: () => void;
  removing: Removing;
  onDisarm: () => void;
}

function DeviceRow({ row: { device, depth, more }, tree, branches, state, now, fresh, open, onToggle, removing, onDisarm }: RowProps) {
  const { clientId, name } = device;
  const author = authorOf(device, state.devices ?? [], state.removed);
  const goes = removing.armed === clientId;
  const drawn = depth > 0 && depth <= DEEPEST;
  const at = Math.min(depth, DEEPEST);
  return (
    <li className="device" data-device={clientId} data-goes={goes || undefined} style={{ "--in": `${at * STEP}px` } as CSSProperties}>
      {tree && <Lines at={at} drawn={drawn} more={more} branches={branches && depth < DEEPEST} />}
      <button type="button" className="row device-row" aria-expanded={open} onClick={onToggle}>
        <span className="row-face">
          <Plate icon={iconOf(device)} />
        </span>
        <span className="row-text">
          <Said className="fb-text-strong">{name}</Said>
          <span className="device-hint fb-text-hint wraps">
            {cameInText(device, author, drawn, now)}
            {author !== null && author !== "removed" && drawn && <span className="visually-hidden">{t.devices.alsoBy(isolate(author.name))}</span>}
          </span>
        </span>
        <span className="row-end fb-text-note">
          {goes ? (
            <b className="danger">{t.devices.leaving}</b>
          ) : clientId === state.clientId ? (
            <b>{t.devices.thisOne}</b>
          ) : (
            fresh && <b className="fresh">{t.devices.fresh}</b>
          )}
          <span>{seenAs(device, now)}</span>
        </span>
      </button>
      {open && <Detail device={device} author={author} state={state} now={now} removing={removing} onDisarm={onDisarm} />}
    </li>
  );
}

/** When a device came in, and by whom. `drawn`: a line says by whom. */
function cameInText({ addedAt: at }: Device, author: Author, drawn: boolean, now: Date): string {
  if (author === "removed") return t.devices.byRemoved(dayAdded(at, now));
  return author === null || drawn ? t.devices.cameIn(cameIn(at, now)) : t.devices.by(isolate(author.name), dayAdded(at, now));
}

/** From each device to those it let in. */
function Lines({ at, drawn, more, branches }: { at: number; drawn: boolean; more: readonly boolean[]; branches: boolean }) {
  const left = (level: number) => ({ left: LINE + level * STEP });
  return (
    <>
      {more.slice(0, at).map((goesOn, level) => goesOn && <i key={level} className="line" style={left(level)} />)}
      {drawn && <i className="line line-turn" style={left(at - 1)} />}
      {branches && <i className="line line-down" style={left(at)} />}
    </>
  );
}

/** What one removal does, said before the first press. */
function effectOf(device: Device, { devices: list, removed, clientId: me }: ClientState): string {
  const devices = list ?? [];
  if (device.clientId === me) return devices.length > 1 ? t.devices.effect.thisOne : t.devices.effect.lastOne;
  const letIn = letInBy(devices, device.clientId, removed);
  const others = letIn.filter((d) => d.clientId !== me);
  const [first] = others;
  const thisOneToo = others.length < letIn.length;
  return [
    t.devices.effect.other,
    first && t.devices.effect.leaves(others.length, isolate(first.name)),
    thisOneToo && (first ? t.devices.effect.andThisOne : t.devices.effect.onlyThisOne),
  ]
    .filter(Boolean)
    .join(" ");
}

function Detail({ device, author, state, now, removing, onDisarm }: { device: Device; author: Author; state: ClientState; now: Date; removing: Removing; onDisarm: () => void }) {
  const { clientId } = device;
  const letIn = letInBy(state.devices ?? [], clientId, state.removed);
  const removal = state.removals.get(clientId);
  const failed = removal?.status === "failed" && removing.armed !== clientId ? removal.refusal : null;
  const ofThis = clientId === state.clientId;
  return (
    <div className="device-detail fb-text-hint">
      <dl>
        <Fact name={t.devices.author}>{author === null ? t.devices.noAuthor : author === "removed" ? t.devices.removedAuthor : <Said>{author.name}</Said>}</Fact>
        {letIn.length > 0 && <Fact name={t.devices.letIn}>{letIn.map((d) => isolate(d.name)).join(", ")}</Fact>}
        <Fact name={t.devices.added}>{addedAt(device.addedAt, now)}</Fact>
        <Fact name={t.devices.lastSeen}>{lastSeen(device.lastSeenAt, now) ?? t.time.now}</Fact>
      </dl>
      <div className="device-effect">
        <p className="wraps">{effectOf(device, state)}</p>
        {failed !== null && <Wrong>{t.devices.nothingRemoved(whyNot(failed))}</Wrong>}
        <Remove clientId={clientId} removal={removal} removing={removing} onDisarm={onDisarm} says={failed === null ? t.devices.remove : t.devices.tryAgain} asks={t.devices.confirm} of={ofThis ? ` ${t.devices.thisToo}` : ""} />
      </div>
    </div>
  );
}

const Fact = ({ name, children }: { name: string; children: ReactNode }) => (
  <div>
    <dt>{name}</dt>
    <dd className="wraps">{children}</dd>
  </div>
);

/** The button that removes a device, and the one that takes the question back. */
function Remove({ clientId, removal, removing, onDisarm, says, asks, of }: { clientId: ClientId; removal: Removal | undefined; removing: Removing; onDisarm: () => void; says: string; asks: string; /** What it is about, when the button is to say so. */ of: ReactNode }) {
  const asking = removing.armed === clientId;
  const button = useRemoveButton(clientId, removing);
  if (removal !== undefined && removal.status !== "failed") {
    return (
      <div className="device-actions">
        <button type="button" className="remove fb-text-strong" aria-disabled>
          <Dots />
          <span>
            {t.devices.removing}
            {of}
          </span>
        </button>
      </div>
    );
  }
  return (
    <div className="device-actions">
      <button type="button" className="remove fb-text-strong" data-asks={asking || undefined} {...button}>
        <span>
          {asking ? asks : says}
          {of}
        </span>
      </button>
      {asking && (
        <button type="button" className="take-back fb-text-strong" onClick={onDisarm}>
          {t.devices.cancel}
        </button>
      )}
      <span className="visually-hidden" role="status">
        {asking ? t.devices.again : removing.withdrawn === clientId && t.confirm.withdrawn}
      </span>
    </div>
  );
}

function After({ ref, after: { gone, left }, state, now, removing, onDisarm, onKeep }: { ref: React.Ref<HTMLElement>; after: Aftermath; state: ClientState; now: Date; removing: Removing; onDisarm: () => void; onKeep: () => void }) {
  const [first = ""] = gone;
  const only = gone.length === 1 ? isolate(first) : null;
  const { ref: keep, saw } = useStill(left.map(({ device }) => device.clientId).join(" "));
  return (
    <div className="page-cards">
      <Card ref={ref} icon="check" head={t.devices.after.head(gone.length, isolate(first))} says={t.devices.after.cameBy(left.length, only)} className="after">
        <p>{t.devices.after.hint(left.length)}</p>
        <ul>
          {left.map(({ device, by }) => {
            const removal = state.removals.get(device.clientId);
            return (
              <li key={device.clientId} data-device={device.clientId}>
                <Plate icon={iconOf(device)} />
                <div>
                  <Said as="b" className="fb-text-strong">
                    {device.name}
                  </Said>
                  <span className="after-hint fb-text-hint wraps">
                    {only !== null ? t.devices.cameIn(cameIn(device.addedAt, now)) : t.devices.by(isolate(by), dayAdded(device.addedAt, now))}, {seenAs(device, now)}
                  </span>
                </div>
                <Remove
                  clientId={device.clientId}
                  removal={removal}
                  removing={removing}
                  onDisarm={onDisarm}
                  says={t.devices.remove}
                  asks={t.devices.confirmShort}
                  of={
                    <>
                      {" "}
                      <span className="visually-hidden">{device.name}</span>
                    </>
                  }
                />
                {removal?.status === "failed" && removing.armed !== device.clientId && <Wrong>{t.devices.nothingRemoved(whyNot(removal.refusal))}</Wrong>}
              </li>
            );
          })}
        </ul>
        <div className="answers">
          <button type="button" className="answer fb-text-strong" ref={keep} onClick={(e) => saw(e) && onKeep()}>
            {t.devices.after.keep(left.length)}
          </button>
        </div>
      </Card>
    </div>
  );
}
