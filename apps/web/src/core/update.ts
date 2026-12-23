// Updating FoldBots from the app: what the client holds of it, and what the owner is to be told. Pure.
import type { Bot, ClientId, CommandId, LeaveUpdate, RunningVersionId, StartUpdate, Timestamp, Update, UpdateNotice, UpdateNoticeId, UpdateNoticesRead, UpdateOffer, UpdateOfferId, UpdateProblem } from "@foldbots/client-contract";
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

/** What the owner asked for last, and what came of it. */
export type UpdateAsked = { readonly commandId: CommandId; readonly command: { readonly type: "lookForUpdate" } | StartUpdate | LeaveUpdate } & (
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
  /** The offer that this device last began to bring, until the owner sees how that ended. This browser keeps it. */
  readonly started: UpdateOfferId | null;
  /** This page loaded itself again because another version runs, and the owner was not told yet. */
  readonly arrived: boolean;
  /** The notices that wait, as they were read, the oldest first, and `updateNoticeKey` of the one shown then. */
  readonly read: { readonly asked: string; readonly notices: readonly UpdateNotice[]; /** There is no more to ask for. */ readonly over: boolean } | null;
}

export const noUpdate: HeldUpdate = { now: null, first: null, since: 0, lookedAt: null, late: false, asked: null, started: null, arrived: false, read: null };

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
    // The state has what came of a look.
    asked: held.asked?.command.type === "lookForUpdate" && held.asked.status === "accepted" ? null : held.asked,
    started: update.last?.result === "updated" ? null : held.started,
  };
}

export const withAsked = (held: HeldUpdate, commandId: CommandId, change: (asked: UpdateAsked) => UpdateAsked | null): HeldUpdate =>
  held.asked?.commandId === commandId ? { ...held, asked: change(held.asked) } : held;

/** A page of the notices that wait. One read after a notice goes behind it, or nowhere when that one is no longer the last. */
export function withNoticesRead(held: HeldUpdate, { notices }: UpdateNoticesRead, after: UpdateNoticeId | undefined): HeldUpdate {
  const { read } = held;
  if (read === null) return held;
  if (after === undefined) return { ...held, read: { ...read, notices, over: notices.length === 0 } };
  return read.notices.at(-1)?.noticeId === after ? { ...held, read: { ...read, notices: [...read.notices, ...notices], over: notices.length === 0 } } : held;
}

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
  return now.offer === undefined || now.offer.needsComputer ? ["look"] : ["look", "start"];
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

/** The update that this device began ended in another way than well, and the owner did not read how yet. */
export const hasOwnEnd = ({ now, started }: HeldUpdate): boolean =>
  now?.phase === "idle" && now.last !== undefined && started !== null && now.last.offerId === started && now.last.result !== "updated";

/** How it ended, when this build knows it. */
export function ownEnd(held: HeldUpdate): "failed" | "wentBack" | null {
  const result = hasOwnEnd(held) ? held.now?.last?.result : undefined;
  return result === "failed" || result === "wentBack" ? result : null;
}

// What version 6 of the contract does not say by itself. Each thing is read in one function here, and nowhere else.

/** When the update under way began, and the other device that began it, as far as the state tells. */
export function runOf({ update: { now }, clientId }: ClientState): { readonly at: Timestamp; readonly by: string | null } | null {
  if (now === null || !isUnderWay(now)) return null;
  const { notice, look, since } = now;
  // One left before the last look is of an older update, and this one began at the computer, which leaves none.
  const isOfThis =
    notice !== undefined &&
    notice.clientId !== clientId &&
    notice.waiting === 0 &&
    milliseconds(notice.at) <= milliseconds(since) &&
    (look === undefined || milliseconds(look.at) <= milliseconds(notice.at));
  return isOfThis ? { at: notice.at, by: notice.deviceName } : { at: since, by: null };
}

/** Why the version offered is brought at the computer. Null when it can be brought from here. */
function computerWhy({ offer, last }: Update): "historyChanged" | "failedThreeTimes" | "only" | null {
  if (offer?.needsComputer !== true) return null;
  if (last?.offerId !== offer.offerId || last.result !== "failed" || last.problem === "needsComputer") return "only";
  // There is no count of the failures. One of an offer that needs the computer since, for no reason of its own, is the third.
  return last.problem === "historyChanged" ? "historyChanged" : "failedThreeTimes";
}

/** The owner left an update here, and it ended so. One that ended by itself first has its end in `last`. */
const wasLeft = ({ asked }: HeldUpdate, { last }: Update): boolean => asked?.command.type === "leaveUpdate" && asked.status !== "failed" && last === undefined;

/** The update under way is being left from here. */
const isBeingLeft = ({ asked }: HeldUpdate, { offer }: Update): boolean =>
  asked?.command.type === "leaveUpdate" && asked.status !== "failed" && asked.command.offerId === offer?.offerId;

/** What the page of updates has to say. */
export type UpdateView =
  | { readonly is: "looking" | "current" | "neverLooked" | "left" | "leaving" | "underWay" | "done" | "wentBack" | "ended" | "historyChanged" | "failedThreeTimes" }
  /** `computer`: it is the owner's computer that did not answer, and not the place the versions come from. */
  | { readonly is: "lookFailed"; readonly computer: boolean }
  /** `lookFailed`: the offer is of before, and the last look found out nothing. */
  | { readonly is: "offer"; readonly offer: UpdateOffer; readonly lookFailed: boolean }
  | { readonly is: "preparing"; readonly step: 1 | 2 }
  | { readonly is: "changing"; readonly late: boolean }
  | { readonly is: "failed"; readonly problem: UpdateProblem | null }
  | { readonly is: "needsComputer"; readonly offer: UpdateOffer | null };

/** `goesOn`: the owner read how the last update ended, and wants to go on from it. */
export function updateView(held: HeldUpdate, goesOn: boolean): UpdateView | null {
  const { now, asked, late, arrived } = held;
  if (now === null) return null;
  const { phase, offer, last, look } = now;
  if (phase === "looking") return { is: "looking" };
  if (phase === "changing") return { is: "changing", late };
  if (phase === "fetching" || phase === "building") return isBeingLeft(held, now) ? { is: "leaving" } : { is: "preparing", step: phase === "fetching" ? 1 : 2 };
  if (phase !== "idle") return { is: "underWay" };

  if (arrived && last?.result === "updated") return { is: "done" };
  if (wasLeft(held, now)) return { is: "left" };
  if (asked?.command.type === "lookForUpdate") {
    if (asked.status === "sending") return { is: "looking" };
    if (asked.status === "failed" && asked.refusal !== "updateOpen") return { is: "lookFailed", computer: true };
  }
  const why = computerWhy(now);
  if (last !== undefined && !goesOn) {
    const seenBefore = look !== undefined && milliseconds(look.at) > milliseconds(last.at);
    const ofOffer = last.offerId === offer?.offerId;
    // After a look, how an older update ended says nothing, unless it is of the version that is still offered.
    if (last.result === "failed" && (ofOffer || !seenBefore)) {
      if (last.problem === "historyChanged") return { is: "historyChanged" };
      if (last.problem === "needsComputer") return { is: "needsComputer", offer: ofOffer ? offer : null };
      if (why !== "failedThreeTimes") return { is: "failed", problem: last.problem ?? null };
    }
    if (last.result === "wentBack" && !seenBefore) return { is: "wentBack" };
    if (typeof last.result !== "string" && !seenBefore) return { is: "ended" };
  }
  if (why === "historyChanged" || why === "failedThreeTimes") return { is: why };
  if (offer !== undefined) return why === "only" ? { is: "needsComputer", offer } : { is: "offer", offer, lookFailed: look?.failed === true };
  if (look === undefined) return { is: "neverLooked" };
  return look.failed ? { is: "lookFailed", computer: false } : { is: "current" };
}

export interface ShownNotice {
  /** The oldest that waits, and the only one that can be dismissed. */
  readonly notice: UpdateNotice;
  /** This device left it, so another one dismisses it. */
  readonly own: boolean;
  /** Those that wait behind it, the oldest first. Null until this client read them as they are now. */
  readonly behind: readonly UpdateNotice[] | null;
}

/** Changes whenever the one shown, or how many wait behind it, does. */
export const updateNoticeKey = ({ noticeId, waiting }: UpdateNotice): string => `${waiting} ${noticeId}`;

/** The notice this device shows. The device that left it shows it only while others wait behind, which another can have left. */
export function shownNotice({ update: { now, read }, clientId }: Pick<ClientState, "update" | "clientId">): ShownNotice | null {
  const notice = now?.notice;
  if (notice === undefined || (notice.clientId === clientId && notice.waiting === 0)) return null;
  const first = read?.notices[0];
  const isCurrent = read != null && first !== undefined && updateNoticeKey(first) === updateNoticeKey(notice);
  return { notice, own: notice.clientId === clientId, behind: isCurrent ? read.notices.slice(1) : null };
}

/** The next page of the notices to read, or null when there is none to ask for. One of another device says all there is to say now. */
export function noticesToRead({ update: { now, read }, clientId }: ClientState): { readonly after?: UpdateNoticeId } | null {
  const notice = now?.notice;
  if (notice === undefined || notice.waiting === 0 || notice.clientId !== clientId) return null;
  if (read?.asked !== updateNoticeKey(notice)) return {};
  const last = read.notices.at(-1);
  return read.over || last === undefined || read.notices.length > notice.waiting ? null : { after: last.noticeId };
}

/** The notice of another device that the owner is told of: the one shown, or the first behind it. Null when none is known. */
export const ofOther = ({ notice, own, behind }: ShownNotice, clientId: ClientId | null): UpdateNotice | null => (own ? (behind?.find((n) => n.clientId !== clientId) ?? null) : notice);
