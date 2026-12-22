// The app's words for what the contract leaves open: a value this build does not know has its own
// sentence, and never borrows another's.
import type { AwayNotice, BotActivity, ClientId, CloseReason, Message, RequestAnswer, RequestSummary } from "@foldbots/client-contract";
import type { EndedRequest, Refusal } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { displayName } from "./text.tsx";

export const activityText = (activity: BotActivity): string => (typeof activity === "string" ? t.activity[activity] : t.unknownActivity);

export const refusalText = (refusal: Refusal): string => (typeof refusal === "string" ? t.refusal[refusal] : t.unknownRefusal);

/** Why the service keeps closing the connection, when the owner can do something about it. */
export const closedText = (reason: CloseReason | null): string | null => (reason === "originRefused" || reason === "tooManyConnections" ? t.app[reason] : null);

/** What a message that stopped before its end says under it. */
export const failedText = ({ failure }: Message): string => (typeof failure === "string" ? `${t.conversation.failed} ${t.conversation.failedWhy[failure]}` : t.conversation.failed);

/** What a request asks for. A service older than version 3 says no kind, and its own heading is all there is. */
export function headingOf({ kind, title }: RequestSummary): string {
  if (kind === undefined) return displayName(title);
  return typeof kind === "string" ? t.request.heading[kind] : t.request.unknownHeading;
}

const answerText = (answer: RequestAnswer): string => (typeof answer === "string" ? t.ended.here[answer] : t.ended.unknownAnswer);

/** How a request ended, and where the answer came from. */
export function endedText({ resolution }: Pick<EndedRequest, "resolution">, me: ClientId | null): string {
  if (resolution === null) return t.ended.missed;
  switch (resolution.by) {
    case "client":
      return resolution.clientId === me ? answerText(resolution.answer) : t.ended.elsewhere(answerText(resolution.answer));
    case "engine":
      return t.ended.outside(answerText(resolution.answer));
    case "expired":
      return t.ended.expired;
    case "withdrawn":
      return t.ended.withdrawn;
    case "taskCancelled":
      return t.ended.taskCancelled;
    case "$unknown":
      return t.ended.unknown;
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
