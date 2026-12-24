// The bot the owner is making: what they filled in, what still misses, and the command it becomes. Pure.
import {
  FolderPath,
  NewFolderName,
  decodeActs,
  decodeFolderChoice,
  decodeLook,
  decodePublishes,
  decodeStrength,
  isBlank,
  type Acts,
  type BotId,
  type ChannelId,
  type BotSettings,
  type Look,
  type MakeBot,
  type Publishes,
  type Strength,
} from "@foldbots/client-contract";
import { cheeks, eyeStyles, mouths, paints, shapes, temperaments } from "@foldbots/foldies/description";
import { codePoints, offers, type ClientState } from "./model.ts";

/** The longest name and function, and the most bots and conversations: the contract's bounds. */
export const NAME_MAX = 40;
export const JOB_MAX = 24;
export const BOTS_MAX = 50;
export const CONVERSATIONS_MAX = 100;
const FOLDER_NAME_MAX = 64;
/** A longer name stays out of the app's sentences about a bot that is being made. */
const SPOKEN_MAX = 18;

/** `guided`: one question at a time, for the first bot of all. */
export type MakePage = "guided" | "quick";
/** The questions of the guided page, in order. */
export const STEPS = ["look", "name", "job", "folder", "rest"] as const;
export type Step = (typeof STEPS)[number];
export type Answerable = Exclude<Step, "rest">;

/** Where the bot works: in a folder named after its function, in one the owner named, or in one that exists. */
export type FolderPick = { readonly kind: "fresh" } | { readonly kind: "make"; readonly path: FolderPath } | { readonly kind: "use"; readonly path: FolderPath; /** It is a project with git. */ readonly git: boolean };

export interface Work {
  readonly strength: Strength;
  readonly acts: Acts;
  readonly publishes: Publishes;
}

export interface BotDraft extends Work {
  readonly page: MakePage;
  readonly look: Look;
  readonly name: string;
  readonly job: string;
  /** Null: one that exists, not chosen yet. */
  readonly folder: FolderPick | null;
  /** The questions of the guided page that were answered, and the one that is open. */
  readonly answered: readonly Answerable[];
  readonly at: Step;
  /** The owner changed something since the page opened. */
  readonly touched: boolean;
  /** The bot it is to work like, until the service says how that one works. */
  readonly follows: BotId | null;
}

export const FIRST_LOOK: Look = { shape: "sheet", color: "mint", eyes: "oval", mouth: "smile", cheek: "plain", temperament: "curious" };
const FIRST_WORK: Work = { strength: "strongest", acts: "directly", publishes: "asksToSend" };

const pick = <T>(of: readonly [T, ...T[]], random: () => number): T => of[Math.floor(random() * of.length)] ?? of[0];
/** How often a face drawn at random has nothing extra. */
const PLAIN = 0.55;

/** Another face for the same character. */
export const drawnLook = ({ temperament }: Look, random: () => number): Look => ({
  shape: pick(shapes, random),
  color: pick(paints, random),
  eyes: pick(eyeStyles, random),
  mouth: pick(mouths, random),
  cheek: random() < PLAIN ? "plain" : pick(cheeks, random),
  temperament,
});

const firstLookOfAll = (random: () => number): Look => ({ ...drawnLook({ ...FIRST_LOOK, temperament: pick(temperaments, random) }, random), cheek: "plain" });

/** The page for the next bot. Only the service knows that there never was one. */
export const pageFor = ({ hadBots }: ClientState): MakePage => (hadBots === false ? "guided" : "quick");

/** `last`: the bot made last, which the quick page starts from. */
export const newDraft = (page: MakePage, random: () => number, last: BotId | null = null): BotDraft => ({
  page,
  look: page === "guided" ? FIRST_LOOK : firstLookOfAll(random),
  name: "",
  job: "",
  folder: { kind: "fresh" },
  ...FIRST_WORK,
  answered: [],
  at: "look",
  touched: false,
  follows: page === "quick" ? last : null,
});

/** The bot made last whose way of working the service can tell. */
export const lastMade = ({ bots }: ClientState): BotId | null => bots.findLast((b) => b.madeInFile !== true)?.botId ?? null;

/** How a bot works, as the next one starts. */
export const workOf = ({ strength, acts, publishes }: BotSettings): Work => ({ strength, acts, publishes });

/** Whether the owner can make a bot here at all. */
export const canMakeBots = (state: ClientState): boolean => offers(state, "makeBots") && state.spaces.length > 0;

/** Which bound leaves no room for one more bot. The service refuses without saying which. */
export function fullOf({ bots, channels }: ClientState): "bots" | "conversations" | null {
  if (bots.length >= BOTS_MAX) return "bots";
  return channels.length >= CONVERSATIONS_MAX ? "conversations" : null;
}

/** The draft with only what this service takes: it may offer less than when the owner began. */
export function takenBy(state: ClientState, draft: BotDraft): BotDraft {
  const folder = draft.folder?.kind === "fresh" || offers(state, "existingFolders") ? draft.folder : ({ kind: "fresh" } as const);
  const acts = draft.acts === "asksFirst" && !offers(state, "asksFirst") ? FIRST_WORK.acts : draft.acts;
  const publishes = draft.publishes === "onItsOwn" && !offers(state, "publishOnItsOwn") ? FIRST_WORK.publishes : draft.publishes;
  return folder === draft.folder && acts === draft.acts && publishes === draft.publishes ? draft : { ...draft, folder, acts, publishes };
}

/** A name or a function as it is sent: one line, with no space around it. */
export const tidy = (text: string): string => text.toWellFormed().replace(/\s+/gu, " ").trim();

/** Something was written. */
export const isGiven = (text: string): boolean => !isBlank(tidy(text));

/** Two names an owner would take for the same: the case, the accents and the spaces do not tell them apart. */
export const sameName = (a: string, b: string): boolean => plain(a) === plain(b);
/** The service's own rule, in `crates/central/src/names.rs`. The marks of other scripts are vowels and tones, and stay. */
const plain = (text: string): string =>
  text
    .toWellFormed()
    .normalize("NFD")
    .toLowerCase()
    .normalize("NFD") // the small letter of `İ` brings an accent of its own
    .replace(/[\u0300-\u036f]/g, "")
    .split(/\p{White_Space}+/u)
    .filter((word) => word !== "")
    .join(" ");

/**
 * The bot that a command made, for when the service does not say so: it came to offer less, or it no longer knows the
 * command and finds the name taken. No two bots share a name, and one that also does and looks the same is that one.
 */
export function madeBy({ bots, channels }: ClientState, { name, job, look }: MakeBot): { readonly botId: BotId; readonly channelId: ChannelId } | null {
  const bot = bots.find((b) => b.name === name && b.job === job && sameLook(b.look, look));
  const channel = bot === undefined ? undefined : channels.find((c) => c.name === null && c.botIds.includes(bot.botId));
  return bot === undefined || channel === undefined ? null : { botId: bot.botId, channelId: channel.channelId };
}
export const sameLook = (a: Look, b: Look): boolean => a.shape === b.shape && a.color === b.color && a.eyes === b.eyes && a.mouth === b.mouth && a.cheek === b.cheek && a.temperament === b.temperament;

/** The bot's name in the app's sentences, or null for one that is missing or too long for them. */
export const spokenInDraft = ({ name }: BotDraft): string | null => (!isGiven(name) || codePoints(tidy(name)) > SPOKEN_MAX ? null : tidy(name));

export type Wrong =
  | { readonly field: "name"; readonly why: "missing" }
  | { readonly field: "name"; readonly why: "taken"; readonly by: "bot" | "channel" | "space" | null; readonly name: string }
  | { readonly field: "job"; readonly why: "missing" }
  | { readonly field: "folder"; readonly why: "missing" };

/** Who already has the name. */
export function nameHolder({ bots, channels, spaces }: ClientState, name: string): { readonly by: "bot" | "channel" | "space"; readonly name: string } | null {
  const bot = bots.find((b) => sameName(b.name, name));
  if (bot !== undefined) return { by: "bot", name: bot.name };
  const channel = channels.find((c) => c.name !== null && sameName(c.name, name));
  if (channel !== undefined) return { by: "channel", name: channel.name ?? "" };
  const space = spaces.find((s) => sameName(s.name, name));
  return space === undefined ? null : { by: "space", name: space.name };
}

/** What stops the draft, as far as this client can tell, in the order of the fields. */
export function wrongWith(state: ClientState, { name, job, folder }: BotDraft): readonly Wrong[] {
  const holder = nameHolder(state, name);
  return [
    ...(!isGiven(name) ? [{ field: "name", why: "missing" } as const] : holder === null ? [] : [{ field: "name", why: "taken", ...holder } as const]),
    ...(!isGiven(job) ? [{ field: "job", why: "missing" } as const] : []),
    ...(folder === null ? [{ field: "folder", why: "missing" } as const] : []),
  ];
}

/** The fields with nothing in them yet, in order. */
export const emptyFields = (draft: BotDraft): readonly Wrong["field"][] => [
  ...(!isGiven(draft.name) ? (["name"] as const) : []),
  ...(!isGiven(draft.job) ? (["job"] as const) : []),
  ...(draft.folder === null ? (["folder"] as const) : []),
];

// The guided page

/** The first question with no answer after the ones that were given. */
const nextStep = (answered: readonly Answerable[]): Step => STEPS.find((s) => s === "rest" || !answered.includes(s)) ?? "rest";

/** The questions still to come after the one that is open. */
export const stepsLeft = ({ answered, at }: BotDraft): readonly Answerable[] => STEPS.filter((s): s is Answerable => s !== "rest" && s !== at && !answered.includes(s));

/** The open question is answered: the page goes to the first one that is not. */
export function goOn(draft: BotDraft): BotDraft {
  const { at } = draft;
  if (at === "rest") return draft;
  const answered = STEPS.filter((s): s is Answerable => s !== "rest" && (s === at || draft.answered.includes(s)));
  return { ...draft, answered, at: nextStep(answered), touched: true };
}

/** The owner opens a question they answered. */
export const reopen = (draft: BotDraft, at: Answerable): BotDraft => ({ ...draft, at });

// The folder

/** The name of the folder made for a bot: its function in small letters, with no accents, and hyphens between the words. */
export function freshFolderName(job: string): string {
  const name = plain(job).replace(/[^a-z0-9]+/g, "-").slice(0, FOLDER_NAME_MAX).replace(/^-|-$/g, "");
  return name === "" ? "bot" : name;
}

/** The folder where the bots get theirs, in the owner's home. */
export const BOTS_FOLDER = "FoldBots";

/** The name it is expected to get beside those there. The computer has the last word, and the answer says it. */
export function expectedFolderName(job: string, there: readonly string[]): string {
  const name = freshFolderName(job);
  const taken = new Set(there.map((n) => n.toLowerCase()));
  let free = name;
  for (let n = 2; taken.has(free); n++) free = `${name}-${n}`;
  return free;
}

// The command

/** The command that makes the bot, or null while something misses. `role`: what it is for, in a sentence the owner saw. */
export function makeCommand(state: ClientState, draft: BotDraft, role: string | null): MakeBot | null {
  const { folder, look, strength, acts, publishes } = takenBy(state, draft);
  const [space] = state.spaces;
  if (space === undefined || !canMakeBots(state) || folder === null || emptyFields(draft).length > 0) return null;
  return {
    type: "makeBot",
    spaceId: space.spaceId,
    name: tidy(draft.name),
    job: tidy(draft.job),
    look,
    folder: folder.kind === "fresh" ? { kind: "fresh", name: NewFolderName(freshFolderName(draft.job)) } : { kind: folder.kind, path: folder.path },
    acts,
    publishes,
    strength,
    ...(role === null ? {} : { role }),
  };
}

// What stays in the browser

/** A bot that was asked for and has no answer yet: the same text goes again, under the same id. */
export interface Asked {
  readonly text: string;
}
export interface KeptDraft {
  readonly draft: BotDraft | null;
  readonly asked: Asked | null;
}

const KEPT_VERSION = 1;

export const encodeKept = ({ draft, asked }: KeptDraft): string | null => (draft === null && asked === null ? null : JSON.stringify({ version: KEPT_VERSION, draft, asked }));

/** What the browser kept, or nothing when this version of the app cannot read it. */
export function decodeKept(text: string | null): KeptDraft {
  const none = { draft: null, asked: null };
  if (text === null) return none;
  try {
    const kept = JSON.parse(text) as { version?: unknown; draft?: unknown; asked?: { text?: unknown } | null };
    if (kept.version !== KEPT_VERSION) return none;
    return { draft: kept.draft == null ? null : decodeDraft(kept.draft as Record<string, unknown>), asked: typeof kept.asked?.text === "string" ? { text: kept.asked.text } : null };
  } catch {
    return none;
  }
}

function decodeDraft(o: Record<string, unknown>): BotDraft {
  const text = (value: unknown, max: number): string => {
    if (typeof value !== "string") throw new TypeError("not a text");
    return Array.from(value).slice(0, max).join("");
  };
  const answered = Array.isArray(o.answered) ? o.answered : [];
  return {
    page: o.page === "guided" ? "guided" : "quick",
    look: decodeLook(o.look),
    name: text(o.name, NAME_MAX),
    job: text(o.job, JOB_MAX),
    folder: decodePick(o.folder),
    strength: decodeStrength(o.strength),
    acts: decodeActs(o.acts),
    publishes: decodePublishes(o.publishes),
    answered: STEPS.filter((s): s is Answerable => s !== "rest" && answered.includes(s)),
    at: STEPS.find((s) => s === o.at) ?? "look",
    touched: o.touched === true,
    follows: null,
  };
}

function decodePick(value: unknown): FolderPick | null {
  if (value === null) return null;
  const pick = value as { kind?: unknown; git?: unknown };
  if (pick.kind === "fresh") return { kind: "fresh" };
  const choice = decodeFolderChoice(value);
  if (choice.kind === "use") return { kind: "use", path: choice.path, git: pick.git === true };
  if (choice.kind === "make") return { kind: "make", path: choice.path };
  throw new TypeError("not a folder");
}
