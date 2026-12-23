// The folders of the computer the bots run on, as the owner goes through them. A path goes from their home, with `/`
// between its names. Pure: the lists that were read in, and what the page shows and still has to read out.
import { FolderPath, decodeFolderChoice, type BotId, type FolderState } from "@foldbots/client-contract";
import type { ClientState, FolderKey, FolderList, Refusal, Refused } from "./model.ts";

export const HOME_FOLDER: FolderKey = "";

export const namesIn = (path: FolderKey): readonly string[] => (path === "" ? [] : path.split("/"));
export const lastName = (path: FolderKey): string => namesIn(path).at(-1) ?? "";
export const above = (path: FolderKey): FolderKey => FolderPath(namesIn(path).slice(0, -1).join("/"));

/** `name` inside `path`, or null when the contract takes no such path. */
export function inside(path: FolderKey, name: string): FolderPath | null {
  return asPath(path === "" ? name : `${path}/${name}`);
}

function asPath(text: string): FolderPath | null {
  try {
    const choice = decodeFolderChoice({ kind: "use", path: text });
    return choice.kind === "use" ? choice.path : null;
  } catch {
    return null;
  }
}

/** A path the owner wrote. `~/` and `/` at its ends are theirs to write. */
export type Written = { readonly is: "path"; readonly path: FolderKey } /** The service shows nothing under a hidden name. */ | { readonly is: "hidden" | "impossible"; readonly upTo: FolderKey };

export function readWritten(text: string): Written {
  const names = text
    .toWellFormed()
    .trim()
    .replace(/^~?\/+|\/+$/g, "")
    .split("/")
    .map((name) => name.trim())
    .filter((name) => name !== "" && name !== "~");
  const hidden = names.findIndex((name) => name.startsWith("."));
  if (hidden >= 0) return { is: "hidden", upTo: asPath(names.slice(0, hidden).join("/")) ?? "" };
  if (names.length === 0) return { is: "path", path: "" };
  const path = asPath(names.join("/"));
  return path === null ? { is: "impossible", upTo: "" } : { is: "path", path };
}

export type FolderTrouble =
  /** `make`: the path a new folder of that name would have, when what holds it is there. */
  | { readonly why: "missing"; readonly name: string; readonly make: FolderPath | null }
  | { readonly why: "takenByBot"; readonly botId: BotId | null }
  | { readonly why: "notAllowed" | "othersCanWrite" | "cannotWork" }
  /** The service said no in words this build does not know, or for no reason of the folder's. */
  | { readonly why: "unknown"; readonly refusal: Refusal };

/** What the page shows for a path the owner asked for. */
export interface Place {
  /** The folder that is open: the one asked for, or the nearest one above it that can be. */
  readonly open: FolderKey;
  readonly list: FolderList | null;
  /** What a bot can do in the open one. `new`: it does not exist, and is made with the bot. Null while that is not known. */
  readonly state: FolderState | "home" | "new" | null;
  readonly git: boolean;
  readonly trouble: FolderTrouble | null;
  /** The computer gave no answer. */
  readonly noContact: boolean;
  /** What has to be read, and read again while the page is there. */
  readonly reads: readonly FolderKey[];
}

const EMPTY: FolderList = { folders: [], more: false, refused: null };

const noContact = ({ refusal }: Refused): boolean => refusal === "computerUnreachable" || refusal === "busy";

/**
 * The place of a path. The state of a folder is told by the list of the one that holds it, so both are read.
 * `named`: the folders the owner named here, which do not exist yet.
 */
export function placeOf({ folders }: Pick<ClientState, "folders">, written: Written, named: readonly FolderPath[]): Place {
  const asked = written.is === "path" ? written.path : written.upTo;
  const own = written.is === "path" ? null : ({ why: "notAllowed" } as const);
  const reads: FolderKey[] = [];
  let trouble: FolderTrouble | null = own;
  let at = asked;
  for (;;) {
    const isNew = named.some((n) => n === at);
    if (isNew) return { open: at, list: EMPTY, state: "new", git: false, trouble, noContact: false, reads };
    if (at === "") {
      reads.push("");
      const list = folders.get("") ?? null;
      return { open: "", list, state: "home", git: false, trouble, noContact: list?.refused != null && noContact(list.refused), reads };
    }
    const parent = above(at);
    const holder = folders.get(parent);
    if (!named.some((n) => n === parent)) reads.push(parent);
    if (holder?.refused != null && noContact(holder.refused)) return { open: at, list: null, state: null, git: false, trouble, noContact: true, reads };
    const entry = holder?.folders.find((f) => f.name === lastName(at));
    if (entry === undefined && !isRead(holder)) return { open: at, list: null, state: null, git: false, trouble, noContact: false, reads };
    if (entry !== undefined && entry.state !== "takenByBot" && typeof entry.state === "string") {
      reads.push(at);
      const list = folders.get(at) ?? null;
      // It was in the list, and cannot be opened: gone, or closed, since.
      if (list?.refused != null && !noContact(list.refused)) {
        trouble ??= troubleOf(list.refused, at);
        at = parent;
        continue;
      }
      return { open: at, list, state: entry.state, git: entry.git, trouble, noContact: list?.refused != null, reads };
    }
    if (entry !== undefined) trouble ??= entry.state === "takenByBot" ? { why: "takenByBot", botId: entry.botId ?? null } : { why: "unknown", refusal: "folderRefused" };
    else if (holder?.refused == null || holder.refused.folderProblem === "missing") trouble ??= { why: "missing", name: lastName(at), make: at === asked && holder?.refused == null && parent !== "" ? at : null };
    else trouble ??= troubleOf(holder.refused, parent); // whether it is there is not known
    at = parent;
  }
}

/** Every folder of the list is held, or it cannot be read. */
const isRead = (list: FolderList | undefined): boolean => list !== undefined && (!list.more || list.refused !== null);

function troubleOf({ refusal, folderProblem, botId }: Refused, path: FolderKey): FolderTrouble {
  switch (folderProblem) {
    case "missing":
      return { why: "missing", name: lastName(path), make: null };
    case "takenByBot":
      return { why: "takenByBot", botId: botId ?? null };
    case "notAllowed":
    case "othersCanWrite":
    case "cannotWork":
      return { why: folderProblem };
    default:
      return { why: "unknown", refusal };
  }
}

/** A name the owner gives a folder that is to be made inside `path`. */
export function nameFolder(path: FolderKey, name: string, there: readonly string[]): { readonly path: FolderPath } | { readonly wrong: "empty" | "hidden" | "exists" | "impossible" } {
  const clean = name.toWellFormed().trim();
  if (clean === "") return { wrong: "empty" };
  if (clean.startsWith(".")) return { wrong: "hidden" };
  if (there.some((n) => n.toLowerCase() === clean.toLowerCase())) return { wrong: "exists" };
  const made = clean.includes("/") ? null : inside(path, clean);
  return made === null ? { wrong: "impossible" } : { path: made };
}
