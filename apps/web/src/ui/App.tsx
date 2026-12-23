// The shell. A phone shows the home or one conversation. From 600 px the list and the conversation
// stand side by side, from 840 the places go to the side, and from 1200 a third column says who the
// owner talks to. The open conversation lives in the URL hash (#/c/<channel id>).
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore, type KeyboardEvent } from "react";
import { ChannelId } from "@foldbots/client-contract";
import { t } from "../i18n/index.ts";
import { useClient, useClientPart, useClientState } from "./client-context.ts";
import { Confirm } from "./Confirm.tsx";
import { Conversation } from "./Conversation.tsx";
import { EmptySide } from "./EmptySide.tsx";
import { Home, freshHome } from "./Home.tsx";
import { MemoryContext, hasUnsent, newMemory } from "./memory.ts";
import { Panel } from "./Panel.tsx";
import { useStateReactions } from "./reactions.ts";
import { forDisplay } from "./text.tsx";
import { closedText, entryText } from "./words.ts";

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

const subscribeHash = (notify: () => void) => {
  window.addEventListener("hashchange", notify);
  window.addEventListener("popstate", notify);
  return () => {
    window.removeEventListener("hashchange", notify);
    window.removeEventListener("popstate", notify);
  };
};

function useRoute(): ChannelId | null {
  const hash = useSyncExternalStore(subscribeHash, () => window.location.hash);
  const match = /^#\/c\/(.+)$/.exec(hash);
  return match?.[1] ? ChannelId(decodeURIComponent(match[1])) : null;
}

const address = (channelId: ChannelId | null) => (channelId === null ? "#/" : `#/c/${encodeURIComponent(channelId)}`);

/** What a history entry of a conversation says when the home is the entry before it. */
const FROM_HOME = "fromHome";
const cameFromHome = () => (window.history.state as unknown) === FROM_HOME;

function moved() {
  window.dispatchEvent(new PopStateEvent("popstate", { state: window.history.state as unknown }));
}

/** On a phone a conversation is a step from the home, which the device's back undoes. Beside the list it is not. */
function open(channelId: ChannelId, beside: boolean) {
  if (beside) window.history.replaceState(window.history.state, "", address(channelId));
  else window.history.pushState(FROM_HOME, "", address(channelId));
  moved();
}

function close() {
  if (cameFromHome()) {
    window.history.back();
    return;
  }
  window.history.replaceState(null, "", address(null));
  moved();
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
  const entry = useClientPart((s) => s.entry);
  const status = useClientPart((s) => s.status);
  const closed = useClientPart((s) => s.closed);
  const hasSpace = useClientPart((s) => s.space !== null);
  const isOut = entry?.step === "refused";
  useEffect(() => {
    // The address names a conversation of the space.
    if (isOut && window.location.hash !== "") window.history.replaceState(null, "", address(null));
  }, [isOut]);
  if (entry !== null) return <Splash text={entryText(entry)} />;
  if (!hasSpace) {
    if (status === "outdated") return <Splash text={t.app.outdated} reload />;
    return <Splash text={closedText(closed) ?? (status === "offline" ? t.app.unreachable : t.app.connecting)} />;
  }
  return <Space />;
}

/** The space, and all that the page remembers of it: that goes with this when the device is shut out. */
function Space() {
  const client = useClient();
  const raw = useClientState();
  const state = useMemo(() => forDisplay(raw, t.bot.unnamed), [raw]);
  useStateReactions(raw);
  const beside = useMedia(HALVES);
  const side = useMedia(SIDE);
  const three = useMedia(THREE);
  const route = useRoute();
  const [home, setHome] = useState(freshHome);
  const [memory] = useState(newMemory);
  useEffect(() => client.holdsUnsent(() => hasUnsent(memory, client.getState())), [client, memory]);
  useEffect(
    () =>
      client.subscribe(() => {
        // React holds the last field in focus until the focus leaves it, and through it all that was on screen.
        if (client.getState().space === null && document.activeElement instanceof HTMLElement) document.activeElement.blur();
      }),
    [client],
  );

  const closed = closedText(state.closed);
  const channel = route === null ? undefined : state.channels.find((c) => c.channelId === route);
  const banner = state.status !== "live" && (
    <div className="notice connection-banner fb-text-hint">
      <span role="status">{state.status === "outdated" ? t.app.outdated : (closed ?? t.app.reconnecting)}</span>
      {/* What was written and not sent lives in the page. */}
      {state.status === "outdated" && (
        <Confirm className="link fb-text-hint-strong" of="page" says={t.app.reload} does={t.confirm.reloadDoes} loses={() => hasUnsent(memory, state)} onConfirm={reloadPage} />
      )}
    </div>
  );
  const go = (channelId: ChannelId) => open(channelId, beside);

  /** Escape goes back, as far as it goes: beside the list, first to the open row, and then it closes. */
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "Escape" || e.defaultPrevented || channel === undefined) return;
    const row = beside ? e.currentTarget.querySelector<HTMLElement>(".row[aria-current]") : null;
    if (row === null || row === document.activeElement) close();
    else row.focus();
  };

  return (
    <MemoryContext value={memory}>
      <div className="app" data-width={three ? "three" : side ? "side" : beside ? "halves" : "phone"} onKeyDown={onKeyDown}>
        {(beside || channel === undefined) && (
          <div key="home" className="home" role={beside ? undefined : "main"}>
            <Home state={state} side={side} openChannel={beside && channel ? channel.channelId : null} memory={home} onMemory={setHome} onOpen={go} notice={banner} />
          </div>
        )}
        {/* The same element at every width: a device that opens or closes keeps the conversation and its text. */}
        {(beside || channel !== undefined) && (
          <main key="side" className="side">
            {channel === undefined ? (
              <EmptySide state={state} size={side ? 52 : 42} onOpen={go} />
            ) : (
              <Conversation key={channel.channelId} state={state} channelId={channel.channelId} wide={beside} onBack={close} notice={!beside && banner} />
            )}
          </main>
        )}
        {three && channel !== undefined && <Panel key="panel" state={state} channel={channel} onOpen={go} />}
      </div>
    </MemoryContext>
  );
}
