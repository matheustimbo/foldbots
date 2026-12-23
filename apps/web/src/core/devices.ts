// The owner's devices: how the screens order them, and what the app notes of one before it leaves. No I/O here.
import type { ClientId, Device, DeviceLinkCode, Reply } from "@foldbots/client-contract";

// The kind

export type DeviceKind = "phone" | "tablet" | "notebook" | "computer" | "tv";

const KINDS: readonly (readonly [kind: DeviceKind, said: RegExp])[] = [
  ["phone", /\b(?:celular|cel|telefone|smartphone|phone|iphone|android)\b/],
  ["tablet", /\b(?:tablet|ipad|tab)\b/],
  ["notebook", /\b(?:notebook|laptop|macbook|chromebook)\b/],
  ["computer", /\b(?:computador|pc|desktop|monitor|imac|mac|windows|linux)\b/],
  ["tv", /\b(?:tv|televisao|televisor)\b/],
];

/** The contract does not say what a device is, so its name does: the first word that says it. Null when none does. */
export function deviceKind(name: string): DeviceKind | null {
  const plain = name.normalize("NFD").replace(/\p{Mn}/gu, "").toLowerCase();
  let found: { readonly kind: DeviceKind; readonly at: number } | null = null;
  for (const [kind, said] of KINDS) {
    const at = plain.search(said);
    if (at >= 0 && (found === null || at < found.at)) found = { kind, at };
  }
  return found?.kind ?? null;
}

// The orders

const milliseconds = (at: string): number => Date.parse(at) || 0;

/** This device first, and then the one seen last. */
export const byLastUse = (devices: readonly Device[], me: ClientId | null): readonly Device[] =>
  [...devices].sort((a, b) => Number(b.clientId === me) - Number(a.clientId === me) || milliseconds(b.lastSeenAt) - milliseconds(a.lastSeenAt));

export interface Placed {
  readonly device: Device;
  /** How many stand above it, up to the first of its branch. */
  readonly depth: number;
  /** At each level above it, from the first: whether another device comes further down on the same line. */
  readonly more: readonly boolean[];
}

/**
 * Each device under the one that let it in, the one added first first. One whose author is not among them, or was
 * removed (`authorOf`), starts a branch. `all`: the whole list, when `devices` is a part of it. Devices under each
 * other, which no service sends, are all here, and each once.
 */
export function byAuthor(devices: readonly Device[], removed: readonly RemovedDevice[], all: readonly Device[] = devices): readonly Placed[] {
  const sorted = [...devices].sort((a, b) => milliseconds(a.addedAt) - milliseconds(b.addedAt));
  const authors = new Map(devices.map((d) => [d.clientId, authorOf(d, all, removed)]));
  const isUnder = (device: Device, above: ClientId) => {
    const author = authors.get(device.clientId);
    return author !== "removed" && author?.clientId === above;
  };
  const placed = new Set<ClientId>();
  const rows: Placed[] = [];
  const place = (device: Device, depth: number, more: readonly boolean[]) => {
    placed.add(device.clientId);
    rows.push({ device, depth, more });
    const under = sorted.filter((d) => isUnder(d, device.clientId) && !placed.has(d.clientId));
    under.forEach((d, i) => {
      if (!placed.has(d.clientId)) place(d, depth + 1, [...more, i < under.length - 1]);
    });
  };
  for (const device of sorted) if (!devices.some((d) => isUnder(device, d.clientId))) place(device, 0, []);
  for (const device of sorted) if (!placed.has(device.clientId)) place(device, 0, []);
  return rows;
}

/** Who let `device` in, as far as this app can say. The one place that says it, for every screen. */
export type Author = Device | "removed" | null;

/**
 * `addedBy` says where a device stands, and not who let it in: once its author left it stands under the author's own.
 * That it moved up is what the service says in `authorRemoved`. Of a device it does not say that of, as one older than
 * version 5 never does, it is known from what this browser noted as it removed the author. Null: nothing says who it was.
 */
export function authorOf(device: Device, devices: readonly Device[], removed: readonly RemovedDevice[]): Author {
  const left = ({ clientId }: RemovedDevice) => !devices.some((d) => d.clientId === clientId);
  if (device.authorRemoved ?? removed.some((r) => r.letIn.includes(device.clientId) && left(r))) return "removed";
  return devices.find((d) => d.clientId === device.addedBy) ?? null;
}

/** The devices that came in by `clientId`, and not those that only stand under it since their own author left. */
export const letInBy = (devices: readonly Device[], clientId: ClientId, removed: readonly RemovedDevice[]): readonly Device[] =>
  devices.filter((d) => d.addedBy === clientId && authorOf(d, devices, removed) !== "removed");

// A removal

/** What the app notes of a device before it removes it: the service moves those it let in to another author at once. */
export interface RemovedDevice {
  readonly clientId: ClientId;
  readonly name: string;
  /** Who had come in by it, this device too. */
  readonly letIn: readonly ClientId[];
  /** The owner looked at them. The note stays while one of them is in of which only it says that its author was removed. */
  readonly looked: boolean;
}

/** The notes as text that this browser kept. What is not one, as a page of another version may have left, is none. */
export function readRemoved(kept: string | null): readonly RemovedDevice[] {
  const notes: unknown = kept === null ? [] : JSON.parse(kept);
  if (!Array.isArray(notes)) return [];
  const isText = (value: unknown) => typeof value === "string";
  return (notes as unknown[]).filter((note): note is RemovedDevice => {
    if (typeof note !== "object" || note === null) return false;
    const { clientId, name, letIn, looked } = note as Record<string, unknown>;
    return isText(clientId) && isText(name) && Array.isArray(letIn) && letIn.every(isText) && typeof looked === "boolean";
  });
}

/** What the owner has left to look at after a removal. */
export interface Aftermath {
  /** The names of those that left, in order. */
  readonly gone: readonly string[];
  /** Who came in by them and is still in, with the name of the one that let each in. */
  readonly left: readonly { readonly device: Device; readonly by: string }[];
}

/** Null when nobody but `me` is left to look at. A device that is still in has not left, whatever was noted of it. */
export function aftermath(devices: readonly Device[], removed: readonly RemovedDevice[], me: ClientId | null): Aftermath | null {
  const gone = removed.filter((r) => !r.looked && !devices.some((d) => d.clientId === r.clientId));
  const left = gone.flatMap(({ name, letIn }) => letIn.flatMap((id) => devices.find((d) => d.clientId === id && id !== me) ?? []).map((device) => ({ device, by: name })));
  return left.length === 0 ? null : { gone: gone.map((r) => r.name), left };
}

/**
 * The notes once `devices` is the list: of those still in as they were, and of those that left while the owner has some
 * of who they let in to look at, or while one of these is in and the service does not say that its author left.
 */
export function keptNotes(devices: readonly Device[], removed: readonly RemovedDevice[], me: ClientId | null): readonly RemovedDevice[] {
  const isIn = (id: ClientId) => devices.some((d) => d.clientId === id);
  const isUntold = (id: ClientId) => devices.some((d) => d.clientId === id && d.authorRemoved === undefined);
  const looking = aftermath(devices, removed, me) !== null;
  return removed.flatMap((note) => {
    if (isIn(note.clientId)) return [note];
    const now = { ...note, letIn: note.letIn.filter(isIn), looked: note.looked || !looking };
    return now.letIn.some(isUntold) || !now.looked ? [now] : [];
  });
}

// A link for another device

/** The names a computer has for itself, which no other device can open. */
const OWN_NAMES = /^(?:localhost|.+\.localhost|127(?:\.\d+){3}|\[::1\])$/;
export const isOwnName = (host: string): boolean => OWN_NAMES.test(host);

/**
 * Where another device opens the link. `address`: what the service names, or null, and then it is `origin`, by which
 * this client reaches the service. `hereOnly`: that is a name of the computer alone.
 */
export function linkAt(address: string | null, origin: string, code: DeviceLinkCode): { readonly url: string; readonly hereOnly: boolean } {
  const url = new URL(`${address ?? origin}/pair`);
  return { url: `${url.href}#${code}`, hereOnly: isOwnName(url.hostname) };
}

/** What a client does with the answer to `makeDeviceLink`. `waiting`: the owner is still where the link would stand. */
export function afterLinkAsked(reply: Reply, waiting: boolean): "show" | "endLink" | "makeAnother" | "sendAgain" | "sayWhy" | "nothing" {
  if (reply.type === "deviceLinkMade") return waiting ? "show" : "endLink";
  if (!waiting) return "nothing";
  // Taken, and no code came: the answer that had it was lost, and the service has none to tell again.
  if (reply.type === "commandAccepted") return "makeAnother";
  return reply.type === "commandRejected" && reply.reason === "busy" ? "sendAgain" : "sayWhy";
}
