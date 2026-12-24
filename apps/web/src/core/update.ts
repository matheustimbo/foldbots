// Updating FoldBots from the app: what the client holds of it, and what the owner is to be told. Pure.
import type { Bot, ClientId, CommandId, LeaveUpdate, LeftUpdate, RunningVersionId, StartUpdate, Timestamp, Update, UpdateDevice, UpdateNotice, UpdateOffer, UpdateProblem, UpdateRunId } from "@foldbots/client-contract";
import type { ClientState, Refusal } from "./model.ts";

/** The first contract version that tells which version runs. */
export const UPDATES_SINCE = 6;
/** The computer looks for a newer version once in this long, at most. */
export const LOOK_AGAIN_MS = 60_000;
/** A change of version that lasts longer takes longer than it should. */
export const CHANGE_LATE_MS = 12 * 60_000;
/**
 * A start that lost its answer goes again on the next connection, as the contract has it: the service knows it by its id, and
 * starts nothing twice. After this long it does not: bots would stop when the owner no longer looks.
 */
export const START_LASTS_MS = 60_000;

/** What the owner asked for last, and what came of it. `known`: the updates that the service told of by then. */
export type UpdateAsked = { readonly commandId: CommandId; readonly command: { readonly type: "lookForUpdate" } | StartUpdate | LeaveUpdate; readonly known: readonly UpdateRunId[] } & (
  | { readonly status: "sending" | "accepted" }
  | { readonly status: "failed"; readonly refusal: Refusal }
);

export interface HeldUpdate {
  /** As the service said it last. Null when it tells none: it is older than version 6. A lost connection leaves it as it is. */
  readonly now: Update | null;
  /** The version that ran when the page read its first state: the page came with it. */
  readonly first: RunningVersionId | null;
  /** When the phase began, by the client's clock, in ms. */
  readonly since: number;
  /** When the last look ended, by the same clock. Null when nobody looked. */
  readonly lookedAt: number | null;
  /** The change of version takes longer than it should. */
  readonly late: boolean;
  readonly asked: UpdateAsked | null;
  /** The updates whose end, or that they were left, the owner saw here: of `last` and of `left`. This browser keeps them. */
  readonly seen: readonly UpdateRunId[];
  /** The update whose end the page that is open tells: a look that another device made meanwhile does not take it away. */
  readonly tells: UpdateRunId | null;
  /** This page loaded itself again because another version runs, and the owner was not told yet. */
  readonly arrived: boolean;
}

export const noUpdate: HeldUpdate = { now: null, first: null, since: 0, lookedAt: null, late: false, asked: null, seen: [], tells: null, arrived: false };

const milliseconds = (at: Timestamp): number => Date.parse(at) || 0;

/** What the service says now. `at`: when it said it, by its own clock. `clock`: when that arrived, by the client's. */
export function withUpdate(held: HeldUpdate, update: Update | undefined, at: Timestamp, clock: number): HeldUpdate {
  if (update === undefined) return { ...held, now: null, late: false };
  // The two clocks are not the same: only how long ago something was goes from one to the other.
  const here = (then: Timestamp) => clock - Math.max(0, milliseconds(at) - milliseconds(then));
  const since = here(update.since);
  return {
    ...held,
    now: update,
    first: held.first ?? update.running.versionId,
    since,
    lookedAt: update.look === undefined ? null : here(update.look.at),
    late: update.phase === "changing" && clock - since >= CHANGE_LATE_MS,
    asked: isAnswered(held.asked, update) ? null : held.asked,
  };
}

/** The updates that the service tells of: the one under way, the last that ended, and the last that was left. */
export const runsOf = (update: Update | null): readonly UpdateRunId[] => [update?.run, update?.last?.run, update?.left?.run].flatMap((run) => (run === undefined ? [] : [run.runId]));

/** An update began since the owner asked for one: that it did not begin is not to be said, whatever became of the answer. */
const hasBegun = ({ command, known }: UpdateAsked, now: Update | null): boolean => command.type === "startUpdate" && runsOf(now).some((id) => !known.includes(id));

/** The state has what came of it: of a look, and of a start that seemed to have failed. */
const isAnswered = (asked: UpdateAsked | null, now: Update): boolean =>
  asked !== null && ((asked.command.type === "lookForUpdate" && asked.status === "accepted") || (asked.status === "failed" && hasBegun(asked, now)));

/** What the owner asked for was refused. That nobody answered says nothing of a start that the state shows. */
export const withRefusal = (held: HeldUpdate, commandId: CommandId, refusal: Refusal): HeldUpdate =>
  withAsked(held, commandId, (asked) => (refusal === "computerUnreachable" && hasBegun(asked, held.now) ? null : { ...asked, status: "failed", refusal }));

export const withAsked = (held: HeldUpdate, commandId: CommandId, change: (asked: UpdateAsked) => UpdateAsked | null): HeldUpdate =>
  held.asked?.commandId === commandId ? { ...held, asked: change(held.asked) } : held;

/** Another version runs than the one this page came with. */
export const hasNewPage = ({ now, first }: HeldUpdate): boolean => now !== null && first !== null && now.running.versionId !== first;

/** The service updates from the app. Without this there is no page of it, and no way to it. */
export const canUpdate = ({ serviceVersion, abilities, update }: ClientState): boolean => (serviceVersion ?? 0) >= UPDATES_SINCE && abilities.has("updates") && update.now !== null;

export type UpdatePress = "look" | "start" | "leave";
/** What the owner can ask for now. */
export function updatePresses(state: ClientState): readonly UpdatePress[] {
  const { now } = state.update;
  if (now === null || !canUpdate(state)) return [];
  if (now.phase === "fetching" || now.phase === "building") return ["leave"];
  if (now.phase !== "idle") return [];
  return now.offer === undefined || now.offer.needsComputer !== undefined ? ["look"] : ["look", "start"];
}

/** The last thing the service said is that it was changing its version: until it is back, that is why there is no connection. */
export const isChanging = ({ update }: ClientState): boolean => update.now?.phase === "changing";

/** An update is under way, in a phase this build knows or not. */
export const isUnderWay = ({ phase }: Update): boolean => phase !== "idle" && phase !== "looking";

/** Whether the last look ended less than a minute ago: another would find the same. */
export const lookedJustNow = ({ lookedAt }: HeldUpdate, clock: number): boolean => lookedAt !== null && clock - lookedAt < LOOK_AGAIN_MS;

/** The bots that would stop in the middle now. One that does what this build does not know may be at work. */
export function atWork(bots: readonly Bot[]): { readonly working: readonly Bot[]; readonly waiting: readonly Bot[] } {
  const working: Bot[] = [];
  const waiting: Bot[] = [];
  for (const bot of bots) {
    switch (bot.activity) {
      case "awaitingApproval":
      case "asking":
        waiting.push(bot);
        break;
      case "idle":
      case "done":
      case "paused":
      case "error":
      case "rateLimited":
        break;
      default:
        working.push(bot);
    }
  }
  return { working, waiting };
}

/** What a look found is newer than this, and takes the place of it. */
const isBeforeLook = ({ look }: Update, at: Timestamp): boolean => look !== undefined && milliseconds(look.at) > milliseconds(at);

/** The last update ended in another way than well, and the owner did not see that here yet. */
const hasUnseenEnd = ({ now, seen }: HeldUpdate): boolean => now?.phase === "idle" && now.last !== undefined && now.last.result !== "updated" && !seen.includes(now.last.run.runId);
const hasOwnEnd = ({ update, clientId }: ClientState): boolean => hasUnseenEnd(update) && whoOf(update.now?.last?.run.by, clientId) === "here";

/** The page of updates has to tell how the last one ended. Of another device's, whoever looked since saw it. */
export const toTell = (state: ClientState): UpdateRunId | null => {
  const { now } = state.update;
  if (now?.last === undefined || !hasUnseenEnd(state.update)) return null;
  return hasOwnEnd(state) || !isBeforeLook(now, now.last.at) ? now.last.run.runId : null;
};

/** The owner saw how this one ended, or that it was left. */
export const withSeen = (held: HeldUpdate, runId: UpdateRunId): HeldUpdate => ({
  ...held,
  seen: [...held.seen.filter((id) => id !== runId && (id === held.now?.last?.run.runId || id === held.now?.left?.run.runId)), runId],
});

/** How it ended, when this build knows it. */
export function ownEnd(state: ClientState): "failed" | "wentBack" | null {
  const result = hasOwnEnd(state) ? state.update.now?.last?.result : undefined;
  return result === "failed" || result === "wentBack" ? result : null;
}

/** Who began an update, or left it: this device, somebody at the computer, or another device by its name. */
export type Who = "here" | "computer" | { readonly device: string };
export const whoOf = (by: UpdateDevice | undefined, clientId: ClientId | null): Who => (by === undefined ? "computer" : by.clientId === clientId ? "here" : { device: by.deviceName });

/** The update under way is being left, or this device just asked for it. */
const isBeingLeft = ({ asked }: HeldUpdate, { phase, run }: Update): boolean =>
  phase === "leaving" || (asked?.command.type === "leaveUpdate" && asked.status !== "failed" && asked.command.runId === run?.runId);

/** What the page of updates has to say. */
export type UpdateView =
  | { readonly is: "looking" | "current" | "neverLooked" | "leaving" | "underWay" | "done" | "wentBack" | "ended" | "historyChanged" | "failedThreeTimes" }
  /** `computer`: it is the owner's computer that did not answer, and not the place the versions come from. */
  | { readonly is: "lookFailed"; readonly computer: boolean }
  /** `lookFailed`: the offer is of before, and the last look found out nothing. */
  | { readonly is: "offer"; readonly offer: UpdateOffer; readonly lookFailed: boolean }
  | { readonly is: "left"; readonly left: LeftUpdate }
  | { readonly is: "preparing"; readonly step: 1 | 2 }
  | { readonly is: "changing"; readonly late: boolean }
  | { readonly is: "failed"; readonly problem: UpdateProblem | null }
  | { readonly is: "needsComputer"; readonly offer: UpdateOffer | null };

/** `goesOn`: the owner read how the last update ended, and wants to go on from it. */
export function updateView(held: HeldUpdate, goesOn: boolean): UpdateView | null {
  const { now, asked, late, arrived, tells, seen } = held;
  if (now === null) return null;
  const { phase, offer, last, left, look } = now;
  if (phase === "looking") return { is: "looking" };
  if (phase === "changing") return { is: "changing", late };
  if (phase === "leaving" || phase === "fetching" || phase === "building") return isBeingLeft(held, now) ? { is: "leaving" } : { is: "preparing", step: phase === "fetching" ? 1 : 2 };
  if (phase !== "idle") return { is: "underWay" };

  if (arrived && last?.result === "updated") return { is: "done" };
  const asksLook = asked?.command.type === "lookForUpdate";
  if (asksLook && asked.status === "sending") return { is: "looking" };
  if (left !== undefined && !seen.includes(left.run.runId) && !isBeforeLook(now, left.at)) return { is: "left", left };
  if (asksLook && asked.status === "failed" && asked.refusal !== "updateOpen") return { is: "lookFailed", computer: true };

  const why = offer?.needsComputer;
  if (last !== undefined && !goesOn) {
    const seenBefore = tells !== last.run.runId && isBeforeLook(now, last.at);
    const ofOffer = last.offerId === offer?.offerId;
    // After a look, how an older update ended says nothing, unless it is of the version that is still offered.
    if (last.result === "failed" && (ofOffer || !seenBefore)) {
      if (last.problem === "historyChanged") return { is: "historyChanged" };
      if (last.problem === "needsComputer") return { is: "needsComputer", offer: ofOffer ? offer : null };
      if (why !== "failedThreeTimes" && why !== "historyChanged") return { is: "failed", problem: last.problem ?? null };
    }
    if (last.result === "wentBack" && !seenBefore) return { is: "wentBack" };
    if (typeof last.result !== "string" && !seenBefore) return { is: "ended" };
  }
  if (why === "historyChanged" || why === "failedThreeTimes") return { is: why };
  // Of a reason that this build does not know, only that it is brought at the computer.
  if (offer !== undefined) return why === undefined ? { is: "offer", offer, lookFailed: look?.failed === true } : { is: "needsComputer", offer };
  if (look === undefined) return { is: "neverLooked" };
  return look.failed ? { is: "lookFailed", computer: false } : { is: "current" };
}

/** Those that another device left. The device that left one is never shown it. */
const ofOthers = ({ now }: HeldUpdate, clientId: ClientId | null): readonly UpdateNotice[] => now?.notices.filter((n) => n.clientId !== clientId) ?? [];

/** The notice this device shows, and the only one that it can dismiss. */
export const shownNotice = (held: HeldUpdate, clientId: ClientId | null): UpdateNotice | null => ofOthers(held, clientId)[0] ?? null;

/** How many are known to come here after the one shown. Its own `waiting` can count some of this device, which never come. */
export const noticesBehind = (held: HeldUpdate, clientId: ClientId | null): number => Math.max(0, ofOthers(held, clientId).length - 1);
