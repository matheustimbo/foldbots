// What a bot's face is made of: the look the contract sends, and the state its activity shows.
import type { BotActivity, Look } from "@foldbots/client-contract";
import { upgradeLook, type FoldieLook, type FoldieState } from "@foldbots/foldies/description";

type KnownActivity = Extract<BotActivity, string>;

/** The face of each activity. An activity added to the contract does not compile until it has one. */
const faces: Record<KnownActivity, FoldieState> = {
  idle: "idle",
  thinking: "thinking",
  working: "working",
  writing: "writing",
  awaitingApproval: "awaitingApproval",
  asking: "asking",
  done: "done",
  paused: "paused",
  error: "error",
  rateLimited: "rateLimited",
};

/** An activity this build cannot name is still an activity: the bot works, it is never idle. */
export const faceOf = (activity: BotActivity): FoldieState => (typeof activity === "string" ? faces[activity] : "working");

const known = <T extends string>(part: T | { readonly raw: string }, plain: T): T => (typeof part === "string" ? part : plain);

const looks = new WeakMap<Look, FoldieLook>();

/**
 * A look as the package draws it. The contract still sends the parts of the first set of faces; the
 * package's own table says what each is now. A part this build does not know shows as the plainest one it
 * has, the same for every bot, and never one picked for the bot. The same object for the same look.
 */
export function lookOf(look: Look): FoldieLook {
  let drawn = looks.get(look);
  if (drawn === undefined) {
    drawn = upgradeLook({
      shape: known(look.shape, "sprout"),
      paint: colorOf(look),
      eyes: known(look.eyes, "seed"),
      mouth: known(look.mouth, "none"),
      cheek: known(look.cheek, "plain"),
      temperament: known(look.temperament, "calm"),
    });
    looks.set(look, drawn);
  }
  return drawn;
}

/** The bot's colour, on its face, its name, and its requests. */
export const colorOf = (look: Look): FoldieLook["paint"] => known(look.color, "sand");

const mouthless = new WeakMap<Look, FoldieLook>();

/** The same bot among the lines of a channel, small and without its mouth. */
export function smallLookOf(look: Look): FoldieLook {
  let drawn = mouthless.get(look);
  if (drawn === undefined) mouthless.set(look, (drawn = { ...lookOf(look), mouth: "none" }));
  return drawn;
}
