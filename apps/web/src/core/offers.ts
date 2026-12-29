// What a service does of a command, by its version and by the parts of version 5 to 9 that it names. The contract's own
// cases say the same (`offers` in crates/client-contract/cases.json). Pure.
import type { Command } from "@foldbots/client-contract";
import { ABILITIES_SINCE, offers, type ClientState, type KnownAbility } from "./model.ts";
import { UPDATES_SINCE } from "./update.ts";

/** What the command takes. Null: a service of version 5 does it whatever it names. */
function needs(command: Command): readonly KnownAbility[] | null {
  switch (command.type) {
    case "makeBot":
      return ["makeBots", ...ofFolder(command.folder.kind), ...ofWork(command)];
    case "editBot": {
      const { name, job, look, acts, publishes, strength, folder } = command;
      const isEdited = [name, job, look, acts, publishes, strength].some((part) => part !== undefined);
      return [...(isEdited ? (["editBots"] as const) : []), ...(folder === undefined ? [] : (["changeFolder", ...ofFolder(folder.kind)] as const)), ...ofWork(command)];
    }
    case "readFolders":
    case "readBotSettings":
      return ["makeBots"];
    case "pauseBot":
    case "resumeBot":
      return ["pauseBots"];
    case "removeBot":
    case "readRemovedBots":
      return ["removeBots"];
    case "makeChannel":
    case "editChannel":
    case "removeChannel":
      return ["channels"];
    case "makeSpace":
    case "renameSpace":
    case "removeSpace":
      return ["spaces"];
    case "postMessage":
      return command.attachments.length > 0 ? ["attachments"] : null;
    default:
      return null;
  }
}
const ofFolder = (kind: string): readonly KnownAbility[] => (kind === "use" ? ["existingFolders"] : []);
const ofWork = ({ acts, publishes }: { readonly acts?: unknown; readonly publishes?: unknown }): readonly KnownAbility[] => [...(acts === "asksFirst" ? (["asksFirst"] as const) : []), ...(publishes === "onItsOwn" ? (["publishOnItsOwn"] as const) : [])];

const since5: ReadonlySet<Command["type"]> = new Set(["noticeBots", "readFolderNotices", "readRemovedBotNotices"]);
/** Those of an update are of version 6. All but the last take a service that updates: a notice outlives its updater. */
const ofUpdates: ReadonlySet<Command["type"]> = new Set(["lookForUpdate", "startUpdate", "leaveUpdate", "dismissUpdateNotice"]);

/** The first contract version that knows a task. */
export const TASKS_SINCE = 7;
const ofTasks: ReadonlySet<Command["type"]> = new Set(["readTasks", "readTask", "cancelTask"]);

/** The first contract version that knows a routine. */
export const ROUTINES_SINCE = 8;
const ofRoutines: ReadonlySet<Command["type"]> = new Set(["readRoutines", "readRoutineRuns", "createRoutine", "changeRoutine", "pauseRoutine", "resumeRoutine", "runRoutine", "removeRoutine", "dismissRoutineNotice"]);

/** The first contract version whose messages have files. */
export const FILES_SINCE = 9;

/** Whether the service does what the command asks. One of an older version ends the connection over a command that it cannot read. */
export function takes(state: ClientState, command: Command): boolean {
  const abilities = needs(command);
  if (abilities !== null) return abilities.every((ability) => offers(state, ability));
  if (ofUpdates.has(command.type)) return (state.serviceVersion ?? 0) >= UPDATES_SINCE && (command.type === "dismissUpdateNotice" || state.abilities.has("updates"));
  if (ofTasks.has(command.type)) return (state.serviceVersion ?? 0) >= TASKS_SINCE && state.abilities.has("tasks");
  if (ofRoutines.has(command.type)) return (state.serviceVersion ?? 0) >= ROUTINES_SINCE && state.abilities.has("routines");
  if (command.type === "readMessageFiles") return (state.serviceVersion ?? 0) >= FILES_SINCE;
  const isOf5 = since5.has(command.type) || (command.type === "postMessage" && command.to !== undefined);
  return !isOf5 || (state.serviceVersion ?? 0) >= ABILITIES_SINCE;
}
