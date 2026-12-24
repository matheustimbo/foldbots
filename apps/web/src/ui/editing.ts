// The page that edits a bot, as the shell keeps it: what it opens on, what is said when it is left, and what came of
// what the owner asked for there, in the menu of a row or in a conversation.
import { useEffect, useRef } from "react";
import type { BotId, ChannelId } from "@foldbots/client-contract";
import { hasBotEdit, hasEditPage, isInAir, mayEdit, mayMove } from "../core/edit-bot.ts";
import { botById, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { channelOfBot } from "./channels.ts";
import { useClient } from "./client-context.ts";
import { notDone } from "./making.ts";
import { HOME, goTo, goUp, isEditing, routeNow, talkOf, type EditRoute, type Route } from "./route.ts";
import { isolate } from "./text.tsx";
import { useToast } from "./toast.ts";

/** Where an address about a bot leads, with the bot as it is and what the service does. */
export function allowedEdit(state: ClientState, asked: EditRoute): Route {
  const bot = botById(state, asked.botId);
  if (bot === undefined || !hasEditPage(state, bot)) return talkOf(asked.back);
  // What is being saved stays as it was asked for.
  const isSaving = isInAir(state.savings.get(asked.botId));
  const opens = asked.at === "editFace" ? mayEdit(state, bot) : asked.at === "editFolder" ? mayMove(state, bot) : true;
  return isSaving || !opens ? { ...asked, at: "editBot" } : asked;
}

const editsNow = (botId: BotId): boolean => {
  const now = routeNow();
  return isEditing(now) && now.botId === botId;
};

/** The row of a conversation in the home, where the focus goes back to. */
export const homeRow = (channelId: ChannelId | undefined): HTMLElement | null =>
  [...document.querySelectorAll<HTMLElement>(".home [data-channel]")].find((row) => row.dataset.channel === channelId) ?? null;

export function useEditingPage(state: ClientState, asked: Route, route: Route) {
  const client = useClient();
  const say = useToast();
  const words = t.editBot;
  const { savings, pauses, botRemovals } = state;
  const botId = isEditing(route) ? route.botId : null;
  const isOpen = state.edit?.botId === botId;
  const isSaved = botId !== null && savings.get(botId)?.status === "saved";
  useEffect(() => {
    if (botId === null) return;
    return () => {
      if (client.leaveEdit()) say(t.editBot.notSaved);
      const row = homeRow(channelOfBot(client.getState(), botId)?.channelId);
      requestAnimationFrame(() => {
        if (document.activeElement === document.body && routeNow().at === "home") row?.focus({ preventScroll: true });
      });
    };
  }, [client, botId, say]);
  useEffect(() => {
    if (botId !== null && !isOpen && !isSaved) client.openEdit(botId);
  }, [client, botId, isOpen, isSaved]);

  useEffect(() => {
    for (const [id, saving] of savings) {
      const isHere = editsNow(id);
      const name = isolate(botById(state, id)?.name ?? t.bot.unnamed);
      if (saving.status === "saved") {
        /** What was set aside while the bot works is still on the page. */
        const isLeft = client.getState().edit?.botId === id;
        say(isLeft ? words.savedRest : saving.command.folder === undefined ? words.saved : words.startsOver(name));
        client.heardSaving(id);
        if (isHere && !isLeft) goUp();
      } else if (saving.status === "failed" && !isHere) {
        say(saving.refusal === "neverKnown" ? words.away.neverKnown(name) : words.away.notSaved(name, notDone(saving.refusal)));
        client.heardSaving(id);
      }
    }
  }, [client, say, words, savings, state]);
  useEffect(() => {
    for (const [id, asked] of pauses) {
      if (asked.status !== "done" && asked.status !== "failed") continue;
      const name = isolate(botById(state, id)?.name ?? t.bot.unnamed);
      if (asked.status === "failed") say(words.nothingChanged(notDone(asked.refusal)));
      // That page has a row for it.
      else if (routeNow().at !== "notMine") say(asked.paused ? words.paused(name) : words.resumed(name));
      client.heardPause(id);
    }
  }, [client, say, words, pauses, state]);
  useEffect(() => {
    for (const [id, removal] of botRemovals) {
      const isHere = editsNow(id);
      if (botById(state, id) === undefined) {
        const name = state.removedBots?.find((bot) => bot.botId === id)?.name ?? t.bot.unnamed;
        say(words.remove.done(isolate(name)));
        client.heardRemoval(id);
        if (isHere) goTo(HOME, true);
      } else if (removal.status === "failed" && !isHere) {
        say(words.away.notRemoved(isolate(botById(state, id)?.name ?? t.bot.unnamed), notDone(removal.refusal)));
        client.heardRemoval(id);
      }
    }
  }, [client, say, words, botRemovals, state]);

  /** The bot that this page is of, as it was last seen, and whether the owner had changes to it. */
  const seen = useRef<{ readonly botId: BotId; readonly name: string; readonly isChanged: boolean } | null>(null);
  useEffect(() => {
    const was = seen.current;
    const bot = isEditing(asked) ? botById(state, asked.botId) : undefined;
    seen.current = bot === undefined ? null : { botId: bot.botId, name: bot.name, isChanged: hasBotEdit(state) };
    // Another device removed it. What this one asked is told above.
    if (was === null || bot !== undefined || !isEditing(asked) || asked.botId !== was.botId || botRemovals.has(was.botId)) return;
    const name = isolate(was.name);
    say(was.isChanged ? words.away.left(name) : words.remove.done(name));
  }, [say, words, asked, botRemovals, state]);

  // The bot is gone, or was never the owner's to edit: the address says where the page is, or going back would lead to it again.
  /** The browser asks before it loads the page again, or closes it: the changes live in the page. */
  const holds = hasBotEdit(state);
  useEffect(() => {
    if (!holds) return;
    const ask = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", ask);
    return () => window.removeEventListener("beforeunload", ask);
  }, [holds]);

  const isElsewhere = isEditing(asked) && !isEditing(route);
  useEffect(() => {
    const now = routeNow();
    if (isElsewhere && isEditing(now)) goTo(talkOf(now.back), true);
  }, [isElsewhere]);
}
