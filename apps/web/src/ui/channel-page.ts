// What the app does around the pages of a channel: they open on what the channel is, say what was lost when the owner
// leaves, and give way once the service did what was asked.
import type { ChannelId } from "@foldbots/client-contract";
import { useEffect, useRef } from "react";
import { canMakeChannels, editable } from "../core/channels.ts";
import type { ChannelAct, ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { calledChannel, whyNotDone } from "./channels.ts";
import { useClient } from "./client-context.ts";
import type { Memory } from "./memory.ts";
import { HOME, goTo, goToAbove, routeNow, type Route } from "./route.ts";
import { useToast } from "./toast.ts";

/** The channel whose page this is. Null: of a new one. Undefined: another page. */
const pageOf = (route: Route): ChannelId | null | undefined => (route.at === "newChannel" ? null : route.at === "editChannel" ? route.channelId : undefined);

/** What the owner hears of an act that failed when its page is no longer there to say it. */
function failedAway(act: Extract<ChannelAct, { status: "failed" }>): string {
  const { away } = t.channelPage;
  const [called, why] = [calledChannel(act.name), whyNotDone(act)];
  switch (act.command.type) {
    case "makeChannel":
      return away.notMade(called, why);
    case "editChannel":
      return away.notSaved(called, why);
    case "removeChannel":
      return away.notRemoved(called, why);
  }
}

export function useChannelPages(state: ClientState, route: Route, memory: Memory): void {
  const client = useClient();
  const say = useToast();
  const page = pageOf(route);
  useEffect(() => {
    if (page === undefined) return;
    client.openChannel(page);
    return () => {
      if (client.leaveChannel(page)) say(t.channelPage.lost);
    };
  }, [client, page, say]);

  const { channelActs, channels } = state;
  useEffect(() => {
    for (const [of, act] of client.getState().channelActs) {
      /** The address is of its page. With a service that has no such page any more, another is on screen. */
      const here = pageOf(routeNow()) === of;
      const now = client.getState();
      const isThere = (id: ChannelId) => now.channels.some((c) => c.channelId === id);
      if (act.status === "sending") continue;
      if (act.status === "failed") {
        if (here && page === of) continue; // the page says it
        if (here && of !== null && !isThere(of) && canMakeChannels(now)) continue; // it was removed: told below
        client.endChannelAct(of);
        say(failedAway(act));
        if (here) goToAbove();
        continue;
      }
      const { channelId } = act;
      if (act.command.type === "makeChannel") {
        // One that is not here waits for the state that is on its way. If that has it not either, it was removed meanwhile.
        if (here && !isThere(channelId) && now.owed.state) continue;
        client.endChannelAct(of);
        if (!here) continue;
        if (isThere(channelId)) goTo({ at: "talk", channelId }, true); // back goes to the list, and not to a page for one more
        else {
          say(t.channelPage.removed(calledChannel(act.name)));
          goTo(HOME, true);
        }
      } else if (act.command.type === "editChannel") {
        client.endChannelAct(of);
        say(t.channelPage.saved);
        if (here) goToAbove();
      } else {
        client.endChannelAct(of);
        memory.drafts.delete(channelId);
        say(t.channelPage.removed(calledChannel(act.name)));
        const route = routeNow();
        if ("channelId" in route && route.channelId === channelId) goTo(HOME, true);
      }
    }
  }, [client, page, say, memory, channelActs, channels]);

  /** The channel that this page is of, as it was last seen. */
  const seen = useRef<{ readonly channelId: ChannelId; readonly name: string } | null>(null);
  useEffect(() => {
    const now = routeNow();
    if (now.at !== "editChannel") {
      seen.current = null;
      return;
    }
    const channel = editable(state, now.channelId);
    if (channel !== undefined) {
      seen.current = { channelId: channel.channelId, name: channel.name ?? "" };
      return;
    }
    // Another device removed it. What this one asked is told above.
    const was = seen.current;
    if (was === null || was.channelId !== now.channelId || !canMakeChannels(state)) return;
    const act = channelActs.get(was.channelId);
    if (act !== undefined && act.status !== "failed") return;
    seen.current = null;
    client.endChannelAct(was.channelId);
    memory.drafts.delete(was.channelId);
    say(t.channelPage.removed(calledChannel(was.name)));
    goTo(HOME, true);
  }, [client, state, route, channelActs, memory, say]);
}
