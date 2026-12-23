// A bot that the owner changes: what they changed, what of it waits while the bot works, and the command it becomes.
// What they did not touch is not held here, so that it follows what the service says. Pure.
import type { Bot, BotId, BotSettings, CommandId, EditBot, FolderPath, Look, RemovedBot } from "@foldbots/client-contract";
import { isGiven, nameHolder, sameLook, tidy, workOf, type FolderPick, type Work, type Wrong } from "./bots.ts";
import { botById, offers, type ClientState, type Refusal, type Refused } from "./model.ts";
import { takes } from "./offers.ts";

/** A folder that the owner chose for a bot there is. */
export type NewPlace = Exclude<FolderPick, { readonly kind: "fresh" }>;

export interface Changes extends Partial<Work> {
  readonly look?: Look;
  readonly name?: string;
  readonly job?: string;
  readonly folder?: NewPlace;
}

export interface BotEdit {
  readonly botId: BotId;
  readonly changes: Changes;
}

/** How a bot works, as the service said it last. */
export interface SettingsRead {
  readonly settings: BotSettings | null;
  /** It may be another by now. */
  readonly stale: boolean;
  /** Why the last read failed. */
  readonly refusal: Refusal | null;
}

/** What became of the last changes the owner saved. `unsure`: the connection ended before the answer, and what the service says of the bot next tells. */
export type Saving = { readonly commandId: CommandId; readonly command: EditBot } & (
  | { readonly status: "sending" | "unsure" | "saved" }
  | (Omit<Refused, "refusal"> & { readonly status: "failed"; readonly refusal: Refusal | "noAnswer" })
);

/** A pause or its end, as the owner asked for it. `done` until the page said so. */
export type Pausing = { readonly paused: boolean } & ({ readonly status: "sending" | "unsure" | "done" } | { readonly status: "failed"; readonly refusal: Refusal | "noAnswer" });

/** Its activity is one that keeps its folder, its strength and how it acts from changing. One that this build cannot name is still an activity. */
export const isAtWork = ({ activity }: Pick<Bot, "activity">): boolean => typeof activity !== "string" || ["thinking", "working", "writing", "awaitingApproval", "asking"].includes(activity);

/** Its folder was deleted, moved or given another name on the computer: it works again there or in another. */
export const isWithoutFolder = ({ trouble }: Pick<Bot, "trouble">): boolean => trouble === "folderGone";

const isOwners = (bot: Bot): boolean => bot.madeInFile !== true;
export const mayEdit = (state: ClientState, bot: Bot): boolean => isOwners(bot) && offers(state, "editBots");
export const mayMove = (state: ClientState, bot: Bot): boolean => isOwners(bot) && offers(state, "changeFolder");
export const mayRemove = (state: ClientState, bot: Bot): boolean => isOwners(bot) && offers(state, "removeBots");
/** One written in a file on the computer too. */
export const mayPause = (state: ClientState): boolean => offers(state, "pauseBots");
/** There is something to do on the page that edits it. */
export const hasEditPage = (state: ClientState, bot: Bot): boolean => mayEdit(state, bot) || mayMove(state, bot) || mayRemove(state, bot);

/** There is something to do from the bot's row, other than to open its conversation. */
export const hasRowMenu = (state: ClientState, bot: Bot): boolean => mayPause(state) || hasEditPage(state, bot);

const settingsOf = (state: ClientState, botId: BotId): BotSettings | null => state.settings.get(botId)?.settings ?? null;

/** What the owner changed that is not already so. */
export function changesOf(state: ClientState, { botId, changes }: BotEdit): Changes {
  const bot = botById(state, botId);
  if (bot === undefined) return {};
  const { look, name, job, folder, strength, acts, publishes } = changes;
  const now = settingsOf(state, botId);
  return {
    ...(look === undefined || sameLook(look, bot.look) ? {} : { look }),
    ...(name === undefined || tidy(name) === bot.name ? {} : { name }),
    ...(job === undefined || tidy(job) === (bot.job ?? "") ? {} : { job }),
    ...(folder === undefined || folder.path === now?.folder ? {} : { folder }),
    ...(strength === undefined || strength === now?.strength ? {} : { strength }),
    ...(acts === undefined || acts === now?.acts ? {} : { acts }),
    ...(publishes === undefined || publishes === now?.publishes ? {} : { publishes }),
  };
}

export const isChanged = (changes: Changes): boolean => Object.keys(changes).length > 0;

/** What the pages show of the bot: as the owner changed it, or as it is. Null work or folder: not known yet. */
export interface Edited {
  readonly bot: Bot;
  readonly look: Look;
  readonly name: string;
  readonly job: string;
  readonly folder: FolderPath | null;
  readonly work: Work | null;
}

export function editedOf(state: ClientState, { botId, changes }: BotEdit): Edited | null {
  const bot = botById(state, botId);
  if (bot === undefined) return null;
  const now = settingsOf(state, botId);
  const { strength, acts, publishes } = changes;
  return {
    bot,
    look: changes.look ?? bot.look,
    name: changes.name ?? bot.name,
    job: changes.job ?? bot.job ?? "",
    folder: changes.folder?.path ?? now?.folder ?? null,
    work: now && { ...workOf(now), ...(strength === undefined ? {} : { strength }), ...(acts === undefined ? {} : { acts }), ...(publishes === undefined ? {} : { publishes }) },
  };
}

/** The part that waits for the bot to stop, or null when all of it can be saved now. */
export function waitsIn(bot: Bot, { folder, strength, acts }: Changes): "folder" | "strength" | "acts" | null {
  if (!isAtWork(bot)) return null;
  if (folder !== undefined) return "folder";
  return strength !== undefined ? "strength" : acts !== undefined ? "acts" : null;
}

/** What stops the changes, as far as this client can tell. The bot's own name is free for it. */
export function wrongInEdit(state: ClientState, edit: BotEdit): readonly Wrong[] {
  const { name, job } = changesOf(state, edit);
  const holder = name === undefined ? null : nameHolder({ ...state, bots: state.bots.filter((b) => b.botId !== edit.botId) }, name);
  return [
    ...(name === undefined ? [] : !isGiven(name) ? [{ field: "name", why: "missing" } as const] : holder === null ? [] : [{ field: "name", why: "taken", ...holder } as const]),
    ...(job !== undefined && !isGiven(job) ? [{ field: "job", why: "missing" } as const] : []),
  ];
}

/** The command that saves the changes, with nothing in it that the owner left as it was. Null when there is nothing to save, or something stops it. */
export function editCommand(state: ClientState, edit: BotEdit): EditBot | null {
  const bot = botById(state, edit.botId);
  const changes = changesOf(state, edit);
  if (bot === undefined || !isChanged(changes) || wrongInEdit(state, edit).length > 0 || waitsIn(bot, changes) !== null) return null;
  const { name, job, folder, ...rest } = changes;
  return {
    type: "editBot",
    botId: edit.botId,
    ...rest,
    ...(name === undefined ? {} : { name: tidy(name) }),
    ...(job === undefined ? {} : { job: tidy(job) }),
    ...(folder === undefined ? {} : { folder: { kind: folder.kind, path: folder.path } }),
  };
}

/** The service would do it. */
export const canSave = (state: ClientState, command: EditBot): boolean => takes(state, command);

/** How the bot works once the service took the command. */
export const settingsAfter = (settings: BotSettings, { folder, strength, acts, publishes }: EditBot): BotSettings => ({
  folder: folder?.kind === "make" || folder?.kind === "use" ? folder.path : settings.folder,
  strength: strength ?? settings.strength,
  acts: acts ?? settings.acts,
  publishes: publishes ?? settings.publishes,
});

/**
 * Whether the bot is as the command asked, for when its answer was lost. Null: not known until the service says how the
 * bot works.
 */
export function isAsAsked(state: ClientState, command: EditBot): boolean | null {
  if (botById(state, command.botId) === undefined) return false;
  const { folder, ...given } = command;
  const place = folder?.kind === "make" || folder?.kind === "use" ? { folder: { ...folder, git: false } } : {};
  const { look, name, job, ...works } = changesOf(state, { botId: command.botId, changes: { ...given, ...place } });
  if (look !== undefined || name !== undefined || job !== undefined) return false;
  if (!isChanged(works)) return true;
  const read = state.settings.get(command.botId);
  return read === undefined || (read.stale && read.refusal === null) ? null : false;
}

// A bot that was removed

/** Its row and its conversation, by the conversation's id. */
export const removedIn = ({ removedBots }: ClientState, channelId: string): RemovedBot | undefined => removedBots?.find((b) => b.channelId === channelId);

// A bot that has not answered

/** This long with no sign of the bot after the owner wrote, the page says what may be wrong. A choice of the design, still to be measured. */
export const SILENT_MS = 2 * 60_000;

/**
 * Since when the bot of a conversation is silent, in ms, or null when it is not, or cannot answer now for a reason the
 * app already says. The contract has no word for it: a bot that takes long, one that read the message and had nothing
 * to say, and one whose login ended look the same.
 */
export function silentSince(state: ClientState, bot: Bot, channelId: string): number | null {
  if (!offers(state, "makeBots") || state.status !== "live" || state.computerAway) return null;
  if (bot.paused === true || bot.trouble !== undefined || bot.activity === "paused" || bot.activity === "error" || bot.activity === "rateLimited" || isAtWork(bot)) return null;
  const last = state.channels.find((c) => c.channelId === channelId)?.lastMessage;
  if (last?.author.kind !== "person" || state.requests.some((r) => r.botId === bot.botId)) return null;
  const at = Date.parse(last.sentAt);
  return Number.isNaN(at) || (state.signs.get(bot.botId) ?? -Infinity) >= at ? null : at;
}
