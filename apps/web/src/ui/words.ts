// The app's words for what the contract leaves open: a value this build does not know has its own
// sentence, and never borrows another's.
import type { AwayNotice, Bot, BotActivity, ClientId, CloseReason, Message, RequestReply, RequestSummary } from "@foldbots/client-contract";
import { isWithoutFolder } from "../core/edit-bot.ts";
import type { EndedRequest, Refusal } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { inFull } from "./text.tsx";

export const activityText = (activity: BotActivity): string => (typeof activity === "string" ? t.activity[activity] : t.unknownActivity);

/** What a bot does now, at the top of its own page. */
export const situationText = (bot: Bot): string => (isWithoutFolder(bot) ? t.noFolder.situation : activityText(bot.activity));

export const refusalText = (refusal: Refusal): string => (typeof refusal === "string" ? t.refusal[refusal] : t.unknownRefusal);

/** Why a message was not sent. */
export const notSentText = (refusal: Refusal): string => t.conversation.notSent(refusal === "spaceFull" ? t.conversation.noRoom : refusalText(refusal));

/** Why the service keeps closing the connection, when the owner can do something about it. */
export const closedText = (reason: CloseReason | null): string | null => (reason === "tooManyConnections" ? t.app[reason] : null);

/** Why a removal, or a link, did not happen. */
export const whyNot = (refusal: Refusal | "noAnswer"): string => (refusal === "noAnswer" ? t.devices.noAnswer : refusalText(refusal));

/** What a message that stopped before its end says under it. */
export const failedText = ({ failure }: Message): string => (typeof failure === "string" ? `${t.conversation.failed} ${t.conversation.failedWhy[failure]}` : t.conversation.failed);

/**
 * A request's question, when only its summary is known. The app words an approval; a bot words what
 * it wants to know. A service older than version 3 says no kind: its own heading is in English, so
 * the general words stand for it, as for a kind this build does not know.
 */
export function questionOf({ kind, summary }: RequestSummary): string {
  if (kind === "questions") return inFull(summary);
  return typeof kind === "string" ? t.request.heading[kind] : t.request.unknownHeading;
}

/** The owner's answer in their own balloon. Null when this build has no words for it. */
export function replyText(reply: RequestReply): string | null {
  switch (reply.answer) {
    case "reply":
      return reply.replies.map(({ chosen, ownWords }) => [...chosen.map(inFull), ...(ownWords === undefined ? [] : [ownWords])].join(", ")).filter((said) => said !== "").join("\n") || null;
    case "denyWithNote":
      return `${t.ended.answer.deny}\n${reply.note}`;
    case "$unknown":
      return null;
    default:
      return t.ended.answer[reply.answer];
  }
}

/** How a request ended: the head of its letter, and the answer, when the owner gave one. */
export function endedText({ resolution }: Pick<EndedRequest, "resolution">, me: ClientId | null): { head: string; answered: boolean; words: string | null } {
  if (resolution === null) return { head: t.ended.missed, answered: false, words: null };
  switch (resolution.by) {
    case "client":
    case "engine": {
      const { answer } = resolution;
      const head = resolution.by === "engine" ? t.ended.outside : resolution.clientId === me ? t.ended.here : t.ended.elsewhere;
      return { head, answered: true, words: typeof answer === "string" ? t.ended.answer[answer] : null };
    }
    case "expired":
    case "withdrawn":
    case "taskCancelled":
      return { head: t.ended[resolution.by], answered: false, words: null };
    case "$unknown":
      return { head: t.ended.unknown, answered: false, words: null };
  }
}

/** "4 mensagens, 1 falha": each kind this build knows, then the others together. */
export function awayText({ counts }: AwayNotice): string {
  let others = 0;
  const parts: string[] = [];
  for (const { kind, count } of counts) {
    if (typeof kind === "string") parts.push(t.away.counts[kind](count));
    else others += count;
  }
  if (others > 0) parts.push(t.away.others(others));
  return parts.join(", ");
}
