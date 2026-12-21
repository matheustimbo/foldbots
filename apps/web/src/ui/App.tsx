// The shell: phone shows home or one conversation; desktop shows the list, the conversation, and
// the bot's panel side by side. The open conversation lives in the URL hash (#/c/<channel id>).
import { useCallback, useMemo, useSyncExternalStore } from "react";
import { ChannelId } from "@foldbots/client-contract";
import { botById, pendingAuthorizations, type ClientState } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { BotPanel } from "./BotPanel.tsx";
import { useClientState } from "./client-context.ts";
import { Conversation } from "./Conversation.tsx";
import { Home } from "./Home.tsx";
import { useStateReactions } from "./reactions.ts";
import { forDisplay } from "./text.tsx";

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

/** On a desktop with no conversation chosen: the first bot that waits for the owner, else the latest. */
function defaultChannel(state: ClientState): ChannelId | null {
  const waiting = pendingAuthorizations(state)[0];
  const channel = waiting ? state.channels.find((c) => c.botId === waiting.pending.botId) : state.channels[0];
  return channel?.channelId ?? null;
}

export function App() {
  const raw = useClientState();
  const state = useMemo(() => forDisplay(raw, t.bot.unnamed), [raw]);
  useStateReactions(raw);
  const wide = useMedia(WIDE);
  const route = useRoute();

  if (state.space === null) {
    return (
      <main className="splash">
        <p className="fb-text-status support" role="status">
          {state.status === "offline" ? t.app.unreachable : t.app.connecting}
        </p>
      </main>
    );
  }

  const banner = state.status !== "live" && (
    <p className="connection-banner fb-text-support" role="status">
      {t.app.reconnecting}
    </p>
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
  const bot = channel && botById(state, channel.botId);
  return (
    <div className="desktop">
      {banner}
      <div className="desktop-list">
        <Home state={state} wide openChannel={open} onOpen={go} />
      </div>
      <main className="desktop-conversation">
        {open !== null && <Conversation key={open} state={state} channelId={open} wide onBack={() => go(null)} />}
      </main>
      {bot && <BotPanel state={state} bot={bot} />}
    </div>
  );
}
