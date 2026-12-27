// What the pages that make a bot say of what they were told, and of what stopped them.
import type { FolderProblem } from "@foldbots/client-contract";
import type { Saving } from "../core/edit-bot.ts";
import { nameHolder, sameName, type BotDraft, type MakePage, type Wrong } from "../core/bots.ts";
import { namesIn } from "../core/folders.ts";
import { offers, type ClientState, type FolderKey, type Making, type Refusal } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { displayName, isolate } from "./text.tsx";
import { refusalText, whyNot } from "./words.ts";

/** One of the ideas for what a bot does, when the owner took it or wrote the same. */
export const ideaOf = (job: string) => t.newBot.job.ideas.find((idea) => sameName(idea.name, job));

/** A path between the app's own marks, as a label reads it. */
export const spokenPath = (path: FolderKey): string => namesIn(path).map(displayName).join(", ");

const taken = (by: "bot" | "channel" | "space" | null, name: string): string => (by === null ? t.refusal.nameTaken : t.newBot.wrong.taken[by](isolate(displayName(name))));

/** What the form says under a field that stops the owner. `first`: the page of the first bot. */
export function wrongText(wrong: Wrong, page: MakePage): string {
  const words = page === "guided" ? "first" : "quick";
  switch (wrong.field) {
    case "name":
      return wrong.why === "taken" ? taken(wrong.by, wrong.name) : t.newBot.wrong.name[words];
    case "job":
      return t.newBot.wrong.job[words];
    case "folder":
      return t.newBot.wrong.folder;
  }
}

/** Why a folder does not serve. `bot`: who works there, when this client knows them. */
export function folderText(why: FolderProblem | undefined, bot: string | null): string {
  if (typeof why !== "string") return t.refusal.folderRefused;
  return why === "takenByBot" && bot !== null ? t.folders.takenBy(isolate(bot)) : t.folders.wrong[why];
}

export type Failed = { readonly field: "name" | "folder"; readonly says: string } | { readonly field: null; readonly says: string; readonly what: string };

/** What the service's refusal of a bot says, and by which field. */
export function failedText(state: ClientState, making: Extract<Making, { status: "failed" }>, draft: BotDraft): Failed {
  const { refusal, folderProblem, botId } = making;
  const { failed } = t.newBot;
  const words = draft.page === "guided" ? "first" : "quick";
  const holder = state.bots.find((bot) => bot.botId === botId)?.name ?? null;
  const kept = words === "first" ? failed.kept.first : failed.keptToo;
  switch (refusal) {
    case "nameTaken": {
      const known = holder === null ? nameHolder(state, making.command.name) : ({ by: "bot", name: holder } as const);
      return { field: "name", says: taken(known?.by ?? null, known?.name ?? "") };
    }
    case "folderRefused":
      return { field: "folder", says: offers(state, "existingFolders") ? folderText(folderProblem, holder) : failed.onlyFolder };
    case "computerUnreachable":
      return { field: null, says: failed.noContact[words], what: `${failed.kept[words]} ${failed.isItOn[words]}` };
    case "computerFull":
      return { field: null, says: refusalText(refusal), what: offers(state, "removeBots") ? `${kept} ${failed.full}` : kept };
    case "tooMany":
      return { field: null, says: failed.noRoom, what: offers(state, "removeBots") ? `${kept} ${failed.noRoomDo}` : kept };
    case "notOffered":
      return { field: null, says: failed.notOffered, what: kept };
    case "notFound":
      return { field: null, says: failed.noSpace, what: kept };
    default:
      return { field: null, says: refusalText(refusal), what: kept };
  }
}

/** Why something was not done to a bot. A computer that did not answer is the same to the owner as a service that did not. */
export const notDone = (refusal: Refusal | "noAnswer"): string => whyNot(refusal === "computerUnreachable" ? "noAnswer" : refusal);

/** What the service's refusal of the changes says, and by which field. */
export function failedEditText(state: ClientState, { refusal, folderProblem, botId, command }: Extract<Saving, { status: "failed" }>): Failed {
  const holder = state.bots.find((bot) => bot.botId === botId)?.name ?? null;
  const { failed, isItOn } = t.editBot;
  switch (refusal) {
    case "nameTaken": {
      const known = holder === null ? nameHolder({ ...state, bots: state.bots.filter((bot) => bot.botId !== command.botId) }, command.name ?? "") : ({ by: "bot", name: holder } as const);
      return { field: "name", says: taken(known?.by ?? null, known?.name ?? "") };
    }
    case "folderRefused":
      return { field: "folder", says: folderText(folderProblem, holder) };
    case "noticesFull":
      return { field: null, says: t.editBot.noticesFull, what: failed };
    case "neverKnown":
      return { field: null, says: t.editBot.neverKnown, what: t.editBot.checkFirst };
    case "computerUnreachable":
    case "noAnswer":
      return { field: null, says: notDone(refusal), what: `${failed} ${isItOn}` };
    default:
      return { field: null, says: refusalText(refusal), what: failed };
  }
}
