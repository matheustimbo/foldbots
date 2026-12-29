// An in-memory stand-in for the FoldBots service, for tests and development only. It speaks the
// contract as frames of text, so the app reads it with the same decoders it reads a socket with.
import {
  ApprovalToken,
  ClientId,
  CommandId,
  DeviceLinkCode,
  DeviceLinkId,
  MessageId,
  PersonId,
  Timestamp,
  decodeCommandEnvelope,
  encodeCloseReason,
  encodeServiceFrame,
  isBlank,
  BotId,
  ChannelId,
  FolderName,
  FolderNoticeId,
  FolderPath,
  SpaceId,
  type Ability,
  type Author,
  type AwayNotice,
  type Bot,
  type BotActivity,
  type BotRequest,
  type BotRequestId,
  type BotSettings,
  type Channel,
  type CloseReason,
  type Command,
  type CommandEnvelope,
  type CommandRejected,
  type CommandRejection,
  type Device,
  type DeviceLinkEnding,
  type EditBot,
  type EditChannel,
  type EndedRequest,
  type Event,
  type EventEnvelope,
  type FailureReason,
  type FolderNotice,
  type MakeBot,
  type MakeChannel,
  type Message,
  type RemovedBot,
  type RemovedBotNotice,
  type RemoveChannel,
  type Reply,
  type RequestPlace,
  type RequestReply,
  type RequestSummary,
  type Resolution,
  type ServiceFrame,
  type Space,
  type SpaceProfile,
} from "@foldbots/client-contract";
import { BOTS_MAX, CONVERSATIONS_MAX, sameName, type Work } from "../src/core/bots.ts";
import { CHANNEL_BOTS_MIN } from "../src/core/channels.ts";
import { isAtWork } from "../src/core/edit-bot.ts";
import { codePoints } from "../src/core/model.ts";
import type { Connection, Transport, TransportHandlers } from "../src/core/transport.ts";
import { BOTS_FOLDER, MockComputer } from "./computer.ts";
import { HERE, MockUpdater, updateOf, type UpdatePace, type UpdateSeed } from "./update.ts";

export interface MockSeed {
  readonly space: SpaceProfile;
  readonly bots: readonly Bot[];
  /** Each channel's last message comes from `messages`. */
  readonly channels: readonly Omit<Channel, "lastMessage">[];
  /** Oldest first. */
  readonly messages: readonly Message[];
  /** Open requests, oldest first. */
  readonly requests: readonly BotRequest[];
  readonly away: AwayNotice | null;
  /** The one added first first, this browser's among them. Without it, that one alone. */
  readonly devices?: readonly Device[];
  /** What each bot answers, streamed in pieces. */
  readonly replies?: Readonly<Record<string, ScriptedReplies>>;
  /** Where each bot works, by its id. */
  readonly folders?: Readonly<Record<string, string>>;
  /** Folders of the computer besides the example's. */
  readonly moreFolders?: readonly string[];
  /** The notices of each bot that were not dismissed, oldest first. */
  readonly notices?: Readonly<Record<string, readonly SeedNotice[]>>;
  /** The one removed first first. */
  readonly removedBots?: readonly Omit<RemovedBot, "folderNotice">[];
  /** Without it, whether there is a bot now. */
  readonly hadBots?: boolean;
  /** How a bot works, by its id. Without it, as the first one comes. */
  readonly works?: Readonly<Record<string, Work>>;
}

export type SeedNotice = Omit<FolderNotice, "waiting">;

export interface ScriptedReplies {
  readonly message?: string;
  readonly approved?: string;
  readonly refused?: string;
}

export interface MockOptions {
  /** Runs `run` after `ms`. Tests pass their own. */
  readonly schedule?: (run: () => void, ms: number) => void;
  readonly now?: () => Date;
  /** Pause between the pieces of a message being written, in ms. */
  readonly streamStepMs?: number;
  /** The parts of version 5 it does. */
  readonly abilities?: readonly Ability[];
  /** The contract version it speaks. As an older service, it says nothing that one does not know. */
  readonly version?: Version;
  /** How long a link for another device is open, in ms. */
  readonly linkLastsMs?: number;
  /** Where another device reaches it. */
  readonly address?: string;
  /** This browser's device was removed: its door is to say so too. */
  readonly onRemoved?: () => void;
  /** What it says of updates. With it the service speaks version 6, and updates from the app. */
  readonly update?: UpdateSeed;
  /** How long each part of an update takes. Without it a test moves it on. */
  readonly updatePace?: UpdatePace;
}
type Version = 2 | 3 | 4 | 5 | 6;

export const OWNER = PersonId("person-owner");
/** The client every connection of this mock belongs to. */
export const THIS_CLIENT = HERE.clientId;
/** Messages in a history page: the contract's most. */
export const PAGE = 16;
/** Requests in a page of those that ended: fewer than the contract's most, so a test reaches the second one. */
export const ENDED_PAGE = 4;
const COMMAND_ID_MIN = 22;
const OLDEST_VERSION = 2;
const SERVED_VERSION = 5;
export const SPACE = SpaceId("space-lume");
/** The removed bots a state tells of, and the notices of a page of older ones: fewer than the contract's most, so a test reaches the second page. */
export const REMOVED_BOTS = 2;
export const REMOVED_NOTICES_PAGE = 2;
/** The removed bots in a page of older ones: the contract's most is 20. */
export const REMOVED_BOTS_PAGE = 2;
/** The most messages that wait for a bot that is paused or out of reach, and the most notices of one bot (the contract's). */
export const WAITING_MAX = 256;
export const NOTICES_OF_A_BOT = 20;
/** All of version 5 that has to do with a bot. */
export const BOT_ABILITIES: readonly Ability[] = ["makeBots", "existingFolders", "editBots", "changeFolder", "pauseBots", "removeBots"];
/** The most devices a space has, and the most links made in a minute (the contract's). */
export const DEVICES_MAX = 32;
export const LINKS_A_MINUTE = 10;
export const LINK_LASTS_MS = 5 * 60_000;

interface Open {
  readonly handlers: TransportHandlers;
  greeted: boolean;
}

const kindOf = ({ detail }: BotRequest): NonNullable<RequestSummary["kind"]> => (detail.kind === "$unknown" ? { raw: String(detail.raw.kind) } : detail.kind);

const withoutTrouble = (bot: Bot): Bot => Object.fromEntries(Object.entries(bot).filter(([key]) => key !== "trouble")) as unknown as Bot;

export class MockService {
  readonly transport: Transport;
  /** Every command that arrived, in order. */
  readonly commands: CommandEnvelope[] = [];
  readonly #schedule: (run: () => void, ms: number) => void;
  readonly #now: () => Date;
  readonly #streamStepMs: number;
  readonly #replies: Readonly<Record<string, ScriptedReplies>>;
  readonly #space: SpaceProfile;
  readonly #open = new Set<Open>();
  readonly #applied = new Set<CommandId>();
  /** Messages refused for a full space, or for a bot with too many waiting. The service remembers the refusal under the id, room or not. */
  readonly #tooFull = new Map<CommandId, "spaceFull" | "waitingFull">();
  /** What each bot that cannot take it now was sent, in order. */
  readonly #queues = new Map<BotId, number>();
  readonly #works: Map<BotId, Work>;
  readonly #tokens = new Map<ApprovalToken, BotRequestId>();
  readonly #version: Version;
  readonly #linkLastsMs: number;
  readonly #address: string | undefined;
  readonly #onRemoved: () => void;
  #devices: readonly Device[];
  readonly #gone = new Set<ClientId>();
  /** The one link that is open, of whichever device. */
  #link: { readonly linkId: DeviceLinkId; readonly by: ClientId } | null = null;
  readonly #pastLinks = new Set<DeviceLinkId>();
  /** When each link was made, in ms. */
  #linksMade: readonly number[] = [];
  #abilities: readonly Ability[];
  readonly #spaces: readonly Space[];
  readonly #computer: MockComputer;
  /** What the computer does about versions, and what the other devices ask of it. */
  readonly updater: MockUpdater;
  /** What each command that made a bot or a channel was answered with. */
  readonly #made = new Map<CommandId, Reply>();
  /** Every notice that was not dismissed, oldest first. */
  readonly #notices = new Map<BotId, readonly SeedNotice[]>();
  readonly #dismissed = new Set<FolderNoticeId>();
  #removedBots: readonly Omit<RemovedBot, "folderNotice">[];
  #hadBots: boolean;
  #computerAway = false;
  /** The kinds of command that get no answer for now, and those that wait for one. */
  readonly #held = new Set<Command["type"]>();
  #waiting: readonly { readonly open: Open; readonly envelope: CommandEnvelope }[] = [];
  readonly #places = new Map<BotRequestId, RequestPlace>();
  /** In the order they were opened. */
  #ended: readonly EndedRequest[] = [];
  #seq = 1000n;
  #nextId = 1;
  #bots: readonly Bot[];
  #channels: readonly Channel[];
  #messages: readonly Message[];
  #requests: readonly BotRequest[];
  #away: AwayNotice | null;
  #loseNextReply: Command["type"] | "owners" | null = null;
  #refuseConnections = false;
  #turnsAway: CloseReason | null = null;
  #silent = false;
  #full = false;
  readonly #refusals: { reason: CommandRejection; type: Command["type"] | undefined; why: Why }[] = [];

  constructor(seed: MockSeed, options: MockOptions = {}) {
    this.#schedule = options.schedule ?? ((run, ms) => void setTimeout(run, ms));
    this.#now = options.now ?? (() => new Date());
    this.#streamStepMs = options.streamStepMs ?? 70;
    this.#version = options.version ?? (options.update === undefined ? SERVED_VERSION : 6);
    this.#linkLastsMs = options.linkLastsMs ?? LINK_LASTS_MS;
    this.#address = options.address;
    this.#onRemoved = options.onRemoved ?? (() => {});
    this.#devices = seed.devices ?? [{ clientId: THIS_CLIENT, name: "Este navegador", addedAt: this.#at(), lastSeenAt: this.#at(), way: "network", noticed: true, authorRemoved: false }];
    if (this.#version < 5) {
      this.#devices = this.#devices.map((d) => {
        const older = { ...d };
        delete older.authorRemoved;
        return older;
      });
    }
    this.#replies = seed.replies ?? {};
    this.#space = seed.space;
    this.#bots = seed.bots;
    this.#messages = seed.messages;
    this.#channels = seed.channels.map((c) => ({ ...c, lastMessage: previewOf(seed.messages.findLast((m) => m.channelId === c.channelId)) }));
    this.#requests = seed.requests;
    for (const { requestId, channelId, openedAt } of seed.requests) {
      this.#places.set(requestId, { after: seed.messages.findLast((m) => m.channelId === channelId && Date.parse(m.sentAt) <= Date.parse(openedAt))?.messageId ?? null });
    }
    this.#away = seed.away;
    this.#abilities = options.abilities ?? ["makeBots", "existingFolders", ...(options.update === undefined ? [] : ["updates" as const])];
    this.#spaces = [{ spaceId: SPACE, name: seed.space.name }];
    this.#computer = new MockComputer(seed.folders, seed.moreFolders);
    for (const [botId, notices] of Object.entries(seed.notices ?? {})) this.#notices.set(BotId(botId), notices);
    this.#works = new Map(Object.entries(seed.works ?? {}).map(([botId, work]) => [BotId(botId), work]));
    this.#removedBots = seed.removedBots ?? [];
    this.#hadBots = seed.hadBots ?? (seed.bots.length > 0 || this.#removedBots.length > 0);
    this.updater = new MockUpdater(options.update ?? updateOf("noUpdater", this.#now()), {
      me: { clientId: THIS_CLIENT, name: this.#devices.find((d) => d.clientId === THIS_CLIENT)?.name ?? "Este navegador" },
      now: this.#now,
      schedule: this.#schedule,
      pace: options.updatePace,
      computerAway: () => this.#computerAway,
      tell: (update) => {
        if (this.#version >= 6) this.emit({ type: "updateChanged", update });
      },
      stop: (stopped) => {
        this.#refuseConnections = stopped;
        if (stopped) this.restart();
      },
    });
    this.transport = { connect: (handlers) => this.#connect(handlers) };
  }

  // Trouble

  /** Ends every open connection, as a network drop would, or as the service does with a reason. */
  dropConnections(reason = ""): void {
    const open = [...this.#open];
    this.#open.clear();
    for (const { handlers } of open) handlers.closed(reason);
  }

  /** The service starts again: its links were in its memory alone, and nobody hears how the open one ended. */
  restart(): void {
    this.#link = null;
    this.#pastLinks.clear();
    this.#linksMade = [];
    this.dropConnections();
  }

  /** Refuses new connections until called with false. */
  refuseConnections(refuse: boolean): void {
    this.#refuseConnections = refuse;
  }

  /** Takes new connections and closes each at once with `reason`, until called with null. */
  turnAway(reason: CloseReason | null): void {
    this.#turnsAway = reason;
  }

  /** Nothing goes either way, and nobody is told: a network that went quiet. */
  goSilent(silent: boolean): void {
    this.#silent = silent;
  }

  /** The next command of a kind, or the next message or answer, is applied, then the connection drops before the client hears so. */
  loseNextReply(type?: Command["type"]): void {
    this.#loseNextReply = type ?? "owners";
  }

  /** Rejects the next command of a kind, or the next message or answer. Calls add up. */
  refuseNext(reason: CommandRejection, type?: Command["type"], why: Why = {}): void {
    this.#refusals.push({ reason, type, why });
  }

  /** It does other things from the next state read on, as one that started again with another way to run bots. */
  offer(abilities: readonly Ability[]): void {
    this.#abilities = abilities;
  }

  /** The commands of a kind wait from now on, as while the computer works. */
  hold(type: Command["type"]): void {
    this.#held.add(type);
  }

  /** Those that wait are done and get their answer, and the next ones do not wait. One whose connection ended is done too, and nobody hears so. */
  letGo(): void {
    this.#held.clear();
    const waiting = this.#waiting;
    this.#waiting = [];
    for (const { open, envelope } of waiting) this.#handle(open, envelope);
  }

  /** Those that wait were lost on the way: the service does none of them. The next ones do not wait. */
  loseHeld(): void {
    this.#held.clear();
    this.#waiting = [];
  }

  /** The computer the bots run on no longer answers the service, or does again. */
  loseComputer(away: boolean): void {
    this.#computerAway = away;
    if (this.#version >= 5) this.emit({ type: "computerChanged", computer: away ? "unreachable" : "reachable" });
    if (!away) for (const { botId } of this.#bots) this.#deliver(botId);
  }

  /** Sends text to every open connection, as it is. */
  sendText(text: string): void {
    for (const open of this.#open) this.#send(open, text);
  }

  /** Sends an event to every open connection, without the service taking part in it. */
  deliver(envelope: EventEnvelope): void {
    this.#sendAll(envelope);
  }

  /** An event the service records and every client misses. */
  lose(event: Event): EventEnvelope {
    this.#seq += 1n + BigInt(this.#nextId++ % 2); // seq may skip numbers
    this.#record(event);
    return { seq: this.#seq, at: this.#at(), event };
  }

  // What happens in the space

  /** Records an event and sends it with the next `seq`. */
  emit(event: Event): EventEnvelope {
    const envelope = this.lose(event);
    this.#sendAll(envelope);
    return envelope;
  }

  /** A whole message, with what it changes in its channel. */
  post(channelId: ChannelId, author: Author, text: string, extra: Partial<Message> = {}): Message {
    const message: Message = { messageId: this.#messageId(), channelId, author, sentAt: this.#at(), text, attachments: [], state: "complete", ...extra };
    this.emit({ type: "messageCreated", message });
    this.#settled(message);
    return message;
  }

  /** A bot writes `text` in pieces, one per word, then finishes, or fails before the end. */
  write(channelId: ChannelId, botId: BotId, text: string, { fails = null }: { fails?: FailureReason | null } = {}): void {
    const message: Message = { messageId: this.#messageId(), channelId, author: { kind: "bot", botId }, sentAt: this.#at(), text: "", attachments: [], state: "writing" };
    this.emit({ type: "messageCreated", message });
    this.#activity(botId, "writing");
    const { messageId } = message;
    /** It was not stopped meanwhile, nor its channel removed. */
    const goesOn = () => this.#messages.some((m) => m.messageId === messageId && m.state === "writing");
    const pieces = text.match(/\S+\s*/gu) ?? [];
    let offset = 0;
    pieces.forEach((piece, i) => {
      const at = offset;
      offset += codePoints(piece);
      this.#schedule(() => {
        if (goesOn()) this.emit({ type: "messageAppended", messageId, channelId, offset: at, text: piece });
      }, this.#streamStepMs * (i + 1));
    });
    const length = offset;
    this.#schedule(() => {
      if (!goesOn()) return;
      if (fails === null) this.emit({ type: "messageFinished", messageId, channelId, length });
      else this.fail(channelId, messageId, length, fails);
      this.#activity(botId, fails === null ? "done" : "error");
      this.#settled({ ...message, text });
    }, this.#streamStepMs * (pieces.length + 1));
  }

  /** The message being written stops. */
  fail(channelId: ChannelId, messageId: MessageId, length: number, reason: FailureReason): void {
    this.emit({ type: "messageFailed", messageId, channelId, length, ...(this.#version >= 3 ? { reason } : {}) });
  }

  /** The space fills up, or has room again. While it is full, the owner's messages are refused. */
  fill(full: boolean): void {
    this.emit({ type: "spaceFullChanged", full });
  }

  // The bots, as the owner or another device of theirs changes them

  get bots(): readonly Bot[] {
    return this.#bots;
  }

  /** A bot made on another device, with its conversation. One put in a folder that exists leaves a notice. */
  makeElsewhere(bot: Bot, channelId: ChannelId, notice?: SeedNotice): void {
    this.#join(bot, channelId, notice);
  }

  /** The bot leaves the space, and its conversation stays to be read. */
  removeBot(botId: BotId): void {
    const bot = this.#bots.find((b) => b.botId === botId);
    const channel = this.#channels.find((c) => c.name === null && c.botIds[0] === botId);
    if (bot === undefined || channel === undefined) return;
    const { name, job, look } = bot;
    this.#computer.leave(botId);
    this.#removedBots = [...this.#removedBots, { botId, name, look, ...(job === undefined ? {} : { job }), spaceId: SPACE, channelId: channel.channelId, removedAt: this.#at(), lastMessage: channel.lastMessage }];
    this.#stop(botId);
    const left = this.#channels.filter((c) => c.name !== null && c.botIds.includes(botId));
    this.emit({ type: "botRemoved", bot: this.#removed(botId) });
    for (const c of left) this.emit({ type: "channelChanged", channel: { ...c, botIds: c.botIds.filter((id) => id !== botId) } });
  }

  /** What the bot was doing ends: what it asked, and what it was writing. */
  #stop(botId: BotId): void {
    for (const { requestId } of this.#requests.filter((r) => r.botId === botId)) this.resolve(requestId, { by: "taskCancelled" });
    const writing = this.#messages.filter((m) => m.state === "writing" && m.author.kind === "bot" && m.author.botId === botId);
    for (const { channelId, messageId, text } of writing) this.fail(channelId, messageId, codePoints(text), "stopped");
  }

  /** The owner paused the bot, or resumed it, on this device or another. */
  setPaused(botId: BotId, paused: boolean): void {
    const bot = this.#bots.find((b) => b.botId === botId);
    if (bot === undefined) return;
    if (paused) this.#stop(botId);
    this.emit({ type: "botChanged", bot: this.#told({ ...bot, paused, activity: paused ? "paused" : "idle" }) });
    this.#deliver(botId);
  }

  /** As many messages wait for the bot as the service keeps, or `n` of them. */
  fillQueue(botId: BotId, n = WAITING_MAX): void {
    this.#queues.set(botId, n);
  }

  /** The bot's folder is gone, or back at the same place. */
  loseFolder(botId: BotId, gone = true): void {
    const bot = this.#bots.find((b) => b.botId === botId);
    if (bot === undefined) return;
    if (gone) this.#computer.loseFolder(botId);
    else this.#computer.returnFolder(botId);
    this.emit({ type: "botChanged", bot: this.#told({ ...withoutTrouble(bot), activity: "idle", ...(gone ? { trouble: "folderGone" as const } : {}) }) });
    this.#deliver(botId);
  }

  /** The bot takes no message now, and what it is sent waits. */
  #waits(botId: BotId): boolean {
    const bot = this.#bots.find((b) => b.botId === botId);
    return this.#computerAway || bot?.paused === true || bot?.trouble !== undefined;
  }

  /** The bot can work again: it answers what waited, once. */
  #deliver(botId: BotId): void {
    if (this.#waits(botId) || (this.#queues.get(botId) ?? 0) === 0) return;
    this.#queues.delete(botId);
    const channel = this.#channels.find((c) => c.name === null && c.botIds[0] === botId);
    if (channel !== undefined) this.#respond(channel.channelId, botId, this.#replies[botId]?.message);
  }

  /** The bot as the wire has it. */
  #told(bot: Bot): Bot {
    if (this.#version < 5) return bot;
    const folderNotice = this.#noticeOf(bot.botId);
    const told = { ...bot, spaceId: SPACE };
    delete told.folderNotice;
    return folderNotice === undefined ? told : { ...told, folderNotice };
  }

  #removed(botId: BotId): RemovedBot {
    const bot = this.#removedBots.find((b) => b.botId === botId);
    if (bot === undefined) throw new Error(`mock: ${botId} was not removed`);
    const folderNotice = this.#noticeOf(botId);
    return { ...bot, ...(folderNotice === undefined ? {} : { folderNotice }) };
  }

  /** The oldest notice of a bot, and how many wait behind it. */
  #noticeOf(botId: BotId): FolderNotice | undefined {
    const all = this.#notices.get(botId) ?? [];
    return all[0] && { ...all[0], waiting: all.length - 1 };
  }

  /** The notices of the bots removed before those that a state tells of. */
  #olderNotices(): readonly RemovedBotNotice[] {
    return this.#removedBots.slice(0, -REMOVED_BOTS).flatMap(({ botId, name, job, look }) => {
      const notice = this.#noticeOf(botId);
      return notice === undefined ? [] : [{ bot: { botId, name, look, ...(job === undefined ? {} : { job }) }, notice }];
    });
  }

  #join(bot: Bot, channelId: ChannelId, notice?: SeedNotice): void {
    if (notice !== undefined) this.#notices.set(bot.botId, [...(this.#notices.get(bot.botId) ?? []), notice]);
    this.emit({ type: "botChanged", bot: this.#told(bot) });
    this.emit({ type: "channelChanged", channel: { channelId, name: null, botIds: [bot.botId], unread: 0, readUpTo: null, lastMessage: null, spaceId: SPACE } });
  }

  #makeBot({ name, job, look, folder, spaceId, acts, publishes, strength, role }: MakeBot): Reply {
    if (isBlank(name) || isBlank(job)) return rejected("invalid");
    if (spaceId !== SPACE) return rejected("notFound");
    const lists = (ability: Ability) => this.#abilities.includes(ability);
    if ((folder.kind === "use" && !lists("existingFolders")) || (acts === "asksFirst" && !lists("asksFirst")) || (publishes === "onItsOwn" && !lists("publishOnItsOwn"))) return rejected("notOffered");
    if (this.#bots.length >= BOTS_MAX || this.#channels.length >= CONVERSATIONS_MAX) return rejected("tooMany");
    const taken = this.#nameTaken(name);
    if (taken !== null) return taken;
    if (this.#computerAway) return rejected("computerUnreachable");
    const placed = this.#computer.place(folder);
    if (!("path" in placed)) return rejected("folderRefused", placed);
    const botId = BotId(`bot-mock-${this.#nextId++}`);
    const channelId = ChannelId(`channel-${botId}`);
    placed.settle(botId);
    this.#works.set(botId, { strength, acts, publishes });
    const notice = folder.kind === "use" ? this.#notice(placed.path) : undefined;
    this.#join({ botId, name, job, look, role: role ?? job, pinned: false, activity: "idle" }, channelId, notice);
    return { type: "botMade", botId, channelId, folder: placed.path };
  }

  /** What stops a name, for a new bot or for one there is. */
  #nameTaken(name: string, own?: BotId): Reply | null {
    const holder = this.#bots.find((b) => b.botId !== own && sameName(b.name, name));
    if (holder !== undefined) return rejected("nameTaken", { botId: holder.botId });
    return [...this.#channels, ...this.#spaces].some((c) => c.name !== null && sameName(c.name, name)) ? rejected("nameTaken") : null;
  }

  #notice(path: string): SeedNotice {
    return { noticeId: FolderNoticeId(`notice-mock-${this.#nextId++}`), clientId: THIS_CLIENT, deviceName: "Este navegador", folderName: FolderName(path.split("/").at(-1) ?? ""), at: this.#at() };
  }

  /** All of it or none. */
  #editBot(command: EditBot): Reply {
    const { botId, name, job, look, folder, acts, publishes, strength } = command;
    const parts = [name, job, look, acts, publishes, strength];
    const lists = (ability: Ability) => this.#abilities.includes(ability);
    const bot = this.#bots.find((b) => b.botId === botId);
    const isOffered = (parts.every((p) => p === undefined) || lists("editBots")) && (folder === undefined || lists("changeFolder")) && (folder?.kind !== "use" || lists("existingFolders"));
    if (!isOffered || (acts === "asksFirst" && !lists("asksFirst")) || (publishes === "onItsOwn" && !lists("publishOnItsOwn"))) return rejected("notOffered");
    if (bot === undefined) return rejected("notFound");
    if (bot.madeInFile === true) return rejected("madeInFile");
    if ([...parts, folder].every((p) => p === undefined) || [name, job].some((text) => text !== undefined && isBlank(text))) return rejected("invalid");
    if (isAtWork(bot) && [folder, acts, strength].some((p) => p !== undefined)) return rejected("botWorking");
    const taken = name === undefined ? null : this.#nameTaken(name, botId);
    if (taken !== null) return taken;
    if (this.#computerAway && (folder !== undefined || publishes !== undefined)) return rejected("computerUnreachable");
    let moved = bot;
    if (folder !== undefined) {
      if (folder.kind === "use" && (this.#notices.get(botId)?.length ?? 0) >= NOTICES_OF_A_BOT) return rejected("noticesFull");
      const placed = this.#computer.place(folder);
      if (!("path" in placed)) return rejected("folderRefused", placed);
      placed.settle(botId);
      if (folder.kind === "use") this.#notices.set(botId, [...(this.#notices.get(botId) ?? []), this.#notice(placed.path)]);
      moved = withoutTrouble(bot);
    }
    const now = this.#workOf(botId);
    this.#works.set(botId, { strength: strength ?? now.strength, acts: acts ?? now.acts, publishes: publishes ?? now.publishes });
    this.emit({ type: "botChanged", bot: this.#told({ ...moved, ...(name === undefined ? {} : { name }), ...(job === undefined ? {} : { job }), ...(look === undefined ? {} : { look }) }) });
    this.#deliver(botId);
    return accepted;
  }

  /** The commands of version 5 on a bot there is. */
  #onBot(command: Extract<Command, { type: "editBot" | "pauseBot" | "resumeBot" | "removeBot" | "readRemovedBots" }>): Reply {
    if (command.type === "editBot") return this.#editBot(command);
    const isPause = command.type === "pauseBot" || command.type === "resumeBot";
    if (!this.#abilities.includes(isPause ? "pauseBots" : "removeBots")) return rejected("notOffered");
    if (command.type === "readRemovedBots") {
      const end = command.before === undefined ? this.#removedBots.length : this.#removedBots.findIndex((b) => b.botId === command.before);
      if (end < 0) return rejected("notFound");
      const start = Math.max(0, end - REMOVED_BOTS_PAGE);
      return { type: "removedBotsRead", position: this.#seq, removedBots: this.#removedBots.slice(start, end).map((b) => this.#removed(b.botId)), hasOlder: start > 0 };
    }
    const { botId } = command;
    const bot = this.#bots.find((b) => b.botId === botId);
    if (command.type === "removeBot") {
      if (this.#removedBots.some((b) => b.botId === botId)) return { type: "commandAccepted", alreadyApplied: true };
      if (bot === undefined) return rejected("notFound");
      if (bot.madeInFile === true) return rejected("madeInFile");
      if (this.#computerAway) return rejected("computerUnreachable");
      this.removeBot(botId);
      return accepted;
    }
    if (bot === undefined) return rejected("notFound");
    const paused = command.type === "pauseBot";
    if ((bot.paused === true) === paused) return { type: "commandAccepted", alreadyApplied: true };
    this.setPaused(botId, paused);
    return accepted;
  }

  #noticeBots(notices: Extract<Command, { type: "noticeBots" }>["notices"]): Reply {
    if (notices.length === 0 || new Set(notices.map((n) => n.botId)).size < notices.length) return rejected("invalid");
    const isBot = (id: BotId) => [...this.#bots, ...this.#removedBots].some((b) => b.botId === id);
    if (!notices.every((n) => isBot(n.botId))) return rejected("notFound");
    const shown = notices.filter(({ botId, noticeId }) => this.#noticeOf(botId)?.noticeId === noticeId);
    if (shown.some(({ botId }) => this.#noticeOf(botId)?.clientId === THIS_CLIENT)) return rejected("invalid");
    for (const { botId, noticeId } of shown) this.dismissNotice(botId, noticeId);
    return shown.length === 0 ? { type: "commandAccepted", alreadyApplied: true } : accepted;
  }

  /** The owner dismissed the notice shown of a bot, on this device or another. */
  dismissNotice(botId: BotId, noticeId: FolderNoticeId): void {
    this.#dismissed.add(noticeId);
    this.#notices.set(botId, (this.#notices.get(botId) ?? []).filter((n) => n.noticeId !== noticeId));
    const bot = this.#bots.find((b) => b.botId === botId);
    if (bot !== undefined) this.emit({ type: "botChanged", bot: this.#told(bot) });
    else this.emit({ type: "botRemoved", bot: this.#removed(botId) });
  }

  /** Whether the owner dismissed it. */
  dismissed(noticeId: FolderNoticeId): boolean {
    return this.#dismissed.has(noticeId);
  }

  // The channels

  #onChannels(command: MakeChannel | EditChannel | RemoveChannel): Reply {
    if (!this.#abilities.includes("channels")) return rejected("notOffered");
    if (command.type === "makeChannel") {
      const { spaceId, name, botIds } = command;
      const wrong = spaceId === SPACE ? this.#wrongChannel(null, name, botIds) : "notFound";
      if (wrong !== null) return rejected(wrong);
      if (this.#channels.length >= CONVERSATIONS_MAX) return rejected("tooMany");
      const channelId = ChannelId(`channel-mock-${this.#nextId++}`);
      this.emit({ type: "channelChanged", channel: { channelId, name, botIds, unread: 0, readUpTo: null, lastMessage: null, spaceId: SPACE } });
      return { type: "channelMade", channelId };
    }
    const channel = this.#channels.find((c) => c.channelId === command.channelId);
    if (channel === undefined) return rejected("notFound");
    if (channel.name === null) return rejected("invalid");
    if (command.type === "removeChannel") {
      this.removeChannel(channel.channelId);
      return accepted;
    }
    const { name, botIds } = command;
    const wrong = name === undefined && botIds === undefined ? "invalid" : this.#wrongChannel(channel, name, botIds);
    if (wrong !== null) return rejected(wrong);
    this.#stopIn(channel, channel.botIds.filter((id) => botIds?.includes(id) === false));
    const { lastMessage } = this.#channels.find((c) => c === channel || c.channelId === channel.channelId) ?? channel;
    this.emit({ type: "channelChanged", channel: { ...channel, lastMessage, name: name ?? channel.name, botIds: botIds ?? channel.botIds, spaceId: SPACE } });
    return accepted;
  }

  #wrongChannel(channel: Channel | null, name: string | undefined, botIds: readonly BotId[] | undefined): CommandRejection | null {
    if (name !== undefined && isBlank(name)) return "invalid";
    if (botIds !== undefined && (botIds.length < CHANNEL_BOTS_MIN || new Set(botIds).size < botIds.length)) return "invalid";
    if (botIds?.some((id) => !this.#bots.some((b) => b.botId === id)) === true) return "notFound";
    return name !== undefined && this.#channels.some((c) => c !== channel && c.name !== null && sameName(c.name, name)) ? "nameTaken" : null;
  }

  /** The channel goes with its history, on this device or another. */
  removeChannel(channelId: ChannelId): void {
    const channel = this.#channels.find((c) => c.channelId === channelId);
    if (channel === undefined) return;
    this.#stopIn(channel, channel.botIds);
    this.emit({ type: "channelRemoved", channelId });
  }

  /** What these bots asked and were writing in the channel ends. */
  #stopIn({ channelId }: Channel, botIds: readonly BotId[]): void {
    const stops = (botId: BotId) => botIds.includes(botId);
    for (const { requestId } of this.#requests.filter((r) => r.channelId === channelId && stops(r.botId))) this.resolve(requestId, { by: "taskCancelled" });
    for (const { messageId, author, text } of this.#messages.filter((m) => m.channelId === channelId && m.state === "writing")) {
      if (author.kind === "bot" && stops(author.botId)) this.fail(channelId, messageId, codePoints(text), "stopped");
    }
  }

  ask(request: BotRequest): void {
    this.#requests = [...this.#requests, request];
    this.#places.set(request.requestId, { after: this.#messages.findLast((m) => m.channelId === request.channelId)?.messageId ?? null });
    this.emit({ type: "botRequestOpened", request: this.#summary(request) });
  }

  resolve(requestId: BotRequestId, resolution: Resolution): void {
    const request = this.#requests.find((r) => r.requestId === requestId);
    if (request) this.emit({ type: "botRequestResolved", requestId, channelId: request.channelId, resolution });
  }

  // The owner's devices, as others change them

  get devices(): readonly Device[] {
    return this.#devices;
  }

  /** A device comes in by the open link, or by a link of `by`. Null is the computer's own command. Returns its id. */
  letIn(name: string, by: ClientId | null = this.#link?.by ?? null): ClientId {
    const clientId = ClientId(`client-mock-${this.#nextId++}`);
    this.#list([...this.#devices, { clientId, name, addedAt: this.#at(), lastSeenAt: this.#at(), way: "network", noticed: false, ...(by === null ? {} : { addedBy: by }), ...this.#authorLeft(false) }]);
    if (this.#link !== null && this.#link.by === by) this.#endLink({ how: "used", clientId });
    return clientId;
  }

  /** One of the list is authorised again, by the open link. */
  letInAgain(clientId: ClientId): void {
    this.#endLink({ how: "used", clientId });
  }

  /** Another device makes a link, which ends the one that is open. */
  linkElsewhere(by: ClientId): void {
    this.#endLink({ how: "replaced" });
    this.#link = { linkId: DeviceLinkId(`link-mock-${this.#nextId++}`), by };
  }

  /** A device leaves, whoever removed it. Those it let in pass to its author. */
  removeDevice(clientId: ClientId): void {
    const gone = this.#devices.find((d) => d.clientId === clientId);
    if (gone === undefined) return;
    this.#gone.add(clientId);
    this.#list(
      this.#devices
        .filter((d) => d !== gone)
        .map((d) => {
          const { addedBy, ...orphan } = d;
          if (addedBy !== clientId) return d;
          return { ...orphan, ...(gone.addedBy === undefined ? {} : { addedBy: gone.addedBy }), ...this.#authorLeft(true) };
        }),
    );
    if (this.#link?.by === clientId) this.#endLink({ how: "cancelled" });
    if (clientId !== THIS_CLIENT) return;
    this.#onRemoved();
    queueMicrotask(() => this.dropConnections("deviceRemoved"));
  }

  noticeDevice(clientId: ClientId): void {
    this.#list(this.#devices.map((d) => (d.clientId === clientId ? { ...d, noticed: true } : d)));
  }

  /** Whether the device that let one in left, which a service before version 5 does not say. */
  #authorLeft(left: boolean): Pick<Device, "authorRemoved"> {
    return this.#version >= 5 ? { authorRemoved: left } : {};
  }

  #list(devices: readonly Device[]): void {
    this.emit({ type: "devicesChanged", devices });
  }

  #endLink(ending: DeviceLinkEnding): void {
    if (this.#link === null) return;
    const { linkId } = this.#link;
    this.#link = null;
    this.#pastLinks.add(linkId);
    this.emit({ type: "deviceLinkEnded", linkId, ending });
  }

  #makeLink(): Reply {
    const now = this.#now().getTime();
    if (this.#devices.length >= DEVICES_MAX) return rejected("tooManyDevices");
    this.#linksMade = this.#linksMade.filter((at) => now - at < 60_000);
    if (this.#linksMade.length >= LINKS_A_MINUTE) return rejected("busy");
    this.#linksMade = [...this.#linksMade, now];
    this.#endLink({ how: "replaced" });
    const link = { linkId: DeviceLinkId(`link-mock-${this.#nextId}`), by: THIS_CLIENT };
    this.#link = link;
    this.#schedule(() => {
      if (this.#link === link) this.#endLink({ how: "expired" });
    }, this.#linkLastsMs);
    const code = DeviceLinkCode(`mock${this.#nextId++}`.padEnd(22, "LinkOfThisMock"));
    return { type: "deviceLinkMade", linkId: link.linkId, code, endsAt: Timestamp(new Date(now + this.#linkLastsMs).toISOString()), ...(this.#address === undefined ? {} : { address: this.#address }) };
  }

  // What the service saw

  get seq(): bigint {
    return this.#seq;
  }

  /** The commands of one kind that arrived. */
  received<T extends Command["type"]>(type: T): Extract<Command, { type: T }>[] {
    return this.commands.flatMap(({ command }) => (command.type === type ? [command as Extract<Command, { type: T }>] : []));
  }

  receivedCount(commandId: CommandId): number {
    return this.commands.filter((c) => c.commandId === commandId).length;
  }

  applied(commandId: CommandId): boolean {
    return this.#applied.has(commandId);
  }

  /** What it answers to a command that no client of this browser sent. */
  asks(command: Command): Reply {
    return this.#apply({ handlers: { frame: () => {}, closed: () => {} }, greeted: true }, CommandId(crypto.randomUUID()), command);
  }

  /** It remembers no command for ever: after this, one that is sent again is a new one. */
  forgetAnswers(): void {
    this.#made.clear();
    this.#applied.clear();
  }

  /** The text of every message in a channel. */
  texts(channelId: ChannelId): string[] {
    return this.#messages.filter((m) => m.channelId === channelId).map((m) => m.text);
  }

  // Connections

  async #connect(handlers: TransportHandlers): Promise<Connection> {
    await Promise.resolve();
    if (this.#refuseConnections) throw new Error("mock: connection refused");
    const open: Open = { handlers, greeted: false };
    this.#open.add(open);
    if (this.#turnsAway !== null) this.#end(open, encodeCloseReason(this.#turnsAway));
    return {
      send: (text) => {
        queueMicrotask(() => {
          if (this.#open.has(open) && !this.#silent) this.#receive(open, text);
        });
      },
      close: () => {
        this.#open.delete(open);
      },
    };
  }

  #send(open: Open, text: string): void {
    queueMicrotask(() => {
      if (this.#open.has(open) && !this.#silent) open.handlers.frame(text);
    });
  }

  #sendAll(frame: ServiceFrame): void {
    const text = JSON.stringify(encodeServiceFrame(frame));
    for (const open of this.#open) if (open.greeted) this.#send(open, text);
  }

  #end(open: Open, reason: string): void {
    queueMicrotask(() => {
      if (this.#open.delete(open)) open.handlers.closed(reason);
    });
  }

  #receive(open: Open, text: string): void {
    let envelope: CommandEnvelope;
    try {
      envelope = decodeCommandEnvelope(text);
    } catch {
      this.#end(open, "undecodableFrame" satisfies CloseReason);
      return;
    }
    this.commands.push(envelope);
    if (this.#held.has(envelope.command.type)) this.#waiting = [...this.#waiting, { open, envelope }];
    else this.#handle(open, envelope);
  }

  #handle(open: Open, { commandId, command }: CommandEnvelope): void {
    const owners = command.type === "postMessage" || command.type === "answerBotRequest";
    const reply = this.#answer(open, commandId, command, owners);
    if (this.#loseNextReply === command.type || (owners && this.#loseNextReply === "owners")) {
      this.#loseNextReply = null;
      this.#end(open, "");
      return;
    }
    this.#send(open, JSON.stringify(encodeServiceFrame({ commandId, at: this.#at(), reply })));
    if (reply.type === "commandRejected" && reply.reason === "unsupportedVersion") this.#end(open, "unsupportedVersion" satisfies CloseReason);
  }

  #answer(open: Open, commandId: CommandId, command: Command, owners: boolean): Reply {
    if (commandId.length < COMMAND_ID_MIN) return rejected("invalid");
    if (command.type !== "hello" && !open.greeted) return rejected("helloFirst");
    if (this.#applied.has(commandId)) return { type: "commandAccepted", alreadyApplied: true };
    const full = this.#tooFull.get(commandId);
    if (full !== undefined) return rejected(full);
    const made = this.#made.get(commandId);
    if (made !== undefined) return made;
    const at = this.#refusals.findIndex((r) => (r.type === undefined ? owners : r.type === command.type));
    const [refusal] = at < 0 ? [] : this.#refusals.splice(at, 1);
    if (refusal !== undefined) return rejected(refusal.reason, refusal.why);
    const reply = this.#apply(open, commandId, command);
    if (command.type === "makeBot" || command.type === "makeChannel") this.#made.set(commandId, reply);
    if (command.type !== "ping" && ["commandAccepted", "devicesRemoved", "deviceLinkMade"].includes(reply.type)) this.#applied.add(commandId);
    return reply;
  }

  #apply(open: Open, commandId: CommandId, command: Command): Reply {
    switch (command.type) {
      case "hello":
        if (command.contractVersion < OLDEST_VERSION) return rejected("unsupportedVersion");
        open.greeted = true;
        return { type: "welcome", contractVersion: this.#version, oldestContractVersion: OLDEST_VERSION, clientId: THIS_CLIENT };
      case "ping":
        return this.#version >= 3 ? accepted : rejected("unknownCommand");
      case "readState":
        return {
          type: "stateRead",
          position: this.#seq,
          space: this.#space,
          owner: OWNER,
          bots: this.#bots.map((b) => this.#told(b)),
          channels: this.#channels,
          requests: this.#requests.map((r) => this.#summary(r)),
          away: this.#away,
          ...(this.#version >= 3 ? { spaceFull: this.#full } : {}),
          ...(this.#version >= 4 ? { devices: this.#devices, ...(this.#link?.by === THIS_CLIENT ? { openLinkId: this.#link.linkId } : {}) } : {}),
          ...(this.#version >= 5 ? this.#five() : {}),
          ...(this.#version >= 6 ? { update: this.updater.update } : {}),
        };
      case "readMessages": {
        const { channelId, before } = command;
        if (![...this.#channels, ...this.#removedBots].some((c) => c.channelId === channelId)) return rejected("notFound");
        const all = this.#messages.filter((m) => m.channelId === channelId);
        const end = before === undefined ? all.length : all.findIndex((m) => m.messageId === before);
        if (end < 0) return rejected("notFound");
        const start = Math.max(0, end - PAGE);
        const messages = all.slice(start, end);
        const gone = this.#removedBots.filter((b) => messages.some((m) => m.author.kind === "bot" && m.author.botId === b.botId));
        const faces = gone.map(({ botId, name, job, look }) => ({ botId, name, look, ...(job === undefined ? {} : { job }) }));
        return { type: "messagesRead", position: this.#seq, channelId, messages, hasOlder: start > 0, ...(this.#version >= 5 && faces.length > 0 ? { removedBots: faces } : {}) };
      }
      case "readEndedRequests": {
        if (this.#version < 3) return rejected("unknownCommand");
        const { channelId, before } = command;
        const all = this.#ended.filter((e) => e.request.channelId === channelId);
        const end = before === undefined ? all.length : all.findIndex((e) => e.request.requestId === before);
        if (end < 0 || !this.#channels.some((c) => c.channelId === channelId)) return rejected("notFound");
        const start = Math.max(0, end - ENDED_PAGE);
        return { type: "endedRequestsRead", position: this.#seq, channelId, requests: all.slice(start, end), hasOlder: start > 0 };
      }
      case "readRequest": {
        const request = this.#requests.find((r) => r.requestId === command.requestId);
        if (request === undefined) return rejected(this.#hasEnded(command.requestId) ? "requestEnded" : "notFound");
        const approvalToken = ApprovalToken(`token-of-one-read-${String(this.#nextId++).padStart(8, "0")}`);
        this.#tokens.set(approvalToken, request.requestId);
        return { type: "requestRead", request, approvalToken };
      }
      case "postMessage": {
        const channel = this.#channels.find((c) => c.channelId === command.channelId);
        if (channel === undefined) return rejected("notFound");
        if (isBlank(command.text) && command.attachments.length === 0) return rejected("invalid");
        if (this.#full && this.#version >= 3) {
          this.#tooFull.set(commandId, "spaceFull");
          return rejected("spaceFull");
        }
        const waiting = channel.botIds.filter((id) => this.#waits(id));
        if (this.#version >= 5 && waiting.some((id) => (this.#queues.get(id) ?? 0) >= WAITING_MAX)) {
          this.#tooFull.set(commandId, "waitingFull");
          return rejected("waitingFull");
        }
        for (const id of waiting) this.#queues.set(id, (this.#queues.get(id) ?? 0) + 1);
        this.post(channel.channelId, { kind: "person", personId: OWNER }, command.text, { commandId });
        const botId = channel.botIds[0];
        if (botId !== undefined && !waiting.includes(botId)) this.#respond(channel.channelId, botId, this.#replies[botId]?.message);
        return accepted;
      }
      case "markRead": {
        const channel = this.#channels.find((c) => c.channelId === command.channelId);
        const all = this.#messages.filter((m) => m.channelId === command.channelId);
        const at = all.findIndex((m) => m.messageId === command.upTo);
        if (channel === undefined || at < 0) return rejected("notFound");
        const unread = Math.min(channel.unread, all.slice(at + 1).filter((m) => m.author.kind === "bot" && m.state !== "writing").length);
        this.emit({ type: "unreadChanged", channelId: command.channelId, unread, readUpTo: command.upTo });
        return accepted;
      }
      case "answerBotRequest":
        return this.#answerRequest(command.requestId, command.reply);
      case "dismissAway":
        if (this.#away?.since !== command.since) return rejected("notFound");
        this.emit({ type: "awayDismissed", since: command.since });
        return accepted;
      case "renameBot": {
        const bot = this.#bots.find((b) => b.botId === command.botId);
        if (bot === undefined) return rejected("notFound");
        this.emit({ type: "botChanged", bot: { ...bot, name: command.name } });
        return accepted;
      }
      case "removeDevice":
      case "noticeDevice":
      case "makeDeviceLink":
      case "endDeviceLink":
        return this.#version >= 4 ? this.#onDevices(command) : rejected("unknownCommand");
      case "readFolders":
      case "makeBot":
      case "readBotSettings":
      case "noticeBots":
      case "readFolderNotices":
      case "readRemovedBotNotices":
        return this.#version >= 5 ? this.#onBots(command) : rejected("unknownCommand");
      case "makeChannel":
      case "editChannel":
      case "removeChannel":
        return this.#version >= 5 ? this.#onChannels(command) : rejected("unknownCommand");
      case "editBot":
      case "pauseBot":
      case "resumeBot":
      case "removeBot":
      case "readRemovedBots":
        return this.#version >= 5 ? this.#onBot(command) : rejected("unknownCommand");
      case "makeSpace":
      case "renameSpace":
      case "removeSpace":
        return rejected(this.#version >= 5 ? "notOffered" : "unknownCommand");
      case "lookForUpdate":
      case "startUpdate":
      case "leaveUpdate":
        if (this.#version < 6) return rejected("unknownCommand");
        return this.#abilities.includes("updates") ? this.updater.answer(command) : rejected("notOffered");
      case "dismissUpdateNotice":
        return this.#version >= 6 ? this.updater.answer(command) : rejected("unknownCommand");
      case "readTasks":
      case "readTask":
      case "cancelTask":
        return rejected(this.#version >= 7 ? "notOffered" : "unknownCommand");
      case "readRoutines":
      case "readRoutineRuns":
      case "createRoutine":
      case "changeRoutine":
      case "pauseRoutine":
      case "resumeRoutine":
      case "runRoutine":
      case "removeRoutine":
      case "dismissRoutineNotice":
        return rejected(this.#version >= 8 ? "notOffered" : "unknownCommand");
      case "readMessageFiles": // of version 9, and this service is older
      case "answerAuthorization":
      case "$unknown":
        return rejected("unknownCommand");
    }
  }

  /** What a state of version 5 has besides. */
  #five() {
    const older = this.#olderNotices();
    return {
      spaces: this.#spaces,
      removedBots: this.#removedBots.slice(-REMOVED_BOTS).map((b) => this.#removed(b.botId)),
      olderRemovedBots: this.#removedBots.length > REMOVED_BOTS,
      removedBotNotices: older.slice(-REMOVED_NOTICES_PAGE),
      olderRemovedBotNotices: older.length > REMOVED_NOTICES_PAGE,
      hadBots: this.#hadBots,
      computer: this.#computerAway ? ("unreachable" as const) : ("reachable" as const),
      abilities: this.#abilities,
    };
  }

  #onBots(command: Extract<Command, { type: "readFolders" | "makeBot" | "readBotSettings" | "noticeBots" | "readFolderNotices" | "readRemovedBotNotices" }>): Reply {
    switch (command.type) {
      case "noticeBots":
        return this.#noticeBots(command.notices);
      case "readFolderNotices": {
        const { botId } = command;
        if (![...this.#bots, ...this.#removedBots].some((b) => b.botId === botId)) return rejected("notFound");
        const all = this.#notices.get(botId) ?? [];
        return { type: "folderNoticesRead", botId, notices: all.map((n, i) => ({ ...n, waiting: all.length - 1 - i })) };
      }
      case "readRemovedBotNotices": {
        const all = this.#olderNotices();
        const end = command.before === undefined ? all.length : all.findIndex((n) => n.bot.botId === command.before);
        if (end < 0) return rejected("notFound");
        const start = Math.max(0, end - REMOVED_NOTICES_PAGE);
        return { type: "removedBotNoticesRead", position: this.#seq, notices: all.slice(start, end), hasOlder: start > 0 };
      }
    }
    if (!this.#abilities.includes("makeBots")) return rejected("notOffered");
    switch (command.type) {
      case "makeBot":
        return this.#makeBot(command);
      case "readFolders": {
        if (this.#computerAway) return rejected("computerUnreachable");
        const read = this.#computer.read(command.path, command.after);
        return "folders" in read ? { type: "foldersRead", ...read } : rejected("folderRefused", read);
      }
      case "readBotSettings": {
        const bot = this.#bots.find((b) => b.botId === command.botId);
        if (bot === undefined) return rejected("notFound");
        if (bot.madeInFile === true) return rejected("madeInFile");
        // An example that says of no folder has it where a bot gets one.
        const folder = this.#computer.folderOf(bot.botId) ?? FolderPath(`${BOTS_FOLDER}/${bot.name.normalize("NFD").toLowerCase().replace(/[^a-z0-9]+/g, "") || "bot"}`);
        return { type: "botSettingsRead", botId: bot.botId, settings: { folder, ...this.#workOf(bot.botId) } };
      }
    }
  }

  /** How a bot works: as it was made or changed here, or as the first one comes. */
  #workOf(botId: BotId): Omit<BotSettings, "folder"> {
    return this.#works.get(botId) ?? { strength: "strongest", acts: "directly", publishes: "asksToSend" };
  }

  #onDevices(command: Extract<Command, { type: "removeDevice" | "noticeDevice" | "makeDeviceLink" | "endDeviceLink" }>): Reply {
    if (command.type === "makeDeviceLink") return this.#makeLink();
    if (command.type === "endDeviceLink") {
      if (this.#pastLinks.has(command.linkId)) return { type: "commandAccepted", alreadyApplied: true };
      if (this.#link?.linkId !== command.linkId) return rejected("notFound");
      this.#endLink({ how: "cancelled" });
      return accepted;
    }
    const { type, clientId } = command;
    if (type === "removeDevice" && this.#gone.has(clientId)) return { type: "commandAccepted", alreadyApplied: true };
    if (!this.#devices.some((d) => d.clientId === clientId)) return rejected("notFound");
    if (type === "removeDevice") {
      this.removeDevice(clientId);
      return { type: "devicesRemoved", clientIds: [clientId] };
    }
    if (clientId === THIS_CLIENT) return rejected("invalid"); // a device does not dismiss the notice of itself
    this.noticeDevice(clientId);
    return accepted;
  }

  #answerRequest(requestId: BotRequestId, reply: RequestReply): Reply {
    const request = this.#requests.find((r) => r.requestId === requestId);
    if (request === undefined) return rejected(this.#hasEnded(requestId) ? "requestEnded" : "notFound");
    const { answer } = reply;
    if (answer === "$unknown" || ![...request.approvals, ...request.refusals].includes(answer)) return rejected("notOffered");
    const approves = "approvalToken" in reply;
    if (approves && this.#tokens.get(reply.approvalToken) !== requestId) return rejected("notShown");
    if (answer === "reply" && !answersAll(request, reply)) return rejected("invalid");
    this.resolve(requestId, { by: "client", clientId: THIS_CLIENT, answer });
    this.#activity(request.botId, approves ? "working" : "idle");
    const replies = this.#replies[request.botId];
    this.#respond(request.channelId, request.botId, approves ? replies?.approved : replies?.refused);
    return accepted;
  }

  // The space

  #record(event: Event): void {
    const onChannel = (channelId: ChannelId, change: Partial<Channel>) => {
      this.#channels = this.#channels.map((c) => (c.channelId === channelId ? { ...c, ...change } : c));
    };
    const onMessage = (messageId: MessageId, change: (m: Message) => Message) => {
      this.#messages = this.#messages.map((m) => (m.messageId === messageId ? change(m) : m));
    };
    switch (event.type) {
      case "messageCreated":
        this.#messages = [...this.#messages, event.message];
        return;
      case "messageAppended":
        onMessage(event.messageId, (m) => ({ ...m, text: m.text + event.text }));
        return;
      case "messageFinished":
        onMessage(event.messageId, (m) => ({ ...m, state: "complete" }));
        return;
      case "messageFailed":
        onMessage(event.messageId, (m) => ({ ...m, state: "failed", ...(event.reason === undefined ? {} : { failure: event.reason }) }));
        return;
      case "channelPreviewChanged":
        onChannel(event.channelId, { lastMessage: event.preview });
        return;
      case "unreadChanged":
        onChannel(event.channelId, { unread: event.unread, readUpTo: event.readUpTo });
        return;
      case "botChanged": {
        const { bot } = event;
        this.#hadBots = true;
        this.#bots = this.#bots.some((b) => b.botId === bot.botId) ? this.#bots.map((b) => (b.botId === bot.botId ? bot : b)) : [...this.#bots, bot];
        return;
      }
      case "channelChanged": {
        const { channel } = event;
        this.#channels = this.#channels.some((c) => c.channelId === channel.channelId) ? this.#channels.map((c) => (c.channelId === channel.channelId ? channel : c)) : [...this.#channels, channel];
        return;
      }
      case "channelRemoved": {
        const { channelId } = event;
        this.#channels = this.#channels.filter((c) => c.channelId !== channelId);
        this.#messages = this.#messages.filter((m) => m.channelId !== channelId);
        this.#ended = this.#ended.filter((e) => e.request.channelId !== channelId);
        return;
      }
      case "botRemoved":
        this.#bots = this.#bots.filter((b) => b.botId !== event.bot.botId);
        this.#channels = this.#channels.filter((c) => c.channelId !== event.bot.channelId);
        return;
      case "botActivityChanged":
        this.#bots = this.#bots.map((b) => (b.botId === event.botId ? { ...b, activity: event.activity } : b));
        return;
      case "botRequestResolved": {
        const request = this.#requests.find((r) => r.requestId === event.requestId);
        if (request === undefined) return;
        this.#requests = this.#requests.filter((r) => r !== request);
        this.#ended = [...this.#ended, { request: this.#summary(request), resolution: event.resolution }].sort((a, b) => Date.parse(a.request.openedAt) - Date.parse(b.request.openedAt));
        return;
      }
      case "spaceFullChanged":
        this.#full = event.full;
        return;
      case "awayDismissed":
        this.#away = this.#away && { ...this.#away, dismissed: true };
        return;
      case "devicesChanged":
        this.#devices = event.devices;
        return;
      case "deviceLinkEnded": // `#endLink` holds which one is open
      case "botRequestOpened": // `ask` holds the whole request
      case "computerChanged": // `loseComputer` holds it
      case "spacesChanged":
      case "updateChanged": // `updater` holds it
      case "taskChanged":
      case "routineChanged":
      case "routineRemoved":
      case "routineRunChanged":
      case "messageFilesChanged":
      case "messageAdded":
      case "messageDelta":
      case "taskStateChanged":
      case "authorizationPending":
      case "$unknown":
        return;
    }
  }

  /** A message no longer being written is its channel's newest, and unread when a bot wrote it. */
  #settled(message: Message): void {
    const { channelId, author } = message;
    const preview = previewOf(message);
    if (preview) this.emit({ type: "channelPreviewChanged", channelId, preview });
    const channel = this.#channels.find((c) => c.channelId === channelId);
    if (channel && author.kind === "bot") this.emit({ type: "unreadChanged", channelId, unread: channel.unread + 1, readUpTo: channel.readUpTo });
  }

  readonly #summary = (request: BotRequest): RequestSummary => {
    const { requestId, botId, channelId, openedAt, title, summary } = request;
    const place = this.#places.get(requestId);
    return { requestId, botId, channelId, openedAt, title, summary, ...(this.#version >= 3 && place !== undefined ? { kind: kindOf(request), place } : {}) };
  };

  #hasEnded(requestId: BotRequestId): boolean {
    return this.#ended.some((e) => e.request.requestId === requestId);
  }

  #activity(botId: BotId, activity: BotActivity): void {
    this.emit({ type: "botActivityChanged", botId, activity });
  }

  #respond(channelId: ChannelId, botId: BotId, text: string | undefined): void {
    if (text !== undefined) this.#schedule(() => this.write(channelId, botId, text), this.#streamStepMs * 4);
  }

  #messageId(): MessageId {
    return MessageId(`message-mock-${this.#nextId++}`);
  }

  #at(): Timestamp {
    return Timestamp(this.#now().toISOString());
  }
}

const accepted: Reply = { type: "commandAccepted", alreadyApplied: false };
type Why = Pick<CommandRejected, "folderProblem" | "botId">;
const rejected = (reason: CommandRejection, why: Why = {}): Reply => ({ type: "commandRejected", reason, ...why });

const previewOf = (message: Message | undefined): Channel["lastMessage"] =>
  message === undefined ? null : { messageId: message.messageId, author: message.author, sentAt: message.sentAt, text: Array.from(message.text).slice(0, 200).join("") };

/** One reply per question, each choosing what the question offers, and none that must be answered left empty. */
function answersAll({ detail }: BotRequest, reply: RequestReply): boolean {
  if (detail.kind !== "questions" || reply.answer !== "reply") return false;
  return (
    detail.questions.length === reply.replies.length &&
    detail.questions.every((q, i) => {
      const { chosen = [], ownWords } = reply.replies[i] ?? {};
      return (
        chosen.every((c) => q.options.some((o) => o.label === c)) &&
        chosen.length <= (q.multiple ? q.options.length : 1) &&
        (ownWords === undefined || q.ownWords) &&
        (!q.required || chosen.length > 0 || ownWords !== undefined)
      );
    })
  );
}
