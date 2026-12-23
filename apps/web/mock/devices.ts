// The owner's devices in the design's own example. Days are counted back from `now`.
import { ClientId, Timestamp, type Device } from "@foldbots/client-contract";
import { THIS_CLIENT } from "./service.ts";

type When = readonly [daysAgo: number, hour: number, minute: number];
interface Example {
  readonly name: string;
  readonly by?: string;
  readonly added: When;
  /** Null: in use now. */
  readonly seen: When | null;
  readonly fresh?: true;
}

const examples = {
  pc: { name: "Computador", added: [35, 18, 20], seen: null },
  note: { name: "Notebook", by: "pc", added: [33, 14, 10], seen: null },
  cel: { name: "Celular", by: "note", added: [33, 14, 32], seen: null },
  old: { name: "Celular antigo", by: "cel", added: [29, 8, 15], seen: [18, 12, 0] },
  kitchen: { name: "Tablet da cozinha", by: "pc", added: [18, 19, 40], seen: [1, 20, 0] },
  tv: { name: "TV da sala", by: "pc", added: [16, 21, 5], seen: [2, 21, 0] },
  office: { name: "Computador do escritório", added: [14, 9, 12], seen: [0, 9, 0] },
  officeNote: { name: "Notebook do escritório", by: "office", added: [14, 9, 30], seen: [0, 8, 0] },
  officeCel: { name: "Celular do escritório", by: "officeNote", added: [13, 11, 2], seen: [1, 18, 0] },
  show: { name: "Tablet da mostra", by: "officeCel", added: [7, 16, 44], seen: [3, 17, 0] },
  spare: { name: "Celular reserva da equipe de montagem", by: "officeCel", added: [6, 10, 18], seen: [3, 17, 0] },
  monitor: { name: "Monitor da recepção", by: "officeNote", added: [4, 13, 27], seen: [0, 9, 0] },
  new: { name: "Celular novo", by: "pc", added: [0, 10, 26], seen: null, fresh: true },
  blue: { name: "Telefone azul", by: "note", added: [0, 14, 12], seen: null },
  blueNew: { name: "Telefone azul", by: "note", added: [0, 14, 12], seen: null, fresh: true },
  lent: { name: "Tablet emprestado", by: "note", added: [0, 10, 41], seen: null, fresh: true },
  bedroom: { name: "TV do quarto", by: "pc", added: [0, 11, 3], seen: null, fresh: true },
} satisfies Record<string, Example>;

const four = ["pc", "note", "cel", "kitchen"] as const;
const sets = {
  one: ["pc"],
  four,
  twelve: ["pc", "note", "cel", "old", "kitchen", "tv", "office", "officeNote", "officeCel", "show", "spare", "monitor"],
  /** Five in a row, each let in by the one before. */
  deep: ["pc", "note", "cel", "office", "officeNote", "officeCel", "show", "spare"],
  new: [...four, "new"],
  /** The one that put bots in folders of the owner's: known already, and just in. */
  blue: [...four, "blue"],
  blueNew: [...four, "blueNew"],
  threeNew: [...four, "new", "lent", "bedroom"],
} satisfies Record<string, readonly (keyof typeof examples)[]>;

export type DeviceSet = keyof typeof sets;
export const isDeviceSet = (name: string | null): name is DeviceSet => name !== null && name in sets;

/** `me`: which of them this browser is. */
export function devicesOf(set: DeviceSet, me: string, now: Date = new Date()): Device[] {
  const at = ([daysAgo, hour, minute]: When) => Timestamp(new Date(now.getFullYear(), now.getMonth(), now.getDate() - daysAgo, hour, minute).toISOString());
  const idOf = (key: string) => (key === me ? THIS_CLIENT : ClientId(`client-${key.replace(/New$/, "")}`));
  return sets[set].map((key) => {
    const { name, added, seen, by, fresh }: Example = examples[key];
    const author = set === "deep" && key === "spare" ? "show" : by;
    return {
      clientId: idOf(key),
      name,
      addedAt: at(added),
      lastSeenAt: seen === null ? Timestamp(now.toISOString()) : at(seen),
      way: "network",
      noticed: fresh !== true,
      ...(author === undefined ? {} : { addedBy: idOf(author) }),
      authorRemoved: false,
    };
  });
}
