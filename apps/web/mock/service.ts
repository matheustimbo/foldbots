// An in-memory stand-in for the FoldBots service, for tests and development only. It speaks the
// contract as frames of text, so the app reads it with the same decoders it reads a socket with.
import {
  ApprovalToken,
  ClientId,
  DeviceLinkCode,
  DeviceLinkId,
  MessageId,
  PersonId,
  Timestamp,
  decodeCommandEnvelope,
  encodeCloseReason,
  encodeServiceFrame,
  isBlank,
  type Author,
  type AwayNotice,
  type Bot,
  type BotActivity,
  type BotId,
  type BotRequest,
  type BotRequestId,
  type Channel,
  type ChannelId,
  type CloseReason,
  type Command,
  type CommandEnvelope,
  type CommandId,
  type CommandRejection,
  type Device,
  type DeviceLinkEnding,
  type EndedRequest,
  type Event,
  type EventEnvelope,
  type FailureReason,
  type Message,
  type Reply,
  type RequestPlace,
  type RequestReply,
  type RequestSummary,
  type Resolution,
  type ServiceFrame,
  type SpaceProfile,
} from "@foldbots/client-contract";
import { codePoints } from "../src/core/model.ts";
import type { Connection, Transport, TransportHandlers } from "../src/core/transport.ts";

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
}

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
  /** The contract version it speaks. As an older service, it says nothing that one does not know. */
  readonly version?: Version;
  /** How long a link for another device is open, in ms. */
  readonly linkLastsMs?: number;
  /** Where another device reaches it. */
  readonly address?: string;
  /** This browser's device was removed: its door is to say so too. */
  readonly onRemoved?: () => void;
}
type Version = 2 | 3 | 4 | 5;

export const OWNER = PersonId("person-owner");
/** The client every connection of this mock belongs to. */
export const THIS_CLIENT = ClientId("client-this-browser");
/** Messages in a history page: the contract's most. */
export const PAGE = 16;
/** Requests in a page of those that ended: fewer than the contract's most, so a test reaches the second one. */
export const ENDED_PAGE = 4;
const COMMAND_ID_MIN = 22;
const OLDEST_VERSION = 2;
const SERVED_VERSION = 5;
/** The most devices a space has, and the most links made in a minute (the contract's). */
export const DEVICES_MAX = 32;
export const LINKS_A_MINUTE = 10;
export const LINK_LASTS_MS = 5 * 60_000;

interface Open {
  readonly handlers: TransportHandlers;
  greeted: boolean;
}

const kindOf = ({ detail }: BotRequest): NonNullable<RequestSummary["kind"]> => (detail.kind === "$unknown" ? { raw: String(detail.raw.kind) } : detail.kind);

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
  /** Messages refused for a full space. The service remembers the refusal under the id, room or not. */
  readonly #tooFull = new Set<CommandId>();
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
  #loseNextReply = false;
  #refuseConnections = false;
  #turnsAway: CloseReason | null = null;
  #silent = false;
  #full = false;
  readonly #refusals: { reason: CommandRejection; type: Command["type"] | undefined }[] = [];

  constructor(seed: MockSeed, options: MockOptions = {}) {
    this.#schedule = options.schedule ?? ((run, ms) => void setTimeout(run, ms));
    this.#now = options.now ?? (() => new Date());
    this.#streamStepMs = options.streamStepMs ?? 70;
    this.#version = options.version ?? SERVED_VERSION;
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

  /** The next message or answer is applied, then the connection drops before the client hears so. */
  loseNextReply(): void {
    this.#loseNextReply = true;
  }

  /** Rejects the next command of a kind, or the next message or answer. Calls add up. */
  refuseNext(reason: CommandRejection, type?: Command["type"]): void {
    this.#refusals.push({ reason, type });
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
    const pieces = text.match(/\S+\s*/gu) ?? [];
    let offset = 0;
    pieces.forEach((piece, i) => {
      const at = offset;
      offset += codePoints(piece);
      this.#schedule(() => this.emit({ type: "messageAppended", messageId, channelId, offset: at, text: piece }), this.#streamStepMs * (i + 1));
    });
    const length = offset;
    this.#schedule(() => {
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
    const { commandId, command } = envelope;
    const owners = command.type === "postMessage" || command.type === "answerBotRequest";
    const reply = this.#answer(open, commandId, command, owners);
    if (owners && this.#loseNextReply) {
      this.#loseNextReply = false;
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
    if (this.#tooFull.has(commandId)) return rejected("spaceFull");
    const at = this.#refusals.findIndex((r) => (r.type === undefined ? owners : r.type === command.type));
    const [refusal] = at < 0 ? [] : this.#refusals.splice(at, 1);
    if (refusal !== undefined) return rejected(refusal.reason);
    const reply = this.#apply(open, commandId, command);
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
          bots: this.#bots,
          channels: this.#channels,
          requests: this.#requests.map((r) => this.#summary(r)),
          away: this.#away,
          ...(this.#version >= 3 ? { spaceFull: this.#full } : {}),
          ...(this.#version >= 4 ? { devices: this.#devices, ...(this.#link?.by === THIS_CLIENT ? { openLinkId: this.#link.linkId } : {}) } : {}),
        };
      case "readMessages": {
        const { channelId, before } = command;
        if (!this.#channels.some((c) => c.channelId === channelId)) return rejected("notFound");
        const all = this.#messages.filter((m) => m.channelId === channelId);
        const end = before === undefined ? all.length : all.findIndex((m) => m.messageId === before);
        if (end < 0) return rejected("notFound");
        const start = Math.max(0, end - PAGE);
        return { type: "messagesRead", position: this.#seq, channelId, messages: all.slice(start, end), hasOlder: start > 0 };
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
          this.#tooFull.add(commandId);
          return rejected("spaceFull");
        }
        this.post(channel.channelId, { kind: "person", personId: OWNER }, command.text, { commandId });
        const botId = channel.botIds[0];
        if (botId !== undefined) this.#respond(channel.channelId, botId, this.#replies[botId]?.message);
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
      case "answerAuthorization":
      case "readFolders":
      case "makeBot":
      case "readBotSettings":
      case "editBot":
      case "noticeBots":
      case "pauseBot":
      case "resumeBot":
      case "removeBot":
      case "readRemovedBots":
      case "readFolderNotices":
      case "readRemovedBotNotices":
      case "makeChannel":
      case "editChannel":
      case "removeChannel":
      case "makeSpace":
      case "renameSpace":
      case "removeSpace":
      case "$unknown":
        return rejected("unknownCommand");
    }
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
      case "botChanged":
        this.#bots = this.#bots.map((b) => (b.botId === event.bot.botId ? event.bot : b));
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
const rejected = (reason: CommandRejection): Reply => ({ type: "commandRejected", reason });

const previewOf = (message: Message | undefined): Channel["lastMessage"] =>
  message === undefined ? null : { messageId: message.messageId, author: message.author, sentAt: message.sentAt, text: Array.from(message.text).slice(0, 120).join("") };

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
