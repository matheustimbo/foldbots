// The shell. A phone shows the home, the settings or one page over them. From 600 px the list and what it opens
// stand side by side, from 840 the places go to the side, and from 1200 a third column says who the owner talks to.
// Where the page is lives in the URL hash (route.ts).
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";
import type { ClientId } from "@foldbots/client-contract";
import { t } from "../i18n/index.ts";
import { AddDevice } from "./AddDevice.tsx";
import { useClient, useClientPart, useClientState } from "./client-context.ts";
import { Confirm } from "./Confirm.tsx";
import { Conversation } from "./Conversation.tsx";
import { Devices } from "./Devices.tsx";
import { EmptySide } from "./EmptySide.tsx";
import { EntryPage, NoContact } from "./EntryPage.tsx";
import { groupsOf } from "./groups.ts";
import { Home, freshHome } from "./Home.tsx";
import { MemoryContext, hasUnsent, newMemory } from "./memory.ts";
import { Newcomer, NewcomerAloud } from "./Newcomer.tsx";
import { Panel } from "./Panel.tsx";
import { NewRequest, Places, type OpenPlace } from "./Places.tsx";
import { useStateReactions } from "./reactions.ts";
import { ADD_DEVICE, DEVICES, HOME, SETTINGS, goTo, goUp, isSettings, leaveAll, useRoute, type Route } from "./route.ts";
import { Settings } from "./Settings.tsx";
import { displayName, forDisplay, isolate } from "./text.tsx";
import { TOAST_MS, ToastContext, useToast, type Say } from "./toast.ts";
import { closedText } from "./words.ts";

/** The least width of each layout after the phone's, as in app.css. */
const HALVES = "(min-width: 600px)";
const SIDE = "(min-width: 840px)";
const THREE = "(min-width: 1200px)";

function useMedia(query: string): boolean {
  const subscribe = useCallback(
    (notify: () => void) => {
      const media = window.matchMedia(query);
      media.addEventListener("change", notify);
      return () => media.removeEventListener("change", notify);
    },
    [query],
  );
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches);
}

function Splash({ text, reload = false }: { text: string; reload?: boolean }) {
  return (
    <main className="splash">
      <div>
        <p className="fb-text-body" role="status">
          {text}
        </p>
        {/* Nothing was read or written yet: there is nothing to lose. */}
        {reload && (
          <button type="button" className="link fb-text-hint-strong" onClick={reloadPage}>
            {t.app.reload}
          </button>
        )}
      </div>
    </main>
  );
}

const reloadPage = () => window.location.reload();

/** An installation that does not say where its service is. */
export const NoAddress = () => <Splash text={t.app.noAddress} />;

/** Until the browser gives the key that the client needs. */
export const Starting = () => <Splash text={t.app.connecting} />;

export function App() {
  const isOut = useClientPart((s) => s.entry?.step === "refused");
  const [toast, setToast] = useState<{ readonly text: string; readonly ms: number } | null>(null);
  const say = useCallback<Say>((text, ms = TOAST_MS) => setToast({ text, ms }), []);
  useEffect(() => {
    if (toast === null) return;
    const timer = setTimeout(() => setToast(null), toast.ms);
    return () => clearTimeout(timer);
  }, [toast]);
  // A device that is out shows nothing of the space, not even in passing.
  if (isOut && toast !== null) setToast(null);
  return (
    <ToastContext value={say}>
      <Screen />
      <p className={toast === null ? "visually-hidden" : "toast fb-text-hint-strong"} role="status">
        {toast?.text}
      </p>
    </ToastContext>
  );
}

function Screen() {
  const entry = useClientPart((s) => s.entry);
  const status = useClientPart((s) => s.status);
  const closed = useClientPart((s) => s.closed);
  const hasSpace = useClientPart((s) => s.space !== null);
  const say = useToast();
  const isOut = entry?.step === "refused";
  useEffect(() => {
    if (isOut) leaveAll();
  }, [isOut]);
  /** What this device is called, from when it got in until the space is there to say so over. */
  const called = useRef<string | null>(null);
  useEffect(() => {
    if (entry?.step === "paired") called.current = entry.name;
    if (!hasSpace || called.current === null) return;
    say(t.entry.paired(isolate(displayName(called.current))));
    called.current = null;
  }, [entry, hasSpace, say]);
  if (entry !== null && entry.step !== "paired") return <EntryPage entry={entry} />;
  if (hasSpace) return <Space />;
  if (status === "outdated") return <Splash text={t.app.outdated} reload />;
  const why = closedText(closed);
  if (why !== null) return <Splash text={why} />;
  if (entry !== null) return <EntryPage entry={{ step: "pairing", name: entry.name }} />;
  return status === "offline" ? <NoContact /> : <Starting />;
}

/** The space, and all that the page remembers of it: that goes with this when the device is shut out. */
function Space() {
  const client = useClient();
  const raw = useClientState();
  const state = useMemo(() => forDisplay(raw, t.bot.unnamed, t.devices.unnamed), [raw]);
  useStateReactions(raw);
  const beside = useMedia(HALVES);
  const side = useMedia(SIDE);
  const three = useMedia(THREE);
  const asked = useRoute();
  // A service older than the devices has none to show.
  const route = state.devices === null && isSettings(asked) ? SETTINGS : asked;
  const [home, setHome] = useState(freshHome);
  const [memory] = useState(newMemory);
  const [openDevice, setOpenDevice] = useState<ClientId | null>(null);
  /** Where the page was before. The settings give the focus back to the row of the devices, whatever led back. */
  const [[at, before], setAt] = useState<readonly [Route["at"], Route["at"] | null]>([route.at, null]);
  if (at !== route.at) setAt([route.at, at]);
  useEffect(() => client.holdsUnsent(() => hasUnsent(memory, client.getState())), [client, memory]);
  useEffect(
    () =>
      client.subscribe(() => {
        // React holds the last field in focus until the focus leaves it, and through it all that was on screen.
        if (client.getState().space === null && document.activeElement instanceof HTMLElement) document.activeElement.blur();
      }),
    [client],
  );
  const noLink = route.at === "addDevice" && state.link === null;
  useEffect(() => {
    if (route.at !== "addDevice") client.leaveLink();
    // The page was loaded again there, or the owner went back to it: a link is made only when they ask.
    else if (noLink) goUp();
  }, [client, route.at, noLink]);

  const closed = closedText(state.closed);
  const channel = route.at === "talk" ? state.channels.find((c) => c.channelId === route.channelId) : undefined;
  const banner = state.status !== "live" && (
    <div className="notice connection-banner fb-text-hint">
      <span role="status">{state.status === "outdated" ? t.app.outdated : (closed ?? t.app.reconnecting)}</span>
      {/* What was written and not sent lives in the page. */}
      {state.status === "outdated" && (
        <Confirm className="link fb-text-hint-strong" of="page" says={t.app.reload} does={t.confirm.reloadDoes} loses={() => hasUnsent(memory, state)} onConfirm={reloadPage} />
      )}
    </div>
  );
  const go = (to: Route) => goTo(to, beside);
  const goToPlace = (place: OpenPlace) => {
    if (place === "bots") {
      if (route.at === "settings") goUp();
      else if (isSettings(route)) go(HOME);
      return;
    }
    if (route.at === "settings") return;
    // The home comes back where it was, and with the focus where the owner put it.
    setHome({ ...home, scroll: document.querySelector(".home .list")?.scrollTop ?? 0, from: null });
    go(SETTINGS);
  };
  const toDevices = (open: ClientId | null) => {
    setOpenDevice(open);
    go(DEVICES);
  };
  const strip = <Newcomer state={state} onUnknown={toDevices} />;

  const inSettings = isSettings(route);
  const page: ReactNode =
    channel !== undefined ? (
      <Conversation key={channel.channelId} state={state} channelId={channel.channelId} wide={beside} onBack={goUp} notice={!beside && banner} strip={!beside && strip} />
    ) : route.at === "devices" ? (
      <Devices
        key="devices"
        state={state}
        beside={beside}
        side={side}
        open={openDevice}
        onOpen={setOpenDevice}
        onBack={goUp}
        onAdd={() => {
          client.askForLink();
          go(ADD_DEVICE);
        }}
        notice={!beside && banner}
      />
    ) : route.at === "addDevice" ? (
      <AddDevice
        key="add"
        state={state}
        onBack={(open) => {
          setOpenDevice(open ?? null);
          goUp();
        }}
        notice={!beside && banner}
      />
    ) : null;

  /** Escape goes back, as far as it goes: beside the list, from a conversation first to the open row. What is open in a page closes before it. */
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    if (inSettings) {
      // The place stays on screen when the settings go, and what has the focus in them does not.
      if (route.at === "settings" || beside) e.currentTarget.querySelector<HTMLElement>(".place[aria-current]")?.focus({ preventScroll: true });
      if (route.at === "devices" && beside) go(HOME);
      else goUp();
      return;
    }
    if (channel === undefined) return;
    const row = beside ? e.currentTarget.querySelector<HTMLElement>(".row[aria-current]") : null;
    if (row === null || row === document.activeElement) goUp();
    else row.focus();
  };

  return (
    <MemoryContext value={memory}>
      <div className="app" data-width={three ? "three" : side ? "side" : beside ? "halves" : "phone"} onKeyDown={onKeyDown}>
        {(beside || page === null) && (
          <div key="home" className="home" role={beside ? undefined : "main"}>
            {inSettings ? (
              <Settings
                key={route.at === "settings" ? "settings" : "beside"}
                devices={state.devices?.length ?? null}
                side={side}
                open={route.at !== "settings"}
                back={before === "devices"}
                onDevices={() => toDevices(null)}
                notice={banner}
              />
            ) : (
              <Home
                state={state}
                side={side}
                openChannel={beside && channel ? channel.channelId : null}
                memory={home}
                onMemory={setHome}
                onOpen={(channelId) => go({ at: "talk", channelId })}
                notice={banner}
                strip={strip}
              />
            )}
            <Places here={inSettings ? "settings" : "bots"} waiting={groupsOf(state).waiting.length} onGo={goToPlace}>
              {!side && <NewRequest />}
            </Places>
          </div>
        )}
        {/* The same element at every width: a device that opens or closes keeps the page and its text. */}
        {(beside || page !== null) && (
          <main key="side" className="side">
            {page ??
              (inSettings ? (
                <section className="empty-side">
                  <p className="fb-text-empty-side">{t.settings.choose}</p>
                </section>
              ) : (
                <EmptySide state={state} size={side ? 52 : 42} onOpen={(channelId) => go({ at: "talk", channelId })} />
              ))}
          </main>
        )}
        {three && channel !== undefined && <Panel key="panel" state={state} channel={channel} onOpen={(channelId) => go({ at: "talk", channelId })} />}
      </div>
      <NewcomerAloud state={state} shown={!inSettings} />
    </MemoryContext>
  );
}
