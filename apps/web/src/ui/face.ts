// What a bot's face is made of: its look, and the state its activity shows.
import type { BotId } from "@foldbots/client-contract";
import { cheeks, eyeStyles, mouths, shapes, temperaments, type FoldieLook, type FoldieState } from "@foldbots/foldies/description";
import type { BotActivity, BotColor } from "../core/gaps.ts";

/** FNV-1a, then a final mix so that every bit of the id reaches the low bits the parts are cut from. */
function hash(text: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193);
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  return (h ^ (h >>> 16)) >>> 0;
}

const looks = new Map<string, FoldieLook>();

/**
 * SEAM: contract v2 sends each bot's whole look and replaces this guess, which keeps the bot's
 * colour and picks the other parts from its id, so two bots differ and one bot never changes.
 * Computed once per bot and colour; the same object after that. The guess cuts the id's hash by
 * the package's part lists, in their order and the order of their entries: reordering, adding to
 * or removing from any of them gives every bot a different face.
 */
export function lookOf(botId: BotId, color: BotColor): FoldieLook {
  const key = `${botId} ${color}`;
  let look = looks.get(key);
  if (look === undefined) looks.set(key, (look = guessLook(botId, color)));
  return look;
}

function guessLook(botId: BotId, color: BotColor): FoldieLook {
  let n = hash(botId);
  const pick = <T>(parts: readonly T[]): T => {
    const part = parts[n % parts.length] as T;
    n = Math.floor(n / parts.length);
    return part;
  };
  return {
    version: 1,
    paint: color,
    shape: pick(shapes),
    eyes: pick(eyeStyles),
    mouth: pick(mouths),
    cheek: pick(cheeks),
    temperament: pick(temperaments),
  };
}

/** The face each activity shows. The package's `thinking` and `writing` have no activity here, so no face shows them. */
export const faceOf: Record<BotActivity, FoldieState> = {
  idle: "idle",
  working: "working",
  awaitingApproval: "awaitingApproval",
  asking: "asking",
  done: "done",
  paused: "paused",
  error: "error",
  rateLimited: "rateLimited",
};
