// An in-memory stand-in for the FoldBots service, for tests and development only.
// Every event and command crosses the contract's codec as JSON text, as on the real wire.
import {
  MessageId,
  PersonId,
  Timestamp,
  decodeCommandEnvelope,
  decodeEventEnvelope,
  encodeCommandEnvelope,
  encodeEventEnvelope,
  type BotId,
  type ChannelId,
  type CommandEnvelope,
  type CommandId,
  type Event,
  type EventEnvelope,
  type MessageAdded,
} from "@foldbots/client-contract";
import type { BotProfile, CommandRefusal, Snapshot, TimedAuthorization, TimedMessage } from "../src/core/gaps.ts";
import type { Connection, SendResult, Transport, TransportHandlers } from "../src/core/transport.ts";

export interface MockSeed {
  /** Every seeded message and authorization has a `seq` below this. */
  readonly seq: bigint;
  readonly space: Snapshot["space"];
  readonly bots: readonly BotProfile[];
  readonly channels: Snapshot["channels"];
  readonly messages: readonly TimedMessage[];
  readonly authorizations: readonly TimedAuthorization[];
  readonly away: Snapshot["away"];
  /** What each bot answers, streamed in pieces. Keyed by bot id. */
  readonly replies?: Readonly<Record<string, ScriptedReplies>>;
}

export interface ScriptedReplies {
  readonly message?: string;
  readonly approved?: string;
  readonly denied?: string;
}

export interface MockOptions {
  /** Runs `run` after `ms`. Tests pass fake timers. */
  readonly schedule?: (run: () => void, ms: number) => void;
  readonly now?: () => Date;
  /** Pause between streamed pieces of a reply, in ms. */
  readonly streamStepMs?: number;
}

export const OWNER = PersonId("person-owner");

const wire = {
  event: (e: EventEnvelope): EventEnvelope => decodeEventEnvelope(JSON.parse(JSON.stringify(encodeEventEnvelope(e)))),
  command: (c: CommandEnvelope): CommandEnvelope => decodeCommandEnvelope(JSON.parse(JSON.stringify(encodeCommandEnvelope(c)))),
};

export class MockService {
  readonly transport: Transport;
  readonly #schedule: (run: () => void, ms: number) => void;
  readonly #now: () => Date;
  readonly #streamStepMs: number;
  readonly #seed: MockSeed;
  readonly #open = new Set<TransportHandlers>();
  /** How many times each command id reached the service, and the answer it got the first time. */
  readonly #received = new Map<CommandId, number>();
  readonly #results = new Map<CommandId, SendResult>();
  #seq: bigint;
  #nextId = 1;
  #messages: TimedMessage[];
  #authorizations: TimedAuthorization[];
  #bots: BotProfile[];
  #loseNextAck = false;
  #refuseConnections = false;
  #refuseNext: CommandRefusal | null = null;
  #reads = 0;

  constructor(seed: MockSeed, options: MockOptions = {}) {
    this.#seed = seed;
    this.#seq = seed.seq;
    this.#schedule = options.schedule ?? ((run, ms) => void setTimeout(run, ms));
    this.#now = options.now ?? (() => new Date());
    this.#streamStepMs = options.streamStepMs ?? 70;
    this.#messages = [...seed.messages];
    this.#authorizations = [...seed.authorizations];
    this.#bots = [...seed.bots];
    this.transport = { connect: (handlers) => this.#connect(handlers) };
  }

  /** Ends every open connection, as a network drop would. */
  dropConnections(): void {
    const open = [...this.#open];
    this.#open.clear();
    for (const handlers of open) handlers.closed();
  }

  /** Refuses new connections until called with false. */
  refuseConnections(refuse: boolean): void {
    this.#refuseConnections = refuse;
  }

  /** The next command is applied, then the connection drops before the client hears it was accepted. */
  loseNextAck(): void {
    this.#loseNextAck = true;
  }

  /** The next new command is refused with `refusal`, as a busy or strict service would. */
  refuseNext(refusal: CommandRefusal): void {
    this.#refuseNext = refusal;
  }

  /** Sends a raw envelope to every open connection, as is: tests use it for repeats and late events. */
  deliver(envelope: EventEnvelope): void {
    const decoded = wire.event(envelope);
    for (const handlers of this.#open) handlers.event(decoded);
  }

  /** Records an event in the service's state and sends it with the next `seq`. */
  emit(event: Event): EventEnvelope {
    const envelope = this.lose(event);
    this.deliver(envelope);
    return envelope;
  }

  /** Records an event in the service's state with the next `seq`, and loses it on the way. */
  lose(event: Event): EventEnvelope {
    this.#seq += 1n + BigInt(this.#nextId % 2); // seq may skip numbers
    const envelope: EventEnvelope = { seq: this.#seq, at: Timestamp(this.#now().toISOString()), event };
    this.#record(envelope);
    return envelope;
  }

  /** How many state reads the service answered. */
  get reads(): number {
    return this.#reads;
  }

  /** 1 when the service applied the command, 0 when it never did or refused it. */
  appliedCount(commandId: CommandId): number {
    return this.#results.get(commandId)?.accepted === true ? 1 : 0;
  }

  receivedCount(commandId: CommandId): number {
    return this.#received.get(commandId) ?? 0;
  }

  get seq(): bigint {
    return this.#seq;
  }

  async #connect(handlers: TransportHandlers): Promise<Connection> {
    await Promise.resolve();
    if (this.#refuseConnections) throw new Error("mock: connection refused");
    this.#open.add(handlers);
    const isOpen = () => this.#open.has(handlers);
    return {
      readState: async () => {
        await Promise.resolve();
        if (!isOpen()) throw new Error("mock: connection closed");
        this.#reads++;
        return this.#snapshot();
      },
      send: async (envelope) => {
        await Promise.resolve();
        if (!isOpen()) throw new Error("mock: connection closed");
        const result = this.#receive(wire.command(envelope));
        if (this.#loseNextAck) {
          this.#loseNextAck = false;
          this.#open.delete(handlers);
          handlers.closed();
          throw new Error("mock: connection lost before the answer");
        }
        return result;
      },
      close: () => {
        this.#open.delete(handlers);
      },
    };
  }

  #snapshot(): Snapshot {
    return {
      seq: this.#seq,
      owner: OWNER,
      space: this.#seed.space,
      bots: this.#bots,
      channels: this.#seed.channels,
      messages: this.#messages,
      authorizations: this.#authorizations,
      away: this.#seed.away,
    };
  }

  #record({ seq, at, event }: EventEnvelope): void {
    switch (event.type) {
      case "messageAdded":
        this.#messages = [...this.#messages, { seq, at, message: event }];
        return;
      case "messageDelta":
        this.#messages = this.#messages.map((m) =>
          m.message.messageId === event.messageId ? { ...m, message: { ...m.message, text: m.message.text + event.delta } } : m,
        );
        return;
      case "authorizationPending":
        this.#authorizations = [...this.#authorizations, { seq, at, pending: event }];
        return;
      case "taskStateChanged":
      case "$unknown":
        return;
    }
  }

  #receive({ commandId, command }: CommandEnvelope): SendResult {
    this.#received.set(commandId, (this.#received.get(commandId) ?? 0) + 1);
    const known = this.#results.get(commandId);
    if (known !== undefined) return known; // the same command again: the same answer
    const result = this.#apply(command);
    this.#results.set(commandId, result);
    return result;
  }

  #apply(command: CommandEnvelope["command"]): SendResult {
    const refused = (refusal: CommandRefusal): SendResult => ({ accepted: false, refusal });
    if (this.#refuseNext !== null) {
      const refusal = this.#refuseNext;
      this.#refuseNext = null;
      return refused(refusal);
    }
    switch (command.type) {
      case "postMessage": {
        const channel = this.#seed.channels.find((c) => c.channelId === command.channelId);
        if (!channel) return refused("notFound");
        this.emit(this.#message(command.channelId, { kind: "person", personId: OWNER }, command.text));
        const reply = this.#seed.replies?.[channel.botId]?.message;
        if (reply) this.#stream(command.channelId, channel.botId, reply);
        return { accepted: true };
      }
      case "answerAuthorization": {
        const found = this.#authorizations.find((a) => a.pending.authorizationId === command.authorizationId);
        if (!found) return refused("alreadyResolved");
        this.#authorizations = this.#authorizations.filter((a) => a !== found);
        const botId = found.pending.botId;
        const approved = command.decision === "approve";
        this.#bots = this.#bots.map((b) => (b.botId === botId ? { ...b, activity: approved ? "working" : "idle" } : b));
        const channel = this.#seed.channels.find((c) => c.botId === botId);
        const replies = this.#seed.replies?.[botId];
        const reply = approved ? replies?.approved : replies?.denied;
        if (channel && reply) this.#stream(channel.channelId, botId, reply);
        return { accepted: true };
      }
      case "renameBot":
        if (!this.#bots.some((b) => b.botId === command.botId)) return refused("notFound");
        this.#bots = this.#bots.map((b) => (b.botId === command.botId ? { ...b, name: command.name } : b));
        return { accepted: true };
      case "$unknown":
        return refused("invalid");
      // SEAM: contract v2 added kinds this app does not speak yet. The next unit handles each by name
      // and removes this branch, so the switch is exhaustive again.
      default:
        return refused("invalid");
    }
  }

  /** A bot writes `text` in pieces: an empty message, then one delta per word. */
  #stream(channelId: ChannelId, botId: BotId, text: string): void {
    const pieces = text.match(/\S+\s*/g) ?? [];
    this.#schedule(() => {
      const added = this.#message(channelId, { kind: "bot", botId }, "");
      this.emit(added);
      pieces.forEach((delta, i) => {
        this.#schedule(() => this.emit({ type: "messageDelta", messageId: added.messageId, delta }), this.#streamStepMs * (i + 1));
      });
    }, this.#streamStepMs * 4);
  }

  #message(channelId: ChannelId, author: MessageAdded["author"], text: string): MessageAdded {
    return {
      type: "messageAdded",
      messageId: MessageId(`message-mock-${this.#nextId++}`),
      channelId,
      author,
      text,
      attachments: [],
      editedAt: null,
      reactions: {},
    };
  }
}

