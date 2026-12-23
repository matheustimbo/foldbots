// The updater of the mock: what a service of version 6 says of updates, the refusals of the contract in their order, and
// the examples of the design. Days are counted back from `now`. For tests and development only.
import {
  ClientId,
  RunningVersionId,
  Timestamp,
  UpdateNoticeId,
  UpdateOfferId,
  type Command,
  type CommandRejection,
  type EndedUpdate,
  type Reply,
  type RunningVersion,
  type Update,
  type UpdateLook,
  type UpdateNotice,
  type UpdateOffer,
  type UpdatePhase,
  type UpdateProblem,
} from "@foldbots/client-contract";

export type SeedUpdateNotice = Omit<UpdateNotice, "waiting"> & { readonly offerId: UpdateOfferId };

export interface UpdateSeed extends Omit<Update, "notice"> {
  /** Those that were not dismissed, the oldest first. */
  readonly notices?: readonly SeedUpdateNotice[];
  /** What the next look finds: a version, nothing newer, or no answer. Without it, what is offered now. */
  readonly finds?: UpdateOffer | "nothing" | "noAnswer";
  /** How the next update ends. Without it, the new version runs. */
  readonly ends?: UpdateProblem | "wentBack";
}

/** How long each part takes, in ms. Without it, nothing goes on by itself. */
export interface UpdatePace {
  readonly looking: number;
  readonly fetching: number;
  readonly building: number;
  readonly changing: number;
}

interface Surroundings {
  /** The client on the other end of every connection. */
  readonly me: { readonly clientId: ClientId; readonly name: string };
  readonly now: () => Date;
  readonly schedule: (run: () => void, ms: number) => void;
  readonly pace?: UpdatePace | undefined;
  readonly computerAway: () => boolean;
  readonly tell: (update: Update) => void;
  /** The service stops, with every connection, or takes connections again. */
  readonly stop: (stopped: boolean) => void;
}

/** Notices in a page: fewer than the contract's most, so a test reaches the second one. */
export const UPDATE_NOTICES_PAGE = 2;
const LOOK_EVERY_MS = 60_000;
/** An offer that failed this often is brought at the computer. */
const TRIES = 3;

export type UpdateCommand = Extract<Command, { type: "lookForUpdate" | "startUpdate" | "leaveUpdate" | "dismissUpdateNotice" | "readUpdateNotices" }>;

const accepted = (alreadyApplied = false): Reply => ({ type: "commandAccepted", alreadyApplied });
const rejected = (reason: CommandRejection): Reply => ({ type: "commandRejected", reason });

export class MockUpdater {
  #seed: UpdateSeed;
  readonly #around: Surroundings;
  #notices: readonly SeedUpdateNotice[];
  readonly #tries = new Map<UpdateOfferId, number>();
  #nextId = 1;
  /** Grows with each phase, so what an older one had scheduled does nothing. */
  #turn = 0;

  constructor(seed: UpdateSeed, around: Surroundings) {
    this.#seed = seed;
    this.#around = around;
    this.#notices = seed.notices ?? [];
    this.#follow();
  }

  /** As the wire has it. */
  get update(): Update {
    const { running, phase, since, look, offer, last } = this.#seed;
    const [first] = this.#notices;
    return { running, phase, since, ...(look && { look }), ...(offer && { offer }), ...(last && { last }), ...(first && { notice: this.#told(first, 0) }) };
  }

  #told({ noticeId, clientId, deviceName, at }: SeedUpdateNotice, index: number): UpdateNotice {
    return { noticeId, clientId, deviceName, at, waiting: this.#notices.length - 1 - index };
  }

  #at(): Timestamp {
    return Timestamp(this.#around.now().toISOString());
  }

  #is(change: Partial<UpdateSeed>): void {
    this.#seed = { ...this.#seed, ...change };
    this.#around.tell(this.update);
  }

  #enter(phase: UpdatePhase, change: Partial<UpdateSeed> = {}): void {
    this.#turn++;
    this.#is({ ...change, phase, since: this.#at() });
    this.#follow();
  }

  /** What the computer does next by itself, when it has a pace. */
  #follow(): void {
    const { phase } = this.#seed;
    const { pace, schedule } = this.#around;
    if (pace === undefined || typeof phase !== "string" || phase === "idle") return;
    const turn = this.#turn;
    schedule(() => {
      if (turn === this.#turn) this.next();
    }, pace[phase]);
  }

  get #underWay(): boolean {
    return !["idle", "looking"].includes(this.#seed.phase as string);
  }

  /** The answer to a command of this client, once it took effect. */
  answer(command: UpdateCommand): Reply {
    switch (command.type) {
      case "lookForUpdate": {
        const { phase, look } = this.#seed;
        if (this.#underWay) return rejected("updateOpen");
        if (phase === "looking" || (look !== undefined && this.#around.now().getTime() - Date.parse(look.at) < LOOK_EVERY_MS)) return accepted(true);
        if (this.#around.computerAway()) return rejected("computerUnreachable");
        this.#enter("looking");
        return accepted();
      }
      case "startUpdate": {
        const { offer } = this.#seed;
        if (this.#underWay) return rejected("updateOpen");
        if (offer?.offerId !== command.offerId) return rejected("offerGone");
        if (offer.needsComputer) return rejected("needsComputer");
        if (this.#around.computerAway()) return rejected("computerUnreachable");
        this.start(this.#around.me);
        return accepted();
      }
      case "leaveUpdate": {
        const { offer, phase } = this.#seed;
        if (offer?.offerId !== command.offerId) return rejected("offerGone");
        if (phase === "changing") return rejected("updateChanging");
        if (!this.#underWay) return accepted(true);
        this.leave();
        return accepted();
      }
      case "dismissUpdateNotice": {
        const [first] = this.#notices;
        if (first?.noticeId !== command.noticeId) return accepted(true);
        if (first.clientId === this.#around.me.clientId) return rejected("invalid");
        this.dismiss();
        return accepted();
      }
      case "readUpdateNotices": {
        const from = command.after === undefined ? 0 : this.#notices.findIndex((n) => n.noticeId === command.after) + 1;
        if (command.after !== undefined && from === 0) return rejected("notFound");
        const all = this.#notices.map((n, i) => this.#told(n, i));
        return { type: "updateNoticesRead", notices: all.slice(from, from + UPDATE_NOTICES_PAGE) };
      }
    }
  }

  // What happens at the computer, and on the other devices

  /** What the next look finds. */
  willFind(finds: NonNullable<UpdateSeed["finds"]>): void {
    this.#seed = { ...this.#seed, finds };
  }

  /** How the next update ends. */
  willEnd(ends: UpdateSeed["ends"]): void {
    this.#drop("ends");
    if (ends !== undefined) this.#seed = { ...this.#seed, ends };
  }

  /** A device begins the update that is offered. Null is the computer's own command, which leaves no notice. */
  start(device: { readonly clientId: ClientId; readonly name: string } | null): void {
    const { offer } = this.#seed;
    if (offer === undefined) throw new Error("mock: there is no offer to bring");
    const { offerId } = offer;
    if (device !== null && !this.#notices.some((n) => n.clientId === device.clientId && n.offerId === offerId)) {
      this.#notices = [...this.#notices, { noticeId: UpdateNoticeId(`update_notice_${this.#nextId++}`), clientId: device.clientId, deviceName: device.name, at: this.#at(), offerId }];
    }
    this.#drop("last");
    this.#enter("fetching");
  }

  /** The update is left, on this device or another. */
  leave(): void {
    this.#enter("idle");
  }

  /** The owner dismissed the notice shown, on this device or another. */
  dismiss(): void {
    this.#notices = this.#notices.slice(1);
    this.#is({});
  }

  /** Another version came out. The one that is being brought stays. */
  offer(offer: UpdateOffer): void {
    this.#is({ offer });
  }

  /** The computer goes on: the look ends, the version is fetched, then built, and the service changes to it and is back. */
  next(): void {
    const { phase, ends, finds, offer } = this.#seed;
    switch (phase) {
      case "looking": {
        const found = finds ?? offer ?? "nothing";
        const look: UpdateLook = { at: this.#at(), failed: found === "noAnswer" };
        if (found === "nothing") this.#drop("offer");
        this.#enter("idle", { look, ...(typeof found === "string" ? {} : { offer: found }) });
        return;
      }
      case "fetching":
        if (ends === "noRoom" || ends === "networkLost" || ends === "historyChanged" || ends === "needsComputer") this.fail(ends);
        else this.#enter("building");
        return;
      case "building":
        if (ends !== undefined && ends !== "wentBack") this.fail(ends);
        else this.change();
        return;
      case "changing":
        this.comeBack(ends === "wentBack" ? "wentBack" : "updated");
        return;
      default:
    }
  }

  /** It ends before the change, and nothing changed. */
  fail(problem: UpdateProblem): void {
    const { offer } = this.#seed;
    if (offer === undefined) return;
    const tries = (this.#tries.get(offer.offerId) ?? 0) + 1;
    this.#tries.set(offer.offerId, tries);
    const needsComputer = offer.needsComputer || problem === "needsComputer" || problem === "historyChanged" || tries >= TRIES;
    this.#enter("idle", { offer: { ...offer, needsComputer }, last: { offerId: offer.offerId, result: "failed", problem, at: this.#at() } });
  }

  /** The service says that it changes, and stops. */
  change(): void {
    this.#enter("changing");
    // After the event, which is on its way.
    queueMicrotask(() => queueMicrotask(() => this.#around.stop(true)));
  }

  /** The service takes connections again, in the new version or in the one before. */
  comeBack(result: "updated" | "wentBack"): void {
    const { offer } = this.#seed;
    if (offer === undefined) return;
    const last: EndedUpdate = { offerId: offer.offerId, result, at: this.#at() };
    this.#turn++;
    if (result === "updated") {
      this.#drop("offer");
      this.#drop("look");
      this.#seed = { ...this.#seed, running: { versionId: RunningVersionId(offer.offerId.replace("offer", "version")), madeAt: offer.madeAt } };
    } else this.#seed = { ...this.#seed, offer: { ...offer, needsComputer: true } };
    this.#seed = { ...this.#seed, phase: "idle", since: last.at, last };
    this.#around.stop(false);
  }

  /** Another version runs from now on, whoever brought it. */
  run(running: RunningVersion): void {
    this.#seed = { ...this.#seed, running };
  }

  #drop(what: "last" | "offer" | "look" | "ends"): void {
    this.#seed = Object.fromEntries(Object.entries(this.#seed).filter(([key]) => key !== what)) as unknown as UpdateSeed;
  }
}

// The examples

/** Another device that begins an update. */
export const ELSEWHERE = { clientId: ClientId("client-note"), name: "Notebook" };
export const PHONE = { clientId: ClientId("client-cel"), name: "Celular" };
export const TABLET = { clientId: ClientId("client-kitchen"), name: "Tablet da cozinha" };
const LONG_DEVICE = { clientId: ClientId("client-spare"), name: "Celular reserva da equipe de montagem" };

const CHANGES = ["A conversa abre no ponto em que você parou de ler.", "Os avisos de aparelho novo mostram a hora em que ele entrou.", "Um bot em pausa volta mais rápido."];
export const OFFER = UpdateOfferId("offer_28");
export const NEWER = UpdateOfferId("offer_29");
export const RUNNING = RunningVersionId("version_23");

export const updateNames = [
  "current", "neverLooked", "noAnswer", "looking", "lookSilent", "finds", "offer", "offerThree", "offerMore", "offerOneMore", "offerInternal", "offerSameDay", "offerOld",
  "fetching", "building", "changing", "changingAway", "late", "lateAway", "unknownPhase",
  "failedNoRoom", "failedNetworkLost", "failedCannotBuild", "failedInterrupted", "failedUnknown", "failedThreeTimes", "historyChanged", "wentBack", "endedUnknown", "computer",
  "otherBuilding", "otherLong", "otherChanging", "notice", "noticeLong", "noticeBehind", "noUpdater",
] as const;
export type UpdateName = (typeof updateNames)[number];
export const isUpdateName = (name: string | null): name is UpdateName => updateNames.some((n) => n === name);

/** A state of updates by its name, as of `now`. `other`: who began it, where it was another device. */
export function updateOf(name: UpdateName, now: Date, other: { readonly clientId: ClientId; readonly name: string } = ELSEWHERE): UpdateSeed {
  const ago = (ms: number) => Timestamp(new Date(now.getTime() - ms).toISOString());
  const day = (daysAgo: number, hour: number, minute = 0) => Timestamp(new Date(now.getFullYear(), now.getMonth(), now.getDate() - daysAgo, hour, minute).toISOString());
  const MINUTE = 60_000;
  const running = { versionId: RUNNING, madeAt: day(5, 9, 15) };
  const offer = (changes = 1, over: Partial<UpdateOffer> = {}): UpdateOffer => ({ offerId: OFFER, madeAt: day(0, 11, 40), changes: CHANGES.slice(0, changes), moreChanges: 0, needsComputer: false, ...over });
  const look = { at: ago(10 * MINUTE), failed: false };
  // One that ended is newer than the last look.
  const lookedLong = { at: ago(40 * MINUTE), failed: false };
  const idle = { running, phase: "idle", since: ago(20 * MINUTE) } as const;
  const looked = { ...idle, look: { at: ago(5_000), failed: false } };
  const notice = (device: { clientId: ClientId; name: string }, n = 1): SeedUpdateNotice => ({ noticeId: UpdateNoticeId(`update_notice_seed_${n}`), clientId: device.clientId, deviceName: device.name, at: ago(MINUTE), offerId: OFFER });
  const going = (phase: UpdatePhase, since = MINUTE): UpdateSeed => ({ running, phase, since: ago(since), look, offer: offer() });
  const failed = (problem: UpdateProblem, over: Partial<UpdateOffer> = {}): UpdateSeed => ({ ...idle, look: lookedLong, offer: offer(1, over), last: { offerId: OFFER, result: "failed", problem, at: ago(MINUTE) } });
  switch (name) {
    case "current":
      return looked;
    case "neverLooked":
      return { ...idle, finds: "nothing" };
    case "noAnswer":
      return { ...idle, look: { at: ago(5_000), failed: true } };
    case "looking":
      return { ...idle, phase: "looking" };
    case "lookSilent":
      return idle;
    case "finds":
      return { ...idle, look, finds: offer() };
    case "offer":
      return { ...looked, offer: offer() };
    case "offerThree":
      return { ...looked, offer: offer(3) };
    case "offerMore":
      return { ...looked, offer: offer(3, { moreChanges: 4 }) };
    case "offerOneMore":
      return { ...looked, offer: offer(3, { moreChanges: 1 }) };
    case "offerInternal":
      return { ...looked, offer: offer(0) };
    case "offerSameDay":
      return { ...looked, running: { versionId: RUNNING, madeAt: day(0, 9, 15) }, offer: offer(2) };
    case "offerOld":
      return { ...idle, look: { at: ago(5_000), failed: true }, offer: offer(2) };
    case "fetching":
      return going("fetching");
    case "building":
      return going("building");
    case "changing":
    case "changingAway":
      return going("changing");
    case "late":
    case "lateAway":
      return going("changing", 13 * MINUTE);
    case "unknownPhase":
      return going({ raw: "x-checking" });
    case "failedNoRoom":
      return failed("noRoom");
    case "failedNetworkLost":
      return failed("networkLost");
    case "failedCannotBuild":
      return failed("cannotBuild");
    case "failedInterrupted":
      return failed("interrupted");
    case "failedUnknown":
      return failed({ raw: "x-heat" });
    case "failedThreeTimes":
      return failed("cannotBuild", { needsComputer: true });
    case "historyChanged":
      return failed("historyChanged", { needsComputer: true });
    case "wentBack":
      return { ...idle, look: lookedLong, offer: offer(1, { needsComputer: true }), last: { offerId: OFFER, result: "wentBack", at: ago(MINUTE) } };
    case "endedUnknown":
      return { ...idle, look: lookedLong, last: { offerId: OFFER, result: { raw: "x-half" }, at: ago(MINUTE) } };
    case "computer":
      return { ...looked, offer: offer(1, { needsComputer: true }) };
    case "otherBuilding":
      return { ...going("building"), notices: [notice(other)] };
    case "otherLong":
      return { ...going("building"), notices: [notice(LONG_DEVICE)] };
    case "otherChanging":
      return { ...going("changing"), notices: [notice(other)] };
    case "notice":
      return { ...looked, notices: [notice(other)] };
    case "noticeLong":
      return { ...looked, notices: [notice(LONG_DEVICE)] };
    case "noticeBehind":
      return { ...looked, notices: [notice({ clientId: ClientId("client-this-browser"), name: "Este navegador" }, 1), notice(TABLET, 2)] };
    case "noUpdater":
      return { ...looked, offer: offer() };
  }
}
