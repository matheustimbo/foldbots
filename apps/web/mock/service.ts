// An in-memory stand-in for the FoldBots service, for tests and development only. It speaks the
// contract as frames of text, so the app reads it with the same decoders it reads a socket with.
import {
  ApprovalToken,
  CONTRACT_VERSION,
  ClientId,
  MessageId,
  PersonId,
  Timestamp,
  decodeCommandEnvelope,
  encodeServiceFrame,
  type Author,
  type AwayNotice,
  type Bot,
  type BotActivity,
  type BotId,
  type BotRequest,
  type BotRequestId,
  type Channel,
  type ChannelId,
  type Command,
  type CommandEnvelope,
  type CommandId,
  type CommandRejection,
  type Event,
  type EventEnvelope,
  type Message,
  type Reply,
  type RequestReply,
  type RequestSummary,
  type Resolution,
  type ServiceFrame,
  type SpaceProfile,
} from "@foldbots/client-contract";
import { codePoints } from "../src/core/model.ts";
import { UNDECODABLE_FRAME, type Connection, type Transport, type TransportHandlers } from "../src/core/transport.ts";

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
}

export const OWNER = PersonId("person-owner");
/** The client every connection of this mock belongs to. */
export const THIS_CLIENT = ClientId("client-this-browser");
/** Messages in a history page: the contract's most. */
export const PAGE = 16;
const COMMAND_ID_MIN = 22;

interface Open {
  readonly handlers: TransportHandlers;
  greeted: boolean;
}

export const summaryOf = ({ requestId, botId, channelId, openedAt, title, summary }: BotRequest): RequestSummary => ({ requestId, botId, channelId, openedAt, title, summary });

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
  readonly #tokens = new Map<ApprovalToken, BotRequestId>();
  readonly #ended = new Set<BotRequestId>();
  #seq = 1000n;
  #nextId = 1;
  #bots: readonly Bot[];
  #channels: readonly Channel[];
  #messages: readonly Message[];
  #requests: readonly BotRequest[];
  #away: AwayNotice | null;
  #loseNextReply = false;
  #refuseConnections = false;
  readonly #refusals: { reason: CommandRejection; type: Command["type"] | undefined }[] = [];

  constructor(seed: MockSeed, options: MockOptions = {}) {
    this.#schedule = options.schedule ?? ((run, ms) => void setTimeout(run, ms));
    this.#now = options.now ?? (() => new Date());
    this.#streamStepMs = options.streamStepMs ?? 70;
    this.#replies = seed.replies ?? {};
    this.#space = seed.space;
    this.#bots = seed.bots;
    this.#messages = seed.messages;
    this.#channels = seed.channels.map((c) => ({ ...c, lastMessage: previewOf(seed.messages.findLast((m) => m.channelId === c.channelId)) }));
    this.#requests = seed.requests;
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

  /** Refuses new connections until called with false. */
  refuseConnections(refuse: boolean): void {
    this.#refuseConnections = refuse;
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
  write(channelId: ChannelId, botId: BotId, text: string, { fails = false } = {}): void {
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
      this.emit({ type: fails ? "messageFailed" : "messageFinished", messageId, channelId, length });
      this.#activity(botId, fails ? "error" : "done");
      this.#settled({ ...message, text });
    }, this.#streamStepMs * (pieces.length + 1));
  }

  ask(request: BotRequest): void {
    this.#requests = [...this.#requests, request];
    this.emit({ type: "botRequestOpened", request: summaryOf(request) });
  }

  resolve(requestId: BotRequestId, resolution: Resolution): void {
    const request = this.#requests.find((r) => r.requestId === requestId);
    if (request) this.emit({ type: "botRequestResolved", requestId, channelId: request.channelId, resolution });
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
    return {
      send: (text) => {
        queueMicrotask(() => {
          if (this.#open.has(open)) this.#receive(open, text);
        });
      },
      close: () => {
        this.#open.delete(open);
      },
    };
  }

  #send(open: Open, text: string): void {
    queueMicrotask(() => {
      if (this.#open.has(open)) open.handlers.frame(text);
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
      this.#end(open, UNDECODABLE_FRAME);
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
    if (reply.type === "commandRejected" && reply.reason === "unsupportedVersion") this.#end(open, "");
  }

  #answer(open: Open, commandId: CommandId, command: Command, owners: boolean): Reply {
    if (commandId.length < COMMAND_ID_MIN) return rejected("invalid");
    if (command.type !== "hello" && !open.greeted) return rejected("helloFirst");
    if (this.#applied.has(commandId)) return { type: "commandAccepted", alreadyApplied: true };
    const at = this.#refusals.findIndex((r) => (r.type === undefined ? owners : r.type === command.type));
    const [refusal] = at < 0 ? [] : this.#refusals.splice(at, 1);
    if (refusal !== undefined) return rejected(refusal.reason);
    const reply = this.#apply(open, commandId, command);
    if (reply.type === "commandAccepted") this.#applied.add(commandId);
    return reply;
  }

  #apply(open: Open, commandId: CommandId, command: Command): Reply {
    switch (command.type) {
      case "hello":
        if (command.contractVersion < CONTRACT_VERSION) return rejected("unsupportedVersion");
        open.greeted = true;
        return { type: "welcome", contractVersion: CONTRACT_VERSION, oldestContractVersion: CONTRACT_VERSION, clientId: THIS_CLIENT };
      case "readState":
        return {
          type: "stateRead",
          position: this.#seq,
          space: this.#space,
          owner: OWNER,
          bots: this.#bots,
          channels: this.#channels,
          requests: this.#requests.map(summaryOf),
          away: this.#away,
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
      case "readRequest": {
        const request = this.#requests.find((r) => r.requestId === command.requestId);
        if (request === undefined) return rejected(this.#ended.has(command.requestId) ? "requestEnded" : "notFound");
        const approvalToken = ApprovalToken(`token-of-one-read-${String(this.#nextId++).padStart(8, "0")}`);
        this.#tokens.set(approvalToken, request.requestId);
        return { type: "requestRead", request, approvalToken };
      }
      case "postMessage": {
        const channel = this.#channels.find((c) => c.channelId === command.channelId);
        if (channel === undefined) return rejected("notFound");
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
      case "answerAuthorization":
      case "$unknown":
        return rejected("unknownCommand");
    }
  }

  #answerRequest(requestId: BotRequestId, reply: RequestReply): Reply {
    const request = this.#requests.find((r) => r.requestId === requestId);
    if (request === undefined) return rejected(this.#ended.has(requestId) ? "requestEnded" : "notFound");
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
        onMessage(event.messageId, (m) => ({ ...m, state: "failed" }));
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
      case "botRequestResolved":
        this.#requests = this.#requests.filter((r) => r.requestId !== event.requestId);
        this.#ended.add(event.requestId);
        return;
      case "awayDismissed":
        this.#away = this.#away && { ...this.#away, dismissed: true };
        return;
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
