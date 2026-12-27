// The client core: connects through a transport, keeps the state, and sends the owner's commands.
// It decides nothing about the business: it shows what the service says and forwards commands.
//
// `state.pending` is the queue: a command enters it when it is made and leaves it with its final
// answer. `#pump` sends what may be sent now and asks for what the screen needs and the state
// does not hold, after every change.
import {
  CONTRACT_VERSION,
  CommandId,
  GIVE_UP_AFTER_MAX_MS,
  GIVE_UP_AFTER_MS,
  PING_AFTER_MS,
  decodeCloseReason,
  decodeCommandEnvelope,
  decodeServiceFrame,
  encodeCommandEnvelope,
  isBlank,
  type BotRequestId,
  type BotId,
  type ChannelId,
  type ClientId,
  type CloseReason,
  type Command,
  type CommandEnvelope,
  type MessageId,
  type QuestionReply,
  type Reply,
  type RequestReply,
  type ServiceFrame,
  type UpdateNoticeId,
  type UpdateOfferId,
  type UpdateRunId,
} from "@foldbots/client-contract";
import { canMakeBots, decodeKept, encodeKept, lastMade, makeCommand, newDraft, pageFor, type BotDraft } from "./bots.ts";
import { askedDraft, canMakeChannels, channelCommand, channelDraft, editable, isChanged, type ChannelDraft } from "./channels.ts";
import { afterLinkAsked, keptNotes, type RemovedDevice } from "./devices.ts";
import { canSave, changesAsked, changesOf, editCommand, editedOf, hasBotEdit, hasEditPage, isChanged as isBotChanged, isInAir, isWithoutFolder, mayPause, mayRemove, removedIn, without, type Changes, type Edited } from "./edit-bot.ts";
import { ABILITIES_SINCE, TEXT_MAX, botById, channelStays, codePoints, disconnected, endedBefore, hasUnsentText, initialState, isMaking, linkTimeOver, lostTimeOver, nextLostAt, noticeOf, offeredAnswers, offers, received, refused, removalFailed, sent, settled, shutOut, withCancel, type Approving, type ClientState, type Entry, type FolderKey, type Outgoing, type Refusing } from "./model.ts";
import { judgePair, judgeSession, pairBody, sessionBody, type Barred, type Door, type DoorAnswer, type Link } from "./entry.ts";
import { Kept, readAsked, type Asked, type Store } from "./kept.ts";
import { noticeKey, type HeldNotice } from "./notices.ts";
import type { Connection, Transport } from "./transport.ts";
import { CHANGE_LATE_MS, START_LASTS_MS, UPDATES_SINCE, canUpdate, lookedJustNow, noUpdate, shownNotice, toTell, updatePresses, updateView, withSeen } from "./update.ts";

/** What the client gets this device in with. */
export interface EntryOptions {
  readonly door: Door;
  /** The key it offers on every connection. */
  readonly key: string;
  /** Whether the other tabs of this browser, and those to come, offer the same key. */
  readonly kept: boolean;
  /** What this device would call itself, for the owner to take or change. */
  readonly name: string;
  /** The link the page was opened by. The client forgets its code as soon as it is of no more use. */
  readonly link: Link | null;
  /** Runs one at a time what several tabs of this browser may do at once. */
  readonly inTurn?: <T>(run: () => Promise<T>) => Promise<T>;
}

export interface ClientOptions {
  /** Without it the client opens the socket and asks nothing before. */
  readonly entry?: EntryOptions;
  /** Makes the id of each new command: random, 22 characters or more. */
  readonly newCommandId?: () => CommandId;
  /** Runs `run` after `ms` and returns a cancel function. */
  readonly setTimer?: (run: () => void, ms: number) => () => void;
  /** The clock that presses are timed on, in ms: that of `performance.now()` and of an event's `timeStamp`. */
  readonly now?: () => number;
  /** A number in [0, 1). */
  readonly random?: () => number;
  /** By which this client reaches the service, for a link when the service names no address of its own. */
  readonly origin?: string;
  /** Where this browser keeps what the client noted of the devices it removed (`keptNotes`). */
  readonly removed?: { readonly read: () => readonly RemovedDevice[]; readonly write: (removed: readonly RemovedDevice[]) => void; /** Tells when another tab of this browser wrote. */ readonly watch?: (changed: () => void) => void };
  /** Where this browser keeps the bot the owner is filling in, and the one it asked for while the answer is not here. */
  readonly newBot?: Store;
  /** Where it keeps a channel that was asked for, and of whom, while the answer is not here. */
  readonly newChannel?: Store;
  readonly update?: {
    /** This page loaded itself again because another version runs. */
    readonly arrived: boolean;
    /** Where this browser keeps the updates whose end the owner saw. */
    readonly read: () => readonly UpdateRunId[];
    readonly write: (seen: readonly UpdateRunId[]) => void;
  };
}

/** The most notices that one command dismisses (the contract's bound). */
const NOTICES_MAX = 50;

/** The owner's answer to a request, before the client adds the approval token. */
export type Choice =
  | { readonly answer: Exclude<Approving, "reply"> | Exclude<Refusing, "denyWithNote"> }
  | { readonly answer: "reply"; readonly replies: readonly QuestionReply[] }
  | { readonly answer: "denyWithNote"; readonly note: string };

/** The wait before reconnecting doubles from the first to the longest. */
export const RECONNECT_FIRST_MS = 500;
export const RECONNECT_MAX_MS = 30_000;
/** A connection that lasted this long was good: the next loss starts from the first wait again. */
export const STABLE_MS = 10_000;
/** A transport that has not connected by then: the connection is lost. */
export const CONNECT_TIMEOUT_MS = 15_000;
/** So is it when a command is not answered by then. As long as two waits for a sign of life, and it grows with them. */
export const REPLY_TIMEOUT_MS = 2 * GIVE_UP_AFTER_MS;
/** The first contract version whose service keeps the requests that ended, and gives them back. */
const ENDED_REQUESTS_SINCE = 3;
/** The first contract version whose service answers a ping. An older one spends memory on each. */
const PING_SINCE = 3;
/** How often a busy service is asked again on its own, and the first wait, which doubles. */
export const BUSY_TRIES = 5;
export const BUSY_FIRST_MS = 1_000;
/** Reads after lost events: this many at once, then one per refill, however many events are lost. */
export const REREADS = 3;
export const REREAD_REFILL_MS = 10_000;
/** Whole requests read at a time. */
export const REQUEST_READS = 4;
/**
 * After an answer, and again when the answered request leaves the screen, no other request takes an
 * answer for this long, a refusal included: the next one's button may have moved under the pointer. It is longer
 * than the slowest double click a system can be set to (900 ms on Windows; 500 ms is usual), and
 * shorter than it takes to read what the next request asks.
 */
export const ANSWER_GUARD_MS = 1_000;
/** How often a link is used for a credential that this browser then holds. */
const PAIR_TRIES = 4;
/** The longest name of a device, in Unicode code points (the contract's bound). */
export const DEVICE_NAME_MAX = 40;
/** How long the page says that this device got in. */
export const ENTRY_SAID_MS = 3_000;
/** Events that arrive together reach the screen together, at most this often. */
const PUBLISH_MS = 50;

type Cancel = () => void;

const defaultTimer = (run: () => void, ms: number): Cancel => {
  const handle = setTimeout(run, ms);
  return () => clearTimeout(handle);
};

/** The service could not take it now, and may later. */
export const retryable = (refusal: unknown): boolean => refusal === "busy" || isKept(refusal);
/** It keeps this answer under the id, whatever changes since. */
const isKept = (refusal: unknown): boolean => refusal === "spaceFull" || refusal === "waitingFull";

export class FoldClient {
  readonly #transport: Transport;
  readonly #newCommandId: () => CommandId;
  readonly #setTimer: (run: () => void, ms: number) => Cancel;
  readonly #now: () => number;
  readonly #random: () => number;
  readonly #listeners = new Set<() => void>();
  #state: ClientState = initialState;
  #running = false;

  // The connection. `#generation` grows with each one and each loss, so a stale one's callbacks do nothing.
  #generation = 0;
  #connection: Connection | null = null;
  readonly #entry: Omit<EntryOptions, "link"> | null = null;
  /**
   * The link that opened the page, while it may still be of use. `sent`: a request with it went out. `let`: how
   * often the service said that it let this device in. `name`: what the owner called this device, once they did.
   */
  #link: (Link & { readonly sent: boolean; readonly let: number; readonly name: string | null }) | null = null;
  /** The service is asked about this device before the next connection: at the start, and after one that never opened. */
  #asks = true;
  /** Runs while the page says that this device got in. */
  #saying: Cancel | null = null;
  /** Runs until the time of the link this client made is over. */
  #linkTimer: Cancel | null = null;
  /** This client's clock less the service's, by the last frame. Null: none came yet. */
  #ahead: number | null = null;
  /** Runs until the time of the next lost answer is over, which is `at`. */
  #lostAnswers: { readonly at: number; readonly cancel: Cancel } | null = null;
  readonly origin: string | undefined;
  readonly #keepRemoved: (removed: readonly RemovedDevice[]) => void;
  readonly #newBot: Kept;
  readonly #keepSeen: (seen: readonly UpdateRunId[]) => void;
  readonly #newChannel: Kept;
  readonly #unsent = new Set<() => boolean>();
  /** Gives up a connection still being made, or a question to the door. */
  #connecting: AbortController | null = null;
  #welcomed = false;
  #attempt = 0;
  /**
   * How long a silence after a ping may last. A page hears of a frame only when all of it is
   * there, so a long one on a slow network looks like silence: each connection given up for it
   * doubles the wait of the next, until a ping is answered within the first wait again.
   */
  #patience = GIVE_UP_AFTER_MS;
  /** This connection lasted `STABLE_MS`. */
  #stable = false;
  /** A ping was answered within the first wait on this connection. */
  #prompt = false;
  /** Runs for the first wait after a ping, while nothing arrives. */
  #pinged: Cancel | null = null;
  /** The timers of this connection: connecting, or how long it lasted. */
  #connectionTimer: Cancel | null = null;
  /** Runs while nothing arrives on this connection: first until a ping, then until it is given up. */
  #quiet: Cancel | null = null;
  /** Commands sent on this connection and not answered yet, each with its timeout. */
  readonly #inFlight = new Map<CommandId, Cancel>();

  /** The exact text of each command that may be sent again. */
  readonly #texts = new Map<CommandId, string>();
  /**
   * Whom each command was asked of: what the service of the space on screen calls this browser. Null: what was kept does not say.
   * Not `clientId` of the state, which is another service's from its welcome on, while the space is still the one before.
   */
  readonly #askedOf = new Map<CommandId, ClientId | null>();
  /** By the last state read, what its service calls this browser. */
  #spaceOf: ClientId | null = null;
  readonly #busyTries = new Map<CommandId, number>();
  /** Commands a busy service gets again after a wait. */
  readonly #waiting = new Map<CommandId, Cancel>();

  // What the screen shows, counted, because two views can show the same thing.
  readonly #shownSettings = new Map<BotId, number>();
  readonly #shownChannels = new Map<ChannelId, number>();
  readonly #shownRequests = new Map<BotRequestId, number>();
  readonly #shownFolders = new Map<FolderKey, number>();
  readonly #shownNotices = new Map<BotId, number>();
  /** The page of updates, while it is on screen. */
  readonly #shownUpdate = new Map<"page", number>();
  /** The page of updates opened, and wants a look for a newer version. */
  #looks = false;
  /** When the owner started the update that has no answer yet. */
  #startedAt = 0;
  /** Runs until the change of version takes longer than it should. */
  #changeTimer: Cancel | null = null;

  #rereads = REREADS;
  #refill: Cancel | null = null;
  /** The last message each channel was marked read up to, and the one to mark next. */
  readonly #marked = new Map<ChannelId, MessageId>();
  readonly #toMark = new Map<ChannelId, MessageId>();
  #publishing: Cancel | null = null;
  /** While an answer is this fresh, only this request can be answered. */
  #justAnswered: { readonly requestId: BotRequestId; readonly until: number; readonly cancel: Cancel; over: boolean } | null = null;

  constructor(transport: Transport, options: ClientOptions = {}) {
    this.#transport = transport;
    this.#newCommandId = options.newCommandId ?? (() => CommandId(crypto.randomUUID()));
    this.#setTimer = options.setTimer ?? defaultTimer;
    this.#now = options.now ?? (() => performance.now());
    this.#random = options.random ?? Math.random;
    this.origin = options.origin;
    this.#keepRemoved = options.removed?.write ?? (() => {});
    this.#newBot = new Kept(options.newBot, (text) => isRequest(decodeKept(text).asked?.text ?? "", "makeBot"));
    this.#keepSeen = options.update?.write ?? (() => {});
    this.#newChannel = new Kept(options.newChannel, (text) => isRequest(decodeChannel(text)?.text ?? "", "makeChannel"));
    const { removed } = options; // `options` has the code of a link: what is called later must not hold it
    this.#state = { ...initialState, removed: removed?.read() ?? [], update: { ...noUpdate, seen: options.update?.read() ?? [], arrived: options.update?.arrived ?? false } };
    this.#restoreNewBot(this.#newBot.takeUp((text) => encodeKept(decodeKept(text)) !== null));
    this.#restore(decodeChannel(this.#newChannel.takeUp((text) => decodeChannel(text) !== null)), "makeChannel");
    removed?.watch?.(() => {
      // Not by `#set`, which would write it back, over what the other tab wrote since.
      this.#state = { ...this.#state, removed: removed.read() };
      this.#publish();
    });
    if (options.entry !== undefined) {
      const { link, ...entry } = options.entry;
      this.#entry = entry;
      this.#link = link && { ...link, sent: false, let: 0, name: null }; // the only place that holds it, or it could not be forgotten
    }
  }

  readonly getState = (): ClientState => this.#state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  start(): void {
    if (this.#running) return;
    this.#running = true;
    this.#asks = true;
    this.#connect();
  }

  stop(): void {
    this.#running = false;
    this.#disconnect();
    this.#refill?.();
    this.#refill = null;
    this.#publishing?.();
    this.#publishing = null;
    this.#saying?.();
    this.#saying = null;
    this.#justAnswered?.cancel();
    this.#justAnswered = null;
    this.#changeTimer?.();
    this.#changeTimer = null;
    this.#set({ ...this.#state, link: null, savings: new Map(), pauses: new Map(), botRemovals: new Map() }); // its code is not to outlive what shows it
  }

  /** The clock that `endsAt` of a link is on, in ms. */
  clock(): number {
    return this.#now();
  }

  /** The time that it is for the service, in ms. This device's clock may be minutes off, and what the service dates is counted against its own. */
  readonly serviceNow = (): number => (this.#ahead === null ? Date.now() : this.#now() - this.#ahead);

  // How this device gets in

  /** The owner names this device, and it uses its link. Returns whether the name is one. */
  enter(called: string): boolean {
    const name = called.toWellFormed().trim();
    if (this.#state.entry?.step !== "naming" || this.#link === null || isBlank(name) || codePoints(name) > DEVICE_NAME_MAX) return false;
    this.#link = { ...this.#link, name };
    this.#set({ ...this.#state, entry: { step: "pairing", name } });
    this.#connect();
    return true;
  }

  /** The owner read that this device was in already. */
  goOn(): void {
    if (this.#state.entry?.step === "alreadyIn") this.#set({ ...this.#state, entry: null });
  }

  /** Asks the service again now: with the same link after a refusal that can pass, or instead of the wait before the next try. */
  tryAgain(): void {
    const { entry, status } = this.#state;
    if (entry?.step === "refused" && this.#link !== null) {
      this.#set({ ...this.#state, entry: { step: "pairing", name: this.#link.name ?? "" } });
      this.start();
    } else if (entry === null && this.#running && status === "offline") {
      this.#connectionTimer?.();
      this.#connectionTimer = null;
      this.#connect();
    }
  }

  /** `check` says whether the page holds something the owner wrote and did not send. Returns the release. */
  holdsUnsent(check: () => boolean): () => void {
    this.#unsent.add(check);
    return () => this.#unsent.delete(check);
  }

  // What the screen shows

  /** Keeps a channel's history read while it is on screen. Returns the release. */
  show(channelId: ChannelId): () => void {
    return this.#hold(this.#shownChannels, channelId);
  }

  showSettings(botId: BotId): () => void {
    return this.#hold(this.#shownSettings, botId);
  }

  /** Keeps a request's detail read while it is on screen. Returns the release. */
  showRequest(requestId: BotRequestId): () => void {
    return this.#hold(this.#shownRequests, requestId);
  }

  /** Keeps a folder's list read while it is on screen. Returns the release. */
  showFolder(path: FolderKey): () => void {
    return this.#hold(this.#shownFolders, path);
  }

  /** Forgets the lists of folders: no event says that one came or went, so each page that shows them reads them again. */
  forgetFolders(): void {
    if (this.#state.folders.size > 0) this.#set({ ...this.#state, folders: new Map() });
    this.#pump();
  }

  /** Keeps every notice of a bot read, those that wait too, while they are on screen. Returns the release. */
  showNotices(botId: BotId): () => void {
    return this.#hold(this.#shownNotices, botId);
  }

  /** The page of updates is on screen. As it opens, the computer looks for a newer version. Returns the release. */
  showUpdate(): () => void {
    this.#looks = true;
    const release = this.#hold(this.#shownUpdate, "page");
    return () => {
      release();
      if (this.#shownUpdate.has("page")) return;
      this.#looks = false;
      // What came of a press is of the page that was open. One that has no answer yet goes on.
      if (this.#state.update.asked !== null && this.#state.update.asked.status !== "sending") this.forgetUpdateAsked();
      this.passLeft();
      if (this.#state.update.tells !== null) this.#set({ ...this.#state, update: { ...this.#state.update, tells: null } });
    };
  }

  #hold<K>(shown: Map<K, number>, key: K): () => void {
    shown.set(key, (shown.get(key) ?? 0) + 1);
    this.#pump();
    let held = true;
    return () => {
      if (!held) return;
      held = false;
      const left = (shown.get(key) ?? 1) - 1;
      if (left === 0) shown.delete(key);
      else shown.set(key, left);
    };
  }

  /** Reads the page before the oldest message held, or the newest one when none is. Also after a refused read. */
  readOlder(channelId: ChannelId): void {
    if (this.#reading((c) => c.type === "readMessages" && c.channelId === channelId)) return;
    const history = this.#state.histories.get(channelId);
    const before = history?.messages[0]?.messageId;
    if (history === undefined) this.#make({ type: "readMessages", channelId });
    else if (history.hasOlder && before !== undefined) this.#make({ type: "readMessages", channelId, before });
  }

  /** Reads a request again after a refused read. */
  readRequest(requestId: BotRequestId): void {
    if (!this.#reading((c) => c.type === "readRequest" && c.requestId === requestId)) this.#make({ type: "readRequest", requestId });
  }

  /** The owner saw the channel up to a message. One command at a time, for the newest message seen. */
  markRead(channelId: ChannelId, upTo: MessageId): void {
    const channel = this.#state.channels.find((c) => c.channelId === channelId);
    if (channel === undefined || channel.unread === 0 || channel.readUpTo === upTo || this.#marked.get(channelId) === upTo) return;
    this.#toMark.set(channelId, upTo);
    this.#pump();
  }

  // The owner's commands

  /**
   * Posts a message as the owner. A text past the contract's bound goes as several, in order: none
   * leaves before the ones ahead of it were accepted, and when one stops the rest stop with it.
   */
  postMessage(channelId: ChannelId, text: string): readonly CommandId[] {
    return this.#make(...splitText(text.toWellFormed()).map((piece): Command => ({ type: "postMessage", channelId, text: piece, attachments: [] })));
  }

  /**
   * Answers a request with one of the answers it offers. The first answer wins: while it is on
   * its way or accepted, another does nothing. An approval needs the whole request read by this
   * client on this connection, of a kind this build knows, and carries that read's token. A
   * refusal needs none of it, and is kept while disconnected: it lets the bot do nothing, a
   * request never changes, and the service rejects it when the request ended meanwhile. Right
   * after an answer to another request, none is taken: see `ANSWER_GUARD_MS`.
   * `pressedAt` is when the owner pressed, which a busy page hears of late. Without it, that
   * is not known, and none is taken until both the time and its timer are over.
   * Returns whether it was made.
   */
  answer(requestId: BotRequestId, choice: Choice, pressedAt: number | null = null): boolean {
    const { requests, details, fadedDetails, answers } = this.#state;
    const answer = answers.get(requestId);
    if (!requests.some((r) => r.requestId === requestId) || (answer !== undefined && answer.status !== "failed")) return false;
    const guard = this.#justAnswered;
    if (guard !== null && guard.requestId !== requestId && (pressedAt === null ? !guard.over || this.#now() < guard.until : pressedAt < guard.until)) return false;
    const fresh = details.get(requestId);
    const read = fresh ?? fadedDetails.get(requestId);
    if (read === undefined) return false;
    const offered = offeredAnswers(read.request);
    let reply: RequestReply;
    switch (choice.answer) {
      case "approveOnce":
      case "approveForSession":
      case "reply": {
        if (fresh === undefined || !offered.approvals.includes(choice.answer)) return false;
        const { approvalToken } = fresh;
        reply = choice.answer === "reply" ? { answer: "reply", approvalToken, replies: choice.replies.map(wellFormed) } : { answer: choice.answer, approvalToken };
        break;
      }
      case "denyWithNote":
        reply = { answer: "denyWithNote", note: choice.note.toWellFormed() };
        break;
      case "deny":
      case "cancelTask":
      case "dismiss":
        reply = { answer: choice.answer };
        break;
    }
    if (reply.answer !== "$unknown" && !("approvalToken" in reply) && !offered.refusals.includes(reply.answer)) return false;
    if (answer !== undefined) this.#forget(answer.commandId);
    this.#make({ type: "answerBotRequest", requestId, reply });
    this.#guard(requestId);
    return true;
  }

  #guard(requestId: BotRequestId): void {
    this.#justAnswered?.cancel();
    const guard = { requestId, until: this.#now() + ANSWER_GUARD_MS, over: false, cancel: this.#setTimer(() => (guard.over = true), ANSWER_GUARD_MS) };
    this.#justAnswered = guard;
  }

  /** The owner saw the notice of what happened while they were away. */
  dismissAway(): void {
    const { away } = this.#state;
    if (away === null || away.dismissed || this.#reading((c) => c.type === "dismissAway")) return;
    this.#make({ type: "dismissAway", since: away.since });
  }

  // The owner's devices

  /**
   * Removes a device. Without a connection it fails at once: one that waited would happen when the owner no longer
   * looks. Does nothing while the same one is on its way.
   */
  removeDevice(clientId: ClientId): void {
    const { devices, removals, status } = this.#state;
    const removal = removals.get(clientId);
    if (!devices?.some((d) => d.clientId === clientId) || (removal !== undefined && removal.status !== "failed")) return;
    if (status === "live") this.#make({ type: "removeDevice", clientId });
    else this.#set(removalFailed(this.#state, clientId, "noAnswer"));
  }

  /** The owner goes on from a removal that failed. */
  forgetRemoval(clientId: ClientId): void {
    const { removals } = this.#state;
    if (removals.get(clientId)?.status !== "failed") return;
    this.#set({ ...this.#state, removals: new Map([...removals].filter(([id]) => id !== clientId)) });
  }

  /** The owner looked at who the removed devices had let in, and keeps them. A device that is still in has not left, and who it let in is still to look at. */
  keepRest(): void {
    const { devices, removed, clientId } = this.#state;
    const isIn = (id: ClientId) => devices?.some((d) => d.clientId === id) === true;
    this.#set({ ...this.#state, removed: keptNotes(devices ?? [], removed.map((r) => (isIn(r.clientId) ? r : { ...r, looked: true })), clientId) });
  }

  /** The owner knows the device that came in. */
  noticeDevice(clientId: ClientId): void {
    const known = this.#state.devices?.find((d) => d.clientId === clientId)?.noticed ?? true;
    if (!known && !this.#reading((c) => c.type === "noticeDevice" && c.clientId === clientId)) this.#make({ type: "noticeDevice", clientId });
  }

  /** The owner knows the bots in folders of theirs. It names each notice they saw, and no other. */
  noticeBots(held: readonly HeldNotice[]): void {
    for (let from = 0; from < held.length; from += NOTICES_MAX) {
      this.#make({ type: "noticeBots", notices: held.slice(from, from + NOTICES_MAX).map(({ bot, notice }) => ({ botId: bot.botId, noticeId: notice.noticeId })) });
    }
  }

  // Updates

  /** Looks for a newer version. Returns whether the minute since the last look is over: before that nobody is asked. */
  lookForUpdate(): boolean {
    if (!updatePresses(this.#state).includes("look") || this.#state.status !== "live") return true;
    if (lookedJustNow(this.#state.update, this.#now())) return false;
    if (this.#reading((c) => c.type === "lookForUpdate")) return true;
    // Whoever asks for a look goes on from how the last update ended.
    this.#set({ ...this.#state, update: { ...this.#state.update, tells: null } });
    this.#make({ type: "lookForUpdate" });
    return true;
  }

  /** Begins to bring the offer the owner said yes to. Does nothing when it is not the one there is. */
  startUpdate(offerId: UpdateOfferId): void {
    const { status, update } = this.#state;
    if (status !== "live" || update.now?.offer?.offerId !== offerId || !updatePresses(this.#state).includes("start") || this.#reading((c) => c.type === "startUpdate")) return;
    this.#startedAt = this.#now();
    this.#make({ type: "startUpdate", offerId });
  }

  /** Leaves the update that the owner sees under way. Does nothing when it is not the one there is. */
  leaveUpdate(runId: UpdateRunId): void {
    const { status, update } = this.#state;
    if (status !== "live" || update.now?.run?.runId !== runId || !updatePresses(this.#state).includes("leave") || this.#reading((c) => c.type === "leaveUpdate")) return;
    this.#make({ type: "leaveUpdate", runId });
  }

  /** The owner read that the last update was left, and goes on. */
  passLeft(): void {
    const { update } = this.#state;
    const view = updateView(update, false);
    if (view?.is !== "left") return;
    this.#set({ ...this.#state, update: withSeen(update, view.left.run.runId) });
    this.#pump();
  }

  /** The owner read what came of their last press. */
  forgetUpdateAsked(): void {
    if (this.#state.update.asked !== null) this.#set({ ...this.#state, update: { ...this.#state.update, asked: null } });
  }

  /** The owner was told that this page is of another version now. */
  knowArrival(): void {
    if (this.#state.update.arrived) this.#set({ ...this.#state, update: { ...this.#state.update, arrived: false } });
  }

  /** The owner saw the notice that another device began an update. */
  dismissUpdateNotice(noticeId: UpdateNoticeId): void {
    const { clientId, update } = this.#state;
    if (shownNotice(update, clientId)?.noticeId !== noticeId || (this.#state.serviceVersion ?? 0) < UPDATES_SINCE) return;
    if (!this.#reading((c) => c.type === "dismissUpdateNotice" && c.noticeId === noticeId)) this.#make({ type: "dismissUpdateNotice", noticeId });
  }

  /**
   * Whether a page that loads itself again would lose what is filled in for a bot, which this browser could not keep or
   * keeps of another tab, or for a channel, which none keeps. It is more than its texts: a face, a folder, the bots of a channel.
   */
  losesDraft(): boolean {
    const { draft, channelDraft } = this.#state;
    return (draft?.touched === true && !this.#newBot.isOwn) || (channelDraft !== null && isChanged(channelDraft)) || hasBotEdit(this.#state);
  }

  // The bot the owner makes

  /** The page that makes a bot opens: on what the owner had filled in, or on a new one. */
  openDraft(): void {
    const state = this.#state;
    if (state.draft !== null || !canMakeBots(state)) return;
    this.#set({ ...state, draft: newDraft(pageFor(state), this.#random, lastMade(state)), making: state.making?.status === "sending" ? state.making : null });
    this.#pump();
  }

  /** The owner changes what they filled in. What the last try came to is over with it. While a bot is being made it stays as it was asked for. */
  changeDraft(change: (draft: BotDraft, random: () => number) => BotDraft): void {
    const { draft, making } = this.#state;
    if (draft === null || making?.status === "sending") return;
    const next = change(draft, this.#random);
    const work = next.acts !== draft.acts || next.publishes !== draft.publishes || next.strength !== draft.strength;
    this.#set({ ...this.#state, draft: { ...next, touched: true, follows: work ? null : next.follows }, making: null }, "now", true);
  }

  /** The owner leaves the page. Only what they changed is kept. Returns whether something was. */
  leaveDraft(): boolean {
    const { draft, making } = this.#state;
    if (draft === null) return false;
    if (making?.status === "sending") return true;
    this.#set({ ...this.#state, making: null, draft: draft.touched ? draft : null });
    return draft.touched;
  }

  /** The owner begins again. Returns whether they do: a bot that is being made comes all the same. */
  dropDraft(): boolean {
    if (this.#state.making?.status === "sending") return false;
    this.#set({ ...this.#state, draft: null, making: null });
    return true;
  }

  /**
   * Asks for the bot. The service answers a second time under the same id with the same bot, so the command waits for
   * a connection, and for the page to load again. `role`: what it is for, in a sentence the owner saw. Returns whether it was made.
   */
  makeBot(role: string | null): boolean {
    const { draft, making } = this.#state;
    if (draft === null || making?.status === "sending") return false;
    const command = makeCommand(this.#state, draft, role);
    if (command === null) return false;
    this.#make(command);
    return true;
  }

  /** The page went to the bot that was made. */
  leaveMade(): void {
    if (this.#state.making?.status === "made") this.#set({ ...this.#state, making: null });
  }

  #restoreNewBot(text: string | null): void {
    const { draft, asked } = decodeKept(text);
    this.#state = { ...this.#state, draft };
    this.#restore(asked, "makeBot");
  }

  /** What was asked for before the page loaded again goes again, the same and under the same id. */
  #restore(asked: Asked | null, type: "makeBot" | "makeChannel"): void {
    if (asked === null) return;
    const { text, clientId } = asked;
    try {
      const envelope = decodeCommandEnvelope(text);
      if (envelope.command.type !== type) return;
      this.#texts.set(envelope.commandId, text);
      this.#askedOf.set(envelope.commandId, clientId ?? null);
      this.#state = sent(this.#state, envelope);
    } catch {
      // Written by another version of the app: what was asked for shows in the space, if it was made.
    }
  }

  /** The browser keeps what is filled in, and the exact text of a bot that has no answer yet. */
  #keptNewBot({ draft, making }: ClientState): string | null {
    const asked = making?.status === "sending" ? this.#asked(making.commandId) : null;
    return encodeKept({ draft: draft?.touched === true || asked !== null ? draft : null, asked });
  }

  /** What the browser keeps of a command with no answer yet. */
  #asked(commandId: CommandId): Asked | null {
    const text = this.#texts.get(commandId);
    const clientId = this.#askedOf.get(commandId) ?? null;
    return text === undefined ? null : { text, ...(clientId === null ? {} : { clientId }) };
  }

  // The channel the owner makes, changes or removes

  /** The page of a channel opens. Null: of a new one. It shows what the service still has to answer, or refused. */
  openChannel(channelId: ChannelId | null): void {
    const state = this.#state;
    const of = channelId === null ? null : editable(state, channelId);
    if (of === undefined || !canMakeChannels(state)) return;
    const act = state.channelActs.get(channelId);
    const asked = act !== undefined && act.status !== "done" && act.command.type !== "removeChannel" ? act.command : null;
    this.#set({ ...state, channelDraft: asked === null ? channelDraft(of) : askedDraft(of, asked) });
  }

  /** The owner changes what they filled in. What the last try came to is over with it. While the service has it, it stays as it was asked for. */
  changeChannel(change: (draft: ChannelDraft) => ChannelDraft): void {
    const { channelDraft: draft } = this.#state;
    if (draft === null || this.#isActing(draft)) return;
    this.#set({ ...this.#state, channelDraft: change(draft), channelActs: this.#withoutAct(draft.of?.channelId ?? null) });
  }

  /** What the owner changed goes back to what the channel is. */
  resetChannel(): void {
    this.changeChannel(({ of }) => channelDraft(of));
  }

  /**
   * The page closes. Nothing the owner changed is kept. What they asked for stays until they hear of it: when it is not
   * answered yet or was done, and when the page closed because the service has no channels to make any more. Returns
   * whether something was lost.
   */
  leaveChannel(channelId: ChannelId | null): boolean {
    const { channelDraft: draft } = this.#state;
    if (draft === null || (draft.of?.channelId ?? null) !== channelId) return false;
    const act = this.#state.channelActs.get(channelId);
    const isToTell = act !== undefined && (act.status !== "failed" || !canMakeChannels(this.#state));
    this.#set({ ...this.#state, channelDraft: null, channelActs: isToTell ? this.#state.channelActs : this.#withoutAct(channelId) });
    return !isToTell && isChanged(draft);
  }

  /** Asks for the channel, or for the change. Both wait for a connection: the service does each once under one id. Returns whether it was asked. */
  saveChannel(): boolean {
    const { channelDraft: draft } = this.#state;
    if (draft === null || this.#isActing(draft)) return false;
    const command = channelCommand(this.#state, draft);
    if (command === null) return false;
    this.#make(command);
    return true;
  }

  /** Removes a channel, for good. Without a connection it fails at once: one that waited would happen long after the owner asked. */
  removeChannel(channelId: ChannelId): void {
    const state = this.#state;
    if (editable(state, channelId) === undefined || state.channelActs.get(channelId)?.status === "sending") return;
    const command = { type: "removeChannel", channelId } as const;
    if (state.status === "live") this.#make(command);
    else this.#set(channelStays(state, command));
  }

  /** The page said what came of it. What was filled in for it goes too, once it is done. */
  endChannelAct(of: ChannelId | null): void {
    const { channelActs, channelDraft: draft } = this.#state;
    const act = channelActs.get(of);
    if (act === undefined || act.status === "sending") return;
    const isDone = act.status === "done" && draft !== null && (draft.of?.channelId ?? null) === of;
    this.#set({ ...this.#state, channelActs: this.#withoutAct(of), channelDraft: isDone ? null : draft });
  }

  readonly #isActing = ({ of }: ChannelDraft): boolean => this.#state.channelActs.get(of?.channelId ?? null)?.status === "sending";
  readonly #withoutAct = (of: ChannelId | null): ClientState["channelActs"] => {
    const { channelActs } = this.#state;
    return channelActs.has(of) ? new Map([...channelActs].filter(([id]) => id !== of)) : channelActs;
  };

  /** Makes a link for another device, unless one is open or on its way. It ends any other link of the space. */
  askForLink(): void {
    const { devices, link, status } = this.#state;
    if (devices === null || link?.step === "making" || link?.step === "open") return;
    if (status === "live") this.#make({ type: "makeDeviceLink" });
    else this.#set({ ...this.#state, link: { step: "failed", refusal: "noAnswer" } });
  }

  /** The owner leaves the place where a link stands. One that is open stays so, for them to come back to it. */
  leaveLink(): void {
    const { link } = this.#state;
    if (link === null) return;
    if (link.step !== "open") this.#set({ ...this.#state, link: null });
    else if (link.cancel !== "asked" && link.cancel !== null) this.#set(withCancel(this.#state, link.linkId, null));
  }

  /**
   * Cancels the open link. It lets a device in until the service says that it is cancelled, so it stays. Without a
   * connection it fails at once: one that waited would leave the owner thinking that nobody gets in.
   */
  endLink(): void {
    const { link, status } = this.#state;
    if (link?.step !== "open" || link.cancel === "asked") return;
    if (status === "live") this.#make({ type: "endDeviceLink", linkId: link.linkId });
    else this.#set(withCancel(this.#state, link.linkId, "noAnswer"));
  }

  /** The answer to a link that was asked for. Returns whether nothing else is to be done with it. */
  #linkAnswered(commandId: CommandId, reply: Reply): boolean {
    switch (afterLinkAsked(reply, isMaking(this.#state, commandId))) {
      case "endLink":
        this.#set(refused(this.#state, commandId, "unknownReply"));
        this.#forget(commandId);
        if (reply.type === "deviceLinkMade") this.#make({ type: "endDeviceLink", linkId: reply.linkId });
        return true;
      case "makeAnother":
        this.#set(refused(this.#state, commandId, "unknownReply"));
        this.#forget(commandId);
        this.#make({ type: "makeDeviceLink" });
        return true;
      case "nothing":
        this.#set(refused(this.#state, commandId, "busy"));
        this.#forget(commandId);
        this.#pump();
        return true;
      case "show":
      case "sendAgain":
      case "sayWhy":
        return false;
    }
  }

  /**
   * Sends again what the service did not take of a text, in order. A busy one recorded nothing, so
   * the same envelopes go, with the same ids. A full space, or a bot with too many messages waiting,
   * was its answer to those ids, and stays so: the text goes as a new one.
   */
  retry(textId: CommandId): void {
    // The conversation of a bot that was removed takes nothing any more.
    if (this.#state.outgoing.some((o) => o.textId === textId && !this.#state.channels.some((c) => c.channelId === o.channelId))) return;
    const refusedFull = this.#state.outgoing.filter((o) => o.textId === textId && o.status === "failed" && isKept(o.refusal));
    if (refusedFull.length > 0) {
      this.dismiss(textId);
      this.#make(...refusedFull.map(({ channelId, text }): Command => ({ type: "postMessage", channelId, text, attachments: [] })));
      return;
    }
    let state = this.#state;
    for (const o of this.#state.outgoing) {
      const text = this.#texts.get(o.commandId);
      if (o.textId === textId && o.status === "failed" && retryable(o.refusal) && text !== undefined) state = sent(state, decodeCommandEnvelope(text), textId);
    }
    this.#set(state);
    this.#pump();
  }

  /** Drops what was not sent of a text. */
  dismiss(textId: CommandId): void {
    const dropped = (o: Outgoing) => o.textId === textId && o.status === "failed";
    for (const o of this.#state.outgoing) if (dropped(o)) this.#forget(o.commandId);
    this.#set({ ...this.#state, outgoing: this.#state.outgoing.filter((o) => !dropped(o)) });
  }

  /** The owner has a text back that was not sent. Returns what was left of it. */
  takeBack(textId: CommandId): string {
    const text = this.#state.outgoing.flatMap((o) => (o.textId === textId && o.status === "failed" ? [o.text] : [])).join("");
    this.dismiss(textId);
    return text;
  }

  // A bot the owner changes, pauses or removes. None of it waits for a connection: see `nowOrNever` in model.ts.

  /** The page that edits a bot opens, on the bot as it is. */
  openEdit(botId: BotId): void {
    const state = this.#state;
    const bot = botById(state, botId);
    if (state.edit?.botId === botId || bot === undefined || !hasEditPage(state, bot)) return;
    const read = state.settings.get(botId);
    const saving = state.savings.get(botId);
    this.#set({
      ...state,
      // What is being saved shows as it was asked for.
      edit: { botId, changes: saving !== undefined && isInAir(saving) ? changesAsked(saving.command) : {} },
      savings: isInAir(saving) ? state.savings : this.#withoutSaving(botId),
      // Another device may have changed how it works, and no event says so.
      settings: read === undefined ? state.settings : new Map(state.settings).set(botId, { ...read, stale: true, refusal: null }),
    });
    this.#pump();
  }

  /** The owner changes the bot on the page. What the last try came to is over with it. While it is being saved it stays as it was asked for. */
  changeEdit(change: (edited: Edited, random: () => number) => Changes): void {
    const { edit } = this.#state;
    const edited = edit && editedOf(this.#state, edit);
    if (edit === null || edited === null || this.#isSaving(edit.botId)) return;
    const { bot } = edited;
    const changes = { ...edit.changes, ...change(edited, this.#random) };
    const { name, job } = changes;
    // A text that is again as it was is no change, whatever another device does to it next. A space at its end stays: more may follow.
    const texts = { ...(name === undefined || name === bot.name ? {} : { name }), ...(job === undefined || job === (bot.job ?? "") ? {} : { job }) };
    this.#set({ ...this.#state, edit: { botId: edit.botId, changes: { ...changesOf(this.#state, { botId: edit.botId, changes }), ...texts } }, savings: this.#withoutSaving(edit.botId) });
  }

  /** A part of the bot stays as it is. */
  keepPart(part: keyof Changes): void {
    const { edit } = this.#state;
    if (edit !== null) this.#putEdit(edit.botId, without(edit.changes, [part]));
  }

  /** The bot goes back to what it is. */
  dropEdit(): void {
    const { edit } = this.#state;
    if (edit !== null) this.#putEdit(edit.botId, {});
  }

  #putEdit(botId: BotId, changes: Changes): void {
    if (!this.#isSaving(botId)) this.#set({ ...this.#state, edit: { botId, changes }, savings: this.#withoutSaving(botId) });
  }

  /** The owner leaves the page. Returns whether changes were lost: what is being saved is not. */
  leaveEdit(): boolean {
    const { edit, savings } = this.#state;
    if (edit === null) return false;
    const lost = !this.#isSaving(edit.botId) && isBotChanged(changesOf(this.#state, edit));
    this.#set({ ...this.#state, edit: null, savings: savings.get(edit.botId)?.status === "failed" ? this.#withoutSaving(edit.botId) : savings });
    return lost;
  }

  /** How it works is asked for again, after a read that failed. */
  readSettings(botId: BotId): void {
    const read = this.#state.settings.get(botId);
    if (read?.refusal == null) return;
    this.#set({ ...this.#state, settings: new Map(this.#state.settings).set(botId, { ...read, refusal: null }) });
    this.#pump();
  }

  /** Saves all that changed, in one command. Returns whether it was tried: false when something on the page stops it. */
  saveEdit(): boolean {
    const { edit, status } = this.#state;
    const command = edit && editCommand(this.#state, edit);
    if (command === null || this.#isSaving(command.botId)) return false;
    const refusal = status !== "live" ? "noAnswer" : canSave(this.#state, command) ? null : "notOffered";
    if (refusal === null) this.#make(command);
    else this.#set({ ...this.#state, savings: new Map(this.#state.savings).set(command.botId, { commandId: this.#newCommandId(), command, status: "failed", refusal }) });
    return true;
  }

  /** The page said that the changes were saved, or that they were not to who had left it. */
  heardSaving(botId: BotId): void {
    if (!this.#isSaving(botId) && this.#state.savings.has(botId)) this.#set({ ...this.#state, savings: this.#withoutSaving(botId) });
  }

  readonly #isSaving = (botId: BotId): boolean => isInAir(this.#state.savings.get(botId));
  readonly #withoutSaving = (botId: BotId): ClientState["savings"] => new Map([...this.#state.savings].filter(([id]) => id !== botId));

  /** Pauses the bot, or ends its pause. Does nothing while the last one is on its way. */
  setPaused(botId: BotId, paused: boolean): void {
    const { pauses, status } = this.#state;
    const asked = pauses.get(botId);
    if (botById(this.#state, botId) === undefined || !mayPause(this.#state) || (asked !== undefined && asked.status !== "failed" && asked.status !== "done")) return;
    if (status === "live") this.#make({ type: paused ? "pauseBot" : "resumeBot", botId });
    else this.#set({ ...this.#state, pauses: new Map(pauses).set(botId, { paused, status: "failed", refusal: "noAnswer" }) });
  }

  /** The page said what came of the pause. */
  heardPause(botId: BotId): void {
    const { pauses } = this.#state;
    const status = pauses.get(botId)?.status;
    if (status === "done" || status === "failed") this.#set({ ...this.#state, pauses: new Map([...pauses].filter(([id]) => id !== botId)) });
  }

  /** Removes the bot, for good. Does nothing while that is on its way. */
  removeBot(botId: BotId): void {
    const { botRemovals, status } = this.#state;
    const bot = botById(this.#state, botId);
    const removal = botRemovals.get(botId);
    if (bot === undefined || !mayRemove(this.#state, bot) || (removal !== undefined && removal.status !== "failed")) return;
    if (status === "live") this.#make({ type: "removeBot", botId });
    else this.#set({ ...this.#state, botRemovals: new Map(botRemovals).set(botId, { status: "failed", refusal: "noAnswer" }) });
  }

  /** The page said that the bot left, or the owner goes on from a removal that failed. */
  heardRemoval(botId: BotId): void {
    const { botRemovals } = this.#state;
    const removal = botRemovals.get(botId);
    if (removal === undefined || (removal.status !== "failed" && botById(this.#state, botId) !== undefined)) return;
    this.#set({ ...this.#state, botRemovals: new Map([...botRemovals].filter(([id]) => id !== botId)) });
  }

  /** Reads the bots that were removed before those held. */
  readOlderRemoved(): void {
    const { olderRemoved, removedBots } = this.#state;
    const before = removedBots?.[0]?.botId;
    if (!olderRemoved || !offers(this.#state, "removeBots") || this.#reading((c) => c.type === "readRemovedBots")) return;
    this.#make({ type: "readRemovedBots", ...(before === undefined ? {} : { before }) });
  }

  // The queue

  #reading(match: (command: Command) => boolean): boolean {
    return [...this.#state.pending.values()].some(match);
  }

  /** Makes commands: several are the parts of one text, in order. */
  #make(...commands: readonly Command[]): readonly CommandId[] {
    const envelopes = commands.map((command): CommandEnvelope => ({ commandId: this.#newCommandId(), command }));
    let state = this.#state;
    for (const envelope of envelopes) state = sent(state, envelope, envelopes[0]?.commandId);
    for (const envelope of envelopes) {
      const text = JSON.stringify(encodeCommandEnvelope(envelope));
      try {
        // The service would close the connection over a frame it cannot decode.
        decodeCommandEnvelope(text);
        this.#texts.set(envelope.commandId, text);
        this.#askedOf.set(envelope.commandId, this.#spaceOf);
      } catch {
        state = refused(state, envelope.commandId, "invalid");
      }
    }
    this.#set(state);
    this.#pump();
    return envelopes.map((e) => e.commandId);
  }

  /** Sends what may be sent now, and asks for what the screen needs. */
  #pump(): void {
    const connection = this.#connection;
    if (connection === null) return;
    if (this.#state.status === "live") this.#want();
    const posting = new Set<ChannelId>();
    for (const [commandId, command] of this.#state.pending) {
      if (this.#connection !== connection) return; // sending can end it
      if (command.type === "postMessage") {
        // One at a time per channel, in the order written, so a busy answer reorders nothing. A part
        // of a text that stops takes the parts after it out of the queue (`refused`), and `retry`
        // puts them back in order. A text written after one that stopped does not wait for it.
        if (posting.has(command.channelId)) continue;
        posting.add(command.channelId);
      }
      if (this.#inFlight.has(commandId) || this.#waiting.has(commandId) || !this.#ready(command)) continue;
      const text = this.#texts.get(commandId);
      if (text === undefined) continue;
      this.#inFlight.set(commandId, this.#unanswered());
      connection.send(text);
    }
  }

  #ready(command: Command): boolean {
    if (command.type === "hello") return true;
    if (command.type === "readState" || command.type === "ping") return this.#welcomed;
    return this.#state.status === "live";
  }

  /** Makes the reads and marks that the state and the screen call for, each once. */
  #want(): void {
    const { owed, histories, endedPages, pageRefusals, faded, requests, details, requestRefusals, pending } = this.#state;
    const commands = [...pending.values()];
    const wanted: Command[] = [];
    if (owed.state) {
      // A state read answers every other loss too: nothing else is read before it.
      if (!commands.some((c) => c.type === "readState") && this.#mayReread()) wanted.push({ type: "readState" });
    } else {
      for (const channelId of this.#shownChannels.keys()) {
        const reads = commands.flatMap((c) => (c.type === "readMessages" && c.channelId === channelId ? [c] : []));
        // An older page on its way holds back another older one, not the newest.
        const newest = reads.some((c) => c.before === undefined);
        if (newest || pageRefusals.has(channelId) || !(this.#state.channels.some((c) => c.channelId === channelId) || removedIn(this.#state, channelId) !== undefined)) continue;
        const history = histories.get(channelId);
        const before = history?.messages[0]?.messageId;
        if (history === undefined) wanted.push({ type: "readMessages", channelId });
        else if (owed.pages.has(channelId)) {
          if (this.#mayReread()) wanted.push({ type: "readMessages", channelId });
        } else if (reads.length === 0 && faded.has(channelId) && history.hasOlder && before !== undefined) wanted.push({ type: "readMessages", channelId, before });
      }
      // Beside the messages each one stands among.
      for (const channelId of (this.#state.serviceVersion ?? 0) >= ENDED_REQUESTS_SINCE ? this.#shownChannels.keys() : []) {
        if (!this.#state.channels.some((c) => c.channelId === channelId) || commands.some((c) => c.type === "readEndedRequests" && c.channelId === channelId)) continue;
        const before = endedBefore(this.#state, channelId);
        if (endedPages.get(channelId)?.stale !== false) wanted.push({ type: "readEndedRequests", channelId });
        else if (before !== undefined) wanted.push({ type: "readEndedRequests", channelId, before });
      }
      let room = REQUEST_READS - commands.filter((c) => c.type === "readRequest").length;
      for (const { requestId } of requests) {
        if (room <= 0) break;
        if (!this.#shownRequests.has(requestId) || details.has(requestId) || requestRefusals.has(requestId)) continue;
        if (commands.some((c) => c.type === "readRequest" && c.requestId === requestId)) continue;
        wanted.push({ type: "readRequest", requestId });
        room--;
      }
      wanted.push(...this.#wantOfBots(commands), ...this.#wantOfUpdates());
    }
    for (const [channelId, upTo] of this.#toMark) {
      if (commands.some((c) => c.type === "markRead" && c.channelId === channelId)) continue;
      this.#toMark.delete(channelId);
      this.#marked.set(channelId, upTo);
      wanted.push({ type: "markRead", channelId, upTo });
    }
    for (const command of wanted) {
      const envelope: CommandEnvelope = { commandId: this.#newCommandId(), command };
      this.#texts.set(envelope.commandId, JSON.stringify(encodeCommandEnvelope(envelope)));
      this.#askedOf.set(envelope.commandId, this.#spaceOf);
      this.#set(sent(this.#state, envelope));
    }
  }

  /** The reads of version 5: folders, how a bot works, and notices. */
  #wantOfBots(commands: readonly Command[]): Command[] {
    const { draft, edit, savings, settings, folders, folderNotices, noticesBefore } = this.#state;
    const wanted: Command[] = [];
    if (noticesBefore !== null && !commands.some((c) => c.type === "readRemovedBotNotices")) wanted.push({ type: "readRemovedBotNotices", before: noticesBefore });
    for (const botId of this.#shownNotices.keys()) {
      const notice = noticeOf(this.#state, botId);
      if (notice === undefined || folderNotices.get(botId)?.asked === noticeKey(notice) || commands.some((c) => c.type === "readFolderNotices" && c.botId === botId)) continue;
      wanted.push({ type: "readFolderNotices", botId });
    }
    if (!canMakeBots(this.#state)) return wanted;
    const follows = draft?.follows ?? null;
    const isUnread = (botId: BotId) => {
      const read = settings.get(botId);
      return read === undefined || (read.stale && read.refusal === null);
    };
    // The conversation of a bot whose folder is gone says which one it was.
    const lost = this.#state.bots.filter((bot) => isWithoutFolder(bot) && hasEditPage(this.#state, bot) && this.#state.channels.some((c) => c.name === null && c.botIds[0] === bot.botId && this.#shownChannels.has(c.channelId)));
    const shown = [edit?.botId, ...this.#shownSettings.keys(), ...[...savings].map(([botId, { status }]) => (status === "unsure" ? botId : undefined)), ...lost.map((bot) => bot.botId)].filter((id) => id !== undefined && isUnread(id));
    for (const botId of new Set([follows, ...shown])) {
      if (botId == null || commands.some((c) => c.type === "readBotSettings" && c.botId === botId)) continue;
      wanted.push({ type: "readBotSettings", botId });
    }
    for (const path of this.#shownFolders.keys()) {
      const list = folders.get(path);
      if (list !== undefined && (!list.more || list.refused !== null)) continue;
      if (commands.some((c) => c.type === "readFolders" && (c.path ?? "") === path)) continue;
      const after = list?.folders.at(-1)?.name;
      wanted.push({ type: "readFolders", ...(path === "" ? {} : { path }), ...(after === undefined ? {} : { after }) });
    }
    return wanted;
  }

  /** The look that the page of updates wants as it opens. */
  #wantOfUpdates(): Command[] {
    if (!this.#shownUpdate.has("page")) return [];
    const { update } = this.#state;
    const ended = toTell(this.#state);
    // The page says that the last update was left, how it ended, or that this version is new. A look would take that away unread.
    if (updateView(update, false)?.is === "left") this.#looks = false;
    else if (ended !== null) {
      this.#set({ ...this.#state, update: { ...withSeen(update, ended), tells: ended } });
      this.#looks = false;
    } else if (update.now !== null && update.arrived) this.#looks = false;
    if (!this.#looks || !canUpdate(this.#state)) return [];
    this.#looks = false;
    return updatePresses(this.#state).includes("look") && !lookedJustNow(update, this.#now()) ? [{ type: "lookForUpdate" }] : [];
  }

  /** Takes one of the reads allowed after a loss. Out of them, the pump runs again when one is back. */
  #mayReread(): boolean {
    if (this.#rereads === 0) return false;
    this.#rereads--;
    const refill = () => {
      this.#refill = ++this.#rereads < REREADS ? this.#setTimer(refill, REREAD_REFILL_MS) : null;
      this.#pump();
    };
    this.#refill ??= this.#setTimer(refill, REREAD_REFILL_MS);
    return true;
  }

  #forget(commandId: CommandId): void {
    this.#texts.delete(commandId);
    this.#askedOf.delete(commandId);
    this.#busyTries.delete(commandId);
  }

  // The connection

  #connect(): void {
    this.#generation++;
    this.#set({ ...this.#state, status: "connecting" });
    if (this.#entry !== null && this.#asks) void this.#enter(this.#entry);
    else this.#open();
  }

  /** Asks the service about this device, and opens the socket unless it says that the device is not authorised. */
  async #enter(entry: Omit<EntryOptions, "link">): Promise<void> {
    const generation = this.#generation;
    const current = () => this.#running && generation === this.#generation;
    const knock = async () => (current() ? this.#knock(entry, current) : null);
    const { inTurn } = entry;
    const next = await (this.#link === null || inTurn === undefined ? knock() : inTurn(knock).catch(knock)); // refused a turn, it goes on without one
    if (next === null || !current()) return;
    if (next === "open") this.#open();
    else if (next === "again") this.#lost();
    else if (next === "name") {
      this.#disconnect();
      this.#set({ ...this.#state, entry: { step: "naming", name: entry.name } });
    } else this.#shutOut(next.why);
  }

  /**
   * What comes next: the socket, the same questions after a wait, the owner's name for this device, or nothing more.
   * Null once the connection is not `current`.
   */
  async #knock(entry: Omit<EntryOptions, "link">, current: () => boolean): Promise<"open" | "again" | "name" | { readonly why: Barred } | null> {
    const { door, key, kept } = entry;
    const session = judgeSession(await this.#ask(door, "/session", sessionBody(key)));
    if (!current()) return null;
    // The credential would be good for this page alone, and the link spent.
    if (session.is === "refused" && !kept) return { why: "notKept" };
    const link = this.#link;
    if (link === null) return session.is === "refused" ? session : "open"; // what is not known here, the socket finds out
    // Used now, it could be spent on a device that is in already.
    if (session.is === "unknown") return this.#notNow();
    if (session.is !== "refused") {
      this.#link = null;
      if (session.is === "in") {
        if (link.sent && link.name !== null) this.#say({ step: "paired", name: link.name });
        else this.#set({ ...this.#state, entry: { step: "alreadyIn" } });
      }
      return "open";
    }
    this.#dropAsked();
    // Let in, and not in: another tab's older credential came last, and this one asks again, by the same link. Or the
    // browser keeps none, or the device was removed at once.
    if (link.let > 0 && (session.why !== "notPaired" || link.let === PAIR_TRIES)) {
      this.#link = null;
      return session.why === "notPaired" ? { why: "notKept" } : session;
    }
    const body = pairBody(link, key, link.name ?? entry.name);
    if (body === null) {
      this.#link = null;
      return { why: "linkCut" };
    }
    // The owner takes the time they need, so another tab has its turn, and all of this is asked again after it.
    if (link.name === null) return "name";
    this.#link = { ...link, sent: true };
    if (this.#state.entry === null) this.#set({ ...this.#state, entry: { step: "pairing", name: link.name } });
    const paired = judgePair(await this.#ask(door, "/pair", body));
    if (!current()) return null;
    if (paired.is === "refused") {
      if (!canPass(paired.why)) this.#link = null;
      return paired;
    }
    if (paired.is === "in") {
      // Whether the browser holds a credential that is good, only the service can say.
      this.#link = { ...link, sent: true, let: link.let + 1 };
      return this.#knock(entry, current);
    }
    return this.#notNow();
  }

  /**
   * This device is not in, so what was asked for before the page loaded is of another time, or of another service at the
   * same address: the end of a tunnel can lead to one computer after the other. None of it goes to the service that the
   * link lets this device into, whichever tab asked for it. What the owner filled in stays, because it goes only when they press.
   */
  #dropAsked(): void {
    const { pending } = this.#state;
    if (pending.size > 0) {
      this.#set({ ...this.#state, pending: new Map(), making: null, channelActs: new Map() });
      for (const commandId of pending.keys()) this.#forget(commandId);
    }
    // Another tab may have asked since this one loaded.
    const { draft, asked } = decodeKept(this.#newBot.read());
    if (asked !== null) this.#newBot.force(encodeKept({ draft, asked: null }));
    this.#newChannel.force(null);
  }

  /** The service said nothing of this device: the page no longer says that it is being authorised, until it asks again. */
  #notNow(): "again" {
    if (this.#state.entry !== null) this.#set({ ...this.#state, entry: null });
    return "again";
  }

  /** What the door answers. Null when nothing came in time. */
  async #ask(door: Door, path: "/session" | "/pair", body: string): Promise<DoorAnswer | null> {
    const asking = new AbortController();
    this.#connecting = asking;
    const cancel = this.#timer(() => asking.abort(), CONNECT_TIMEOUT_MS);
    try {
      return await door.post(path, body, asking.signal);
    } catch {
      return null;
    } finally {
      cancel();
    }
  }

  /** Says for a moment that this device got in, while the space comes. */
  #say(entry: Entry): void {
    this.#set({ ...this.#state, entry });
    this.#saying = this.#setTimer(() => {
      this.#saying = null;
      this.#set({ ...this.#state, entry: null });
    }, ENTRY_SAID_MS);
  }

  /** This device is not authorised, or no longer: drops all this client holds of the space, and stops. */
  #shutOut(why: Barred, others: boolean | null = null): void {
    const lostText = hasUnsentText(this.#state) || [...this.#unsent].some((check) => check());
    this.stop();
    if (!canPass(why)) this.#link = null;
    for (const held of [this.#texts, this.#askedOf, this.#busyTries, this.#shownSettings, this.#shownChannels, this.#shownRequests, this.#shownFolders, this.#shownNotices, this.#marked, this.#toMark]) held.clear();
    this.#spaceOf = null;
    this.#newBot.force(null);
    this.#newChannel.force(null);
    if (this.#state.removed.length > 0) this.#keepRemoved([]);
    this.#state = shutOut(why, lostText, others); // `#set` would take a request that is gone for one that was answered
    this.#publish();
  }

  #open(): void {
    const generation = this.#generation;
    const current = () => this.#running && generation === this.#generation;
    this.#connectionTimer = this.#timer(() => this.#lost(), CONNECT_TIMEOUT_MS);
    this.#connecting = new AbortController();
    this.#transport
      .connect(
        {
          frame: (text) => {
            if (current()) this.#frame(text);
          },
          closed: (reason) => {
            if (current()) this.#lost(reason);
          },
        },
        this.#connecting.signal,
      )
      .then(
        (connection) => {
          if (!current()) {
            connection.close();
            return;
          }
          this.#connectionTimer?.();
          this.#connectionTimer = null;
          this.#connecting = null;
          this.#connection = connection;
          this.#asks = false;
          this.#heard();
          this.#make({ type: "hello", contractVersion: CONTRACT_VERSION });
        },
        () => {
          if (current()) this.#lost();
        },
      );
  }

  /** `run` unless the connection it was set on is gone by then. */
  #timer(run: () => void, ms: number): Cancel {
    const generation = this.#generation;
    return this.#setTimer(() => {
      if (this.#running && generation === this.#generation) run();
    }, ms);
  }

  /** Gives the connection up when a command is not answered in time. */
  #unanswered(): Cancel {
    return this.#timer(() => this.#silent(), Math.min(2 * this.#patience, PING_AFTER_MS + GIVE_UP_AFTER_MAX_MS));
  }

  /**
   * Something arrived: the quiet starts over. After `PING_AFTER_MS` of it the service is asked
   * whether it is there, and after `#patience` more the connection is lost. One ping waits at a
   * time, whatever else arrived since it was sent. A service older than the ping is not asked, and
   * its silence says nothing: only a command it does not answer does.
   */
  #heard(): void {
    this.#quiet?.();
    this.#quiet = null;
    if (this.#pinged !== null) {
      this.#pinged();
      this.#pinged = null;
      this.#prompt = true;
      this.#patience = GIVE_UP_AFTER_MS;
    }
    if (this.#welcomed && (this.#state.serviceVersion ?? 0) < PING_SINCE) return;
    this.#quiet = this.#timer(() => {
      this.#quiet = this.#timer(() => this.#silent(), this.#patience);
      if (!this.#welcomed) return;
      this.#pinged = this.#timer(() => (this.#pinged = null), GIVE_UP_AFTER_MS);
      if (!this.#reading((c) => c.type === "ping")) this.#make({ type: "ping" });
    }, PING_AFTER_MS);
  }

  #frame(text: string): void {
    this.#heard();
    let frame: ServiceFrame;
    try {
      frame = decodeServiceFrame(text);
    } catch {
      // What the frame changed is unknown: start over from a state read.
      this.#lost();
      return;
    }
    const at = Date.parse(frame.at);
    if (!Number.isNaN(at)) this.#ahead = this.#now() - at;
    if (!("commandId" in frame)) {
      const before = this.#state.owed;
      this.#set(received(this.#state, frame, this.#now()), "soon");
      if (this.#state.owed !== before || frame.event.type === "updateChanged") this.#pump();
      return;
    }
    const { commandId, reply } = frame;
    const command = this.#state.pending.get(commandId);
    const waiting = [...this.#inFlight.keys()];
    this.#inFlight.get(commandId)?.();
    this.#inFlight.delete(commandId);
    // The answers come in the order of the commands: those behind this one were held up by it.
    for (const later of waiting.slice(waiting.indexOf(commandId) + 1)) {
      this.#inFlight.get(later)?.();
      this.#inFlight.set(later, this.#unanswered());
    }
    if (command === undefined) return;
    if (command.type === "makeDeviceLink" && this.#linkAnswered(commandId, reply)) return;
    if (reply.type === "commandRejected" && reply.reason === "busy" && command.type !== "ping") {
      this.#busy(commandId, command);
      return;
    }
    if (command.type === "readState" && reply.type === "stateRead") this.#letGoOfOthers(); // before it is live, when all that waits goes
    this.#set(received(this.#state, frame, this.#now()));
    this.#forget(commandId);
    if (command.type === "hello") {
      if (this.#state.status === "outdated") {
        this.#disconnect();
        return;
      }
      if (reply.type !== "welcome") {
        this.#lost();
        return;
      }
      this.#welcomed = true;
      this.#heard(); // now it is known whether the service answers a ping
      this.#make({ type: "readState" });
      return;
    }
    if (command.type === "readState") {
      if (reply.type !== "stateRead") {
        this.#lost();
        return;
      }
      this.#connectionTimer ??= this.#timer(() => (this.#stable = true), STABLE_MS);
      if ((this.#state.serviceVersion ?? 0) < ABILITIES_SINCE) {
        // It would close the connection over a command it cannot read. One of version 5 that offers less is asked
        // again: it can have made the bot or the channel before, and then gives the answer it kept.
        for (const [asked, { type }] of this.#state.pending) {
          if (type !== "makeBot" && type !== "makeChannel" && type !== "editChannel") continue;
          this.#set(refused(this.#state, asked, "notOffered"));
          this.#forget(asked);
        }
      }
      this.#letGoOfUpdates();
    }
    this.#pump();
  }

  /**
   * A service that calls this browser something else than the one before is another, at the same address: another tab can have
   * paired with it meanwhile. What was asked on the space of that one ends here, and the owner has what they wrote back as not sent.
   */
  #letGoOfOthers(): void {
    const { clientId, pending } = this.#state;
    if (clientId === null) return;
    for (const [commandId, { type }] of pending) {
      if (type === "hello" || type === "readState" || type === "ping") continue; // of the connection, not of the space
      if ((this.#askedOf.get(commandId) ?? this.#adopt(commandId, type, clientId)) === clientId) continue;
      this.#set(refused(this.#state, commandId, "computerUnreachable"));
      this.#forget(commandId);
    }
    if (this.#spaceOf !== null && this.#spaceOf !== clientId) {
      this.#marked.clear();
      this.#toMark.clear();
    }
    this.#spaceOf = clientId;
  }

  /**
   * Nobody knows whom a command was asked of when an older version of the app kept it, or when it was made before any state was
   * read. It is of the first service that takes it. What is kept says so before the command goes, for the other tabs and for a
   * page that loads later. Returns whose it is: null when the browser keeps it no more, because another tab had the answer, or
   * let go of it.
   */
  #adopt(commandId: CommandId, type: Command["type"], clientId: ClientId): ClientId | null {
    if (type !== "makeBot" && type !== "makeChannel") {
      this.#askedOf.set(commandId, clientId); // only those two are kept
      return clientId;
    }
    const text = this.#texts.get(commandId);
    const isBot = type === "makeBot";
    const { draft, asked } = isBot ? decodeKept(this.#newBot.read()) : { draft: null, asked: decodeChannel(this.#newChannel.read()) };
    if (text === undefined || asked?.text !== text) return null;
    const of = asked.clientId ?? clientId;
    this.#askedOf.set(commandId, of);
    if (of !== clientId) return of; // another tab waits for that one's answer
    const kept = isBot ? this.#newBot : this.#newChannel;
    const encode = (request: Asked | null) => (isBot ? encodeKept({ draft, asked: request }) : encodeChannel(request));
    if (!kept.take(encode({ text, clientId: of }))) kept.take(encode(null)); // a full browser: rather not kept than kept for anyone
    return of;
  }

  /** What was asked of an update on an older connection, and is not to go on this one. */
  #letGoOfUpdates(): void {
    const isOld = (this.#state.serviceVersion ?? 0) < UPDATES_SINCE;
    for (const [commandId, { type }] of this.#state.pending) {
      const ofUpdates = type === "startUpdate" || type === "leaveUpdate" || type === "dismissUpdateNotice";
      // An older service would close the connection over a command it cannot read.
      if (!(ofUpdates && isOld) && !(type === "startUpdate" && this.#now() - this.#startedAt > START_LASTS_MS)) continue;
      this.#set(refused(this.#state, commandId, "computerUnreachable"));
      this.#forget(commandId);
    }
  }

  /** The service recorded nothing: the same envelope goes again after a wait, a few times. */
  #busy(commandId: CommandId, command: Command): void {
    const tries = (this.#busyTries.get(commandId) ?? 0) + 1;
    if (tries < BUSY_TRIES) {
      this.#busyTries.set(commandId, tries);
      const again = () => {
        this.#waiting.delete(commandId);
        this.#pump();
      };
      this.#waiting.set(commandId, this.#timer(again, this.#jitter(BUSY_FIRST_MS * 2 ** (tries - 1))));
      return;
    }
    this.#busyTries.delete(commandId);
    if (command.type === "hello" || command.type === "readState") {
      this.#lost();
      return;
    }
    if (command.type === "markRead") this.#marked.delete(command.channelId);
    this.#set(refused(this.#state, commandId, "busy")); // the owner may send it again: its text stays
    this.#pump();
  }

  /** Between half and all of `ms`, so clients that lost the service together do not return together. */
  readonly #jitter = (ms: number): number => ms / 2 + (this.#random() * ms) / 2;

  /** Nothing arrived for too long, as far as a page can tell. */
  #silent(): void {
    this.#lost("", true);
  }

  #lost(said = "", unheard = false): void {
    const reason = closeReason(said);
    if (reason === "deviceRemoved") {
      // Said on a connection that was live, so the list of devices is of now. One from before would say nothing.
      const { devices, clientId } = this.#state;
      this.#shutOut(reason, this.#welcomed && devices !== null ? devices.some((d) => d.clientId !== clientId) : null);
      return;
    }
    if (this.#connection === null) this.#asks = true;
    const silent = unheard || reason === "silent";
    // A connection cut for silence was not good because it lasted: the same slow frame would cut
    // the next one too, as soon and for ever. It was if a ping was answered on it in time.
    if (this.#stable && (!silent || this.#prompt)) this.#attempt = 0;
    if (silent) this.#patience = Math.min(2 * this.#patience, GIVE_UP_AFTER_MAX_MS);
    // One of the frames not answered is the one the service could not read. Which one is not known.
    const unread = reason === "undecodableFrame" ? [...this.#inFlight.keys()] : [];
    this.#disconnect(reason);
    let state = this.#state;
    for (const commandId of unread) {
      state = refused(state, commandId, "undecodable");
      this.#forget(commandId);
    }
    this.#set(state);
    const delay = Math.min(RECONNECT_MAX_MS, RECONNECT_FIRST_MS * 2 ** this.#attempt);
    this.#attempt++;
    this.#connectionTimer = this.#timer(() => {
      this.#connectionTimer = null;
      this.#connect();
    }, this.#jitter(delay));
  }

  #disconnect(reason: CloseReason | null = null): void {
    this.#generation++;
    this.#connecting?.abort();
    this.#connecting = null;
    this.#connection?.close();
    this.#connection = null;
    this.#welcomed = false;
    this.#connectionTimer?.();
    this.#connectionTimer = null;
    this.#quiet?.();
    this.#quiet = null;
    this.#pinged?.();
    this.#pinged = null;
    this.#stable = false;
    this.#prompt = false;
    for (const timers of [this.#inFlight, this.#waiting]) {
      for (const cancel of timers.values()) cancel();
      timers.clear();
    }
    const before = this.#state.pending;
    if (this.#shownUpdate.has("page") && this.#reading((c) => c.type === "lookForUpdate")) this.#looks = true;
    this.#set(disconnected(this.#state, reason, this.#now()));
    for (const commandId of before.keys()) if (!this.#state.pending.has(commandId)) this.#forget(commandId);
  }

  /** `soon`: the listeners hear of it with whatever else arrives in the next `PUBLISH_MS`. `isTyped`: the owner changed the draft of a bot. */
  #set(state: ClientState, when: "now" | "soon" = "now", isTyped = false): void {
    if (state === this.#state) return;
    for (const [requestId, { status }] of this.#state.answers) {
      // The answered request leaves, and what is below it moves up.
      if (status !== "failed" && !state.requests.some((r) => r.requestId === requestId)) this.#guard(requestId);
    }
    const { link, removed, draft, making, update, channelActs } = this.#state;
    this.#state = state;
    if (state.update.seen !== update.seen) this.#keepSeen(state.update.seen);
    if (state.update.now !== update.now) this.#timeChange();
    const channel = state.channelActs.get(null);
    const before = channelActs.get(null);
    if (channel !== before) this.#newChannel.write(encodeChannel(channel?.status === "sending" && channel.commandId !== null ? this.#asked(channel.commandId) : null), channel?.commandId !== before?.commandId);
    if (state.draft !== draft || state.making !== making) this.#newBot.write(this.#keptNewBot(state), isTyped || (state.making?.status === "sending" && state.making.commandId !== making?.commandId));
    if (state.removed !== removed && !(state.removed.length === 0 && removed.length === 0)) this.#keepRemoved(state.removed);
    const endsAt = (of: ClientState["link"]) => (of?.step === "open" ? of.endsAt : null);
    if (endsAt(state.link) !== endsAt(link)) {
      this.#linkTimer?.();
      this.#linkTimer = state.link?.step === "open" ? this.#setTimer(() => this.#set(linkTimeOver(this.#state)), Math.max(0, state.link.endsAt - this.#now())) : null;
    }
    const lostAt = nextLostAt(state, this.#now());
    if (lostAt !== (this.#lostAnswers?.at ?? null)) {
      this.#lostAnswers?.cancel();
      this.#lostAnswers = lostAt === null ? null : { at: lostAt, cancel: this.#setTimer(() => this.#lostTimeOver(), lostAt - this.#now()) };
    }
    if (when === "soon") {
      this.#publishing ??= this.#setTimer(() => this.#publish(), PUBLISH_MS);
      return;
    }
    this.#publish();
  }

  /** Tells when the change of version takes longer than it should. */
  #timeChange(): void {
    this.#changeTimer?.();
    const { now, late, since } = this.#state.update;
    if (now?.phase !== "changing" || late) this.#changeTimer = null;
    else this.#changeTimer = this.#setTimer(() => this.#set({ ...this.#state, update: { ...this.#state.update, late: true } }), Math.max(0, since + CHANGE_LATE_MS - this.#now()));
  }

  #lostTimeOver(): void {
    this.#set(settled(lostTimeOver(this.#state, this.#now()), this.#now()));
    this.#pump();
  }

  #publish(): void {
    this.#publishing?.();
    this.#publishing = null;
    for (const listener of this.#listeners) listener();
  }
}

/** A refusal that the same link gets past later: the space makes room, or the minute of too many tries ends. */
export const canPass = (why: Barred): boolean => why === "tooManyDevices" || why === "tooManyAttempts";

const KEPT_CHANNEL_VERSION = 1;

const encodeChannel = (asked: Asked | null): string | null => (asked === null ? null : JSON.stringify({ version: KEPT_CHANNEL_VERSION, asked }));

/** An older version of the app kept the command's text alone. */
function decodeChannel(text: string | null): Asked | null {
  if (text === null) return null;
  if (isRequest(text, "makeChannel")) return { text };
  try {
    const kept = JSON.parse(text) as { version?: unknown; asked?: unknown } | null;
    return kept?.version === KEPT_CHANNEL_VERSION ? readAsked(kept.asked) : null;
  } catch {
    return null;
  }
}

function isRequest(text: string, type: Command["type"]): boolean {
  try {
    return decodeCommandEnvelope(text).command.type === type;
  } catch {
    return false; // of another version of the app
  }
}

/** What a close says. A connection that just broke says nothing, and neither does text that is no reason. */
function closeReason(said: string): CloseReason | null {
  if (said === "") return null;
  try {
    return decodeCloseReason(said);
  } catch {
    return null;
  }
}

const wellFormed = ({ chosen, ownWords }: QuestionReply): QuestionReply => ({ chosen, ...(ownWords === undefined ? {} : { ownWords: ownWords.toWellFormed() }) });

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/**
 * Cuts a text into pieces of at most `TEXT_MAX` code points: at the last line break of the last
 * half of a piece, else at its last space, else between two characters as a reader sees them: a
 * letter keeps its marks, and an emoji its parts. Nothing is lost.
 */
export function splitText(text: string): string[] {
  if (codePoints(text) <= TEXT_MAX) return [text];
  const characters = Array.from(segmenter.segment(text), ({ segment }) => ({ segment, size: codePoints(segment) })).flatMap((c) => {
    if (c.size <= TEXT_MAX) return [c];
    // One character longer than a message (a letter under endless marks) is cut all the same.
    return Array.from(c.segment, (segment) => ({ segment, size: 1 }));
  });
  const pieces: string[] = [];
  let start = 0;
  while (start < characters.length) {
    let size = 0;
    let end = start;
    let line = 0;
    let space = 0;
    for (; end < characters.length; end++) {
      const { segment = "", size: more = 0 } = characters[end] ?? {};
      if (size + more > TEXT_MAX) break;
      size += more;
      if (size <= TEXT_MAX / 2) continue;
      if (segment.endsWith("\n")) line = end + 1;
      if (/\s$/u.test(segment)) space = end + 1;
    }
    const next = end === characters.length ? end : line || space || end;
    pieces.push(characters.slice(start, next).map((c) => c.segment).join(""));
    start = next;
  }
  return pieces;
}
