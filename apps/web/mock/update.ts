// The updater of the mock: what a service of version 6 says of updates, the refusals of the contract in their order, and
// the examples of the design. Days are counted back from `now`. For tests and development only.
import {
  ClientId,
  RunningVersionId,
  Timestamp,
  UpdateNoticeId,
  UpdateOfferId,
  UpdateRunId,
  type Command,
  type CommandRejection,
  type EndedUpdate,
  type Reply,
  type NeedsComputer,
  type RunningVersion,
  type Update,
  type UpdateDevice,
  type UpdateLook,
  type UpdateNotice,
  type UpdateOffer,
  type UpdatePhase,
  type UpdateProblem,
  type UpdateRun,
} from "@foldbots/client-contract";

export type SeedUpdateNotice = Omit<UpdateNotice, "waiting"> & { readonly offerId: UpdateOfferId };

export interface UpdateSeed extends Omit<Update, "notices"> {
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
  readonly leaving: number;
  readonly changing: number;
}

interface MockDevice {
  readonly clientId: ClientId;
  readonly name: string;
}
/** As the contract names it. Null is somebody at the computer. */
const by = (device: MockDevice | null): { readonly by?: UpdateDevice } => (device === null ? {} : { by: { clientId: device.clientId, deviceName: device.name } });

interface Surroundings {
  /** The client on the other end of every connection. */
  readonly me: MockDevice;
  readonly now: () => Date;
  readonly schedule: (run: () => void, ms: number) => void;
  readonly pace?: UpdatePace | undefined;
  readonly computerAway: () => boolean;
  readonly tell: (update: Update) => void;
  /** The service stops, with every connection, or takes connections again. */
  readonly stop: (stopped: boolean) => void;
}

const LOOK_EVERY_MS = 60_000;
/** An offer that failed this often is brought at the computer. */
const TRIES = 3;

export type UpdateCommand = Extract<Command, { type: "lookForUpdate" | "startUpdate" | "leaveUpdate" | "dismissUpdateNotice" }>;

const accepted = (alreadyApplied = false): Reply => ({ type: "commandAccepted", alreadyApplied });
const rejected = (reason: CommandRejection): Reply => ({ type: "commandRejected", reason });

export class MockUpdater {
  #seed: UpdateSeed;
  readonly #around: Surroundings;
  #notices: readonly SeedUpdateNotice[];
  readonly #tries = new Map<UpdateOfferId, number>();
  #nextId = 1;
  /** Who leaves the update. */
  #leaver: MockDevice | null = null;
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
    const { running, phase, since, run, look, offer, last, left } = this.#seed;
    return { running, phase, since, ...(run && { run }), ...(look && { look }), ...(offer && { offer }), ...(last && { last }), ...(left && { left }), notices: this.#told() };
  }

  /** The oldest that waits, and the oldest of another device than that one's. */
  #told(): UpdateNotice[] {
    const all = this.#notices.map(({ noticeId, clientId, deviceName, at }, i) => ({ noticeId, clientId, deviceName, at, waiting: this.#notices.length - 1 - i }));
    const [first] = all;
    const other = all.find((n) => n.clientId !== first?.clientId);
    return [...(first ? [first] : []), ...(other ? [other] : [])];
  }

  /** Now, and always later than the phase of now began. */
  #at(): Timestamp {
    return Timestamp(new Date(Math.max(this.#around.now().getTime(), Date.parse(this.#seed.since) + 1)).toISOString());
  }

  #is(change: Partial<UpdateSeed>): void {
    this.#seed = { ...this.#seed, ...change };
    this.#around.tell(this.update);
  }

  /** `at`: the time of what ended the phase before, when that is told too. */
  #enter(phase: UpdatePhase, change: Partial<UpdateSeed> = {}, at = this.#at()): void {
    this.#turn++;
    this.#is({ ...change, phase, since: at });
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
        this.look();
        return accepted();
      }
      case "startUpdate": {
        const { offer } = this.#seed;
        if (this.#underWay) return rejected("updateOpen");
        if (offer?.offerId !== command.offerId) return rejected("offerGone");
        if (offer.needsComputer !== undefined) return rejected("needsComputer");
        if (this.#around.computerAway()) return rejected("computerUnreachable");
        this.start(this.#around.me);
        return accepted();
      }
      case "leaveUpdate": {
        const { run, left, phase } = this.#seed;
        if (run?.runId !== command.runId) return left?.run.runId === command.runId ? accepted(true) : rejected("notFound");
        if (phase === "changing") return rejected("updateChanging");
        if (phase === "leaving") return accepted(true);
        this.leave(this.#around.me);
        return accepted();
      }
      case "dismissUpdateNotice": {
        const { clientId } = this.#around.me;
        if (this.#notices.some((n) => n.noticeId === command.noticeId && n.clientId === clientId)) return rejected("invalid");
        if (this.#notices.find((n) => n.clientId !== clientId)?.noticeId !== command.noticeId) return accepted(true);
        this.dismiss(command.noticeId);
        return accepted();
      }
    }
  }

  // What happens at the computer, and on the other devices

  /** A device looks for a newer version. */
  look(): void {
    this.#enter("looking");
  }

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
  start(device: MockDevice | null): void {
    const { offer } = this.#seed;
    if (offer === undefined) throw new Error("mock: there is no offer to bring");
    const { offerId } = offer;
    const at = this.#at();
    if (device !== null && !this.#notices.some((n) => n.clientId === device.clientId && n.offerId === offerId)) {
      this.#notices = [...this.#notices, { noticeId: UpdateNoticeId(`update_notice_${this.#nextId++}`), clientId: device.clientId, deviceName: device.name, at, offerId }];
    }
    this.#enter("fetching", { run: { runId: UpdateRunId(`update_run_${this.#nextId++}`), ...by(device), at } }, at);
  }

  /** A device leaves the update, or null somebody at the computer. The computer then puts an end to it (`next`). */
  leave(device: MockDevice | null): void {
    this.#leaver = device;
    this.#enter("leaving");
  }

  /** The owner dismissed a notice, on a device that is shown it. */
  dismiss(noticeId: UpdateNoticeId): void {
    this.#notices = this.#notices.filter((n) => n.noticeId !== noticeId);
    this.#is({});
  }

  /** Another version came out. The one that is being brought stays. */
  offer(offer: UpdateOffer): void {
    this.#is({ offer });
  }

  /** The computer goes on: the look ends, the version is fetched, then built, and the service changes to it and is back. */
  next(): void {
    const { phase, ends, finds, offer, run } = this.#seed;
    switch (phase) {
      case "looking": {
        const found = finds ?? offer ?? "nothing";
        const at = this.#at();
        const look: UpdateLook = { at, failed: found === "noAnswer" };
        if (found === "nothing") this.#drop("offer");
        this.#enter("idle", { look, ...(typeof found === "string" ? {} : { offer: found }) }, at);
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
      case "leaving": {
        if (run === undefined) return;
        const at = this.#at();
        this.#drop("run");
        this.#enter("idle", { left: { run, ...by(this.#leaver), at } }, at);
        return;
      }
      case "changing":
        this.comeBack(ends === "wentBack" ? "wentBack" : "updated");
        return;
      default:
    }
  }

  /** It ends before the change, and nothing changed. */
  fail(problem: UpdateProblem): void {
    const { offer, run } = this.#seed;
    if (offer === undefined || run === undefined) return;
    const at = this.#at();
    this.#drop("run");
    this.#drop("left");
    this.#enter("idle", { offer: this.#tried(offer, problem), last: { run, offerId: offer.offerId, result: "failed", problem, at } }, at);
  }

  /** The offer after one more try that did not end well. */
  #tried(offer: UpdateOffer, problem?: UpdateProblem): UpdateOffer {
    const tries = (this.#tries.get(offer.offerId) ?? 0) + 1;
    this.#tries.set(offer.offerId, tries);
    const why = problem === "historyChanged" ? "historyChanged" : problem === "needsComputer" ? "needsAnswer" : tries >= TRIES ? "failedThreeTimes" : offer.needsComputer;
    return { ...offer, ...(why !== undefined && { needsComputer: why }) };
  }

  /** The service says that it changes, and stops. */
  change(): void {
    this.#enter("changing");
    // After the event, which is on its way.
    queueMicrotask(() => queueMicrotask(() => this.#around.stop(true)));
  }

  /** The service takes connections again, in the new version or in the one before. */
  comeBack(result: "updated" | "wentBack"): void {
    const { offer, run } = this.#seed;
    if (offer === undefined || run === undefined) return;
    const last: EndedUpdate = { run, offerId: offer.offerId, result, at: this.#at() };
    this.#turn++;
    this.#drop("run");
    this.#drop("left");
    if (result === "updated") {
      this.#drop("offer");
      this.#drop("look");
      this.#seed = { ...this.#seed, running: { versionId: RunningVersionId(offer.offerId.replace("offer", "version")), madeAt: offer.madeAt } };
    } else this.#seed = { ...this.#seed, offer: this.#tried(offer) };
    this.#seed = { ...this.#seed, phase: "idle", since: last.at, last };
    this.#around.stop(false);
  }

  /** Another version runs from now on, whoever brought it. */
  run(running: RunningVersion): void {
    this.#seed = { ...this.#seed, running };
  }

  #drop(what: "run" | "left" | "offer" | "look" | "ends"): void {
    this.#seed = Object.fromEntries(Object.entries(this.#seed).filter(([key]) => key !== what)) as unknown as UpdateSeed;
  }
}

// The examples

/** The device whose client is on the other end. */
export const HERE = { clientId: ClientId("client-this-browser"), name: "Este navegador" };
/** Another device that begins an update. */
export const ELSEWHERE = { clientId: ClientId("client-note"), name: "Notebook" };
export const PHONE = { clientId: ClientId("client-cel"), name: "Celular" };
export const TABLET = { clientId: ClientId("client-kitchen"), name: "Tablet da cozinha" };
const LONG_DEVICE = { clientId: ClientId("client-spare"), name: "Celular reserva da equipe de montagem" };

const CHANGES = ["A conversa abre no ponto em que você parou de ler.", "Os avisos de aparelho novo mostram a hora em que ele entrou.", "Um bot em pausa volta mais rápido.", "A busca encontra palavras sem acento.", "O nome do canal cabe inteiro no alto da conversa."];
export const OFFER = UpdateOfferId("offer_28");
export const NEWER = UpdateOfferId("offer_29");
export const RUNNING = RunningVersionId("version_23");

export const updateNames = [
  "current", "neverLooked", "noAnswer", "looking", "lookSilent", "finds", "offer", "offerFive", "offerMore", "offerOneMore", "offerInternal", "offerSameDay", "offerOld",
  "fetching", "building", "leaving", "left", "leftElsewhere", "changing", "changingAway", "late", "lateAway", "unknownPhase",
  "failedNoRoom", "failedNetworkLost", "failedCannotBuild", "failedInterrupted", "failedUnknown", "failedThreeTimes", "failedElsewhere", "historyChanged", "historyFound", "wentBack", "endedUnknown", "computer", "computerUnknown",
  "otherBuilding", "otherLong", "otherChanging", "atComputer", "notice", "noticeLong", "noticeBehind", "noUpdater",
] as const;
export type UpdateName = (typeof updateNames)[number];
export const isUpdateName = (name: string | null): name is UpdateName => updateNames.some((n) => n === name);

/** A state of updates by its name, as of `now`. `other`: who began it, where it was another device. */
export function updateOf(name: UpdateName, now: Date, other: MockDevice = ELSEWHERE): UpdateSeed {
  const ago = (ms: number) => Timestamp(new Date(now.getTime() - ms).toISOString());
  const day = (daysAgo: number, hour: number, minute = 0) => Timestamp(new Date(now.getFullYear(), now.getMonth(), now.getDate() - daysAgo, hour, minute).toISOString());
  const MINUTE = 60_000;
  const running = { versionId: RUNNING, madeAt: day(5, 9, 15) };
  const offer = (changes = 1, over: Partial<UpdateOffer> = {}): UpdateOffer => ({ offerId: OFFER, madeAt: day(0, 11, 40), changes: CHANGES.slice(0, changes), moreChanges: 0, ...over });
  const look = { at: ago(10 * MINUTE), failed: false };
  // One that ended is newer than the last look.
  const lookedLong = { at: ago(40 * MINUTE), failed: false };
  const idle = { running, phase: "idle", since: ago(20 * MINUTE) } as const;
  const looked = { ...idle, since: ago(5_000), look: { at: ago(5_000), failed: false } };
  const ended = { ...idle, since: ago(MINUTE), look: lookedLong };
  const notice = (device: MockDevice, n = 1): SeedUpdateNotice => ({ noticeId: UpdateNoticeId(`update_notice_seed_${n}`), clientId: device.clientId, deviceName: device.name, at: ago(MINUTE), offerId: OFFER });
  const run = (device: MockDevice | null, since: number): UpdateRun => ({ runId: UpdateRunId("update_run_seed"), ...by(device), at: ago(since) });
  const going = (phase: UpdatePhase, device: MockDevice | null = HERE, since = MINUTE): UpdateSeed => ({ running, phase, since: ago(since), run: run(device, since), look, offer: offer() });
  const left = (device: MockDevice | null): UpdateSeed => ({ ...ended, offer: offer(), left: { run: run(HERE, 5 * MINUTE), ...by(device), at: ago(MINUTE) } });
  const last = (over: Pick<EndedUpdate, "result" | "problem">, device: MockDevice = HERE): EndedUpdate => ({ run: run(device, 5 * MINUTE), offerId: OFFER, at: ago(MINUTE), ...over });
  const failed = (problem: UpdateProblem, needsComputer?: NeedsComputer, device?: MockDevice): UpdateSeed => ({ ...ended, offer: offer(1, needsComputer && { needsComputer }), last: last({ result: "failed", problem }, device) });
  switch (name) {
    case "current":
      return looked;
    case "neverLooked":
      return { ...idle, finds: "nothing" };
    case "noAnswer":
      return { ...looked, look: { at: ago(5_000), failed: true } };
    case "looking":
      return { ...idle, phase: "looking" };
    case "lookSilent":
      return idle;
    case "finds":
      return { ...idle, since: look.at, look, finds: offer() };
    case "offer":
      return { ...looked, offer: offer() };
    case "offerFive":
      return { ...looked, offer: offer(5) };
    case "offerMore":
      return { ...looked, offer: offer(5, { moreChanges: 4 }) };
    case "offerOneMore":
      return { ...looked, offer: offer(5, { moreChanges: 1 }) };
    case "offerInternal":
      return { ...looked, offer: offer(0) };
    case "offerSameDay":
      return { ...looked, running: { versionId: RUNNING, madeAt: day(0, 9, 15) }, offer: offer(2) };
    case "offerOld":
      return { ...looked, look: { at: ago(5_000), failed: true }, offer: offer(2) };
    case "fetching":
      return going("fetching");
    case "building":
      return going("building");
    case "leaving":
      return going("leaving");
    case "left":
      return left(HERE);
    case "leftElsewhere":
      return left(other);
    case "changing":
    case "changingAway":
      return going("changing");
    case "late":
    case "lateAway":
      return going("changing", HERE, 13 * MINUTE);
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
      return failed("cannotBuild", "failedThreeTimes");
    case "failedElsewhere":
      return failed("noRoom", undefined, other);
    case "historyChanged":
      return failed("historyChanged", "historyChanged");
    case "historyFound":
      return { ...looked, offer: offer(1, { needsComputer: "historyChanged" }) };
    case "wentBack":
      return { ...ended, offer: offer(), last: last({ result: "wentBack" }) };
    case "endedUnknown":
      return { ...ended, last: last({ result: { raw: "x-half" } }) };
    case "computer":
      return { ...looked, offer: offer(1, { needsComputer: "needsAnswer" }) };
    case "computerUnknown":
      return { ...looked, offer: offer(1, { needsComputer: { raw: "x-license" } }) };
    case "otherBuilding":
      return { ...going("building", other), notices: [notice(other)] };
    case "otherLong":
      return { ...going("building", LONG_DEVICE), notices: [notice(LONG_DEVICE)] };
    case "otherChanging":
      return { ...going("changing", other), notices: [notice(other)] };
    case "atComputer":
      return going("building", null);
    case "notice":
      return { ...looked, notices: [notice(other)] };
    case "noticeLong":
      return { ...looked, notices: [notice(LONG_DEVICE)] };
    case "noticeBehind":
      return { ...looked, notices: [notice(HERE, 1), notice(TABLET, 2)] };
    case "noUpdater":
      return { ...looked, offer: offer() };
  }
}
