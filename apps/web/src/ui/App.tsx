// The shell: phone shows home or one conversation; desktop shows the list, the conversation, and
// the bot's panel side by side. The open conversation lives in the URL hash (#/c/<channel id>).
import { useCallback, useMemo, useSyncExternalStore } from "react";
import { ChannelId } from "@foldbots/client-contract";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { ChannelPanel } from "./BotPanel.tsx";
import { useClientState } from "./client-context.ts";
import { Conversation } from "./Conversation.tsx";
import { Home } from "./Home.tsx";
import { useStateReactions } from "./reactions.ts";
import { forDisplay } from "./text.tsx";
import { closedText } from "./words.ts";

/** Matches the desktop layout: list 358, conversation 760, panel 322 (tokens: size.desktop*). */
const WIDE = "(min-width: 1100px)";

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
  return () => window.removeEventListener("hashchange", notify);
};

function useRoute(): ChannelId | null {
  const hash = useSyncExternalStore(subscribeHash, () => window.location.hash);
  const match = /^#\/c\/(.+)$/.exec(hash);
  return match?.[1] ? ChannelId(decodeURIComponent(match[1])) : null;
}

const go = (channelId: ChannelId | null) => {
  window.location.hash = channelId === null ? "/" : `/c/${encodeURIComponent(channelId)}`;
};

/** On a desktop with no conversation chosen: the first request that waits for the owner, else the newest message. */
const defaultChannel = (state: ClientState): ChannelId | null => state.requests[0]?.channelId ?? state.recent[0] ?? null;

function Splash({ text, reload = false }: { text: string; reload?: boolean }) {
  return (
    <main className="splash">
      <div>
        <p className="fb-text-status support" role="status">
          {text}
        </p>
        {reload && <Reload />}
      </div>
    </main>
  );
}

const Reload = () => (
  <button type="button" className="banner-button fb-text-support" onClick={() => window.location.reload()}>
    {t.app.reload}
  </button>
);

/** An installation that does not say where its service is. */
export const NoAddress = () => <Splash text={t.app.noAddress} />;

export function App() {
  const raw = useClientState();
  const state = useMemo(() => forDisplay(raw, t.bot.unnamed), [raw]);
  useStateReactions(raw);
  const wide = useMedia(WIDE);
  const route = useRoute();

  const closed = closedText(state.closed);
  if (state.space === null) {
    if (state.status === "outdated") return <Splash text={t.app.outdated} reload />;
    return <Splash text={closed ?? (state.status === "offline" ? t.app.unreachable : t.app.connecting)} />;
  }

  const banner = state.status !== "live" && (
    <div className="connection-banner fb-text-support">
      <span role="status">{state.status === "outdated" ? t.app.outdated : (closed ?? t.app.reconnecting)}</span>
      {state.status === "outdated" && <Reload />}
    </div>
  );
  const known = route !== null && state.channels.some((c) => c.channelId === route) ? route : null;

  if (!wide) {
    return (
      <div className="phone">
        {banner}
        {known === null ? (
          <main className="phone-screen">
            <Home state={state} wide={false} openChannel={null} onOpen={go} />
          </main>
        ) : (
          <main className="phone-screen">
            <Conversation key={known} state={state} channelId={known} wide={false} onBack={() => go(null)} />
          </main>
        )}
      </div>
    );
  }

  const open = known ?? defaultChannel(state);
  const channel = state.channels.find((c) => c.channelId === open);
  return (
    <div className="desktop">
      {banner}
      <div className="desktop-list">
        <Home state={state} wide openChannel={open} onOpen={go} />
      </div>
      <main className="desktop-conversation">
        {open !== null && <Conversation key={open} state={state} channelId={open} wide onBack={() => go(null)} />}
      </main>
      {channel && <ChannelPanel state={state} channel={channel} />}
    </div>
  );
}
