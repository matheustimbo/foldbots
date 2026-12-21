// The client core: connects through a transport, keeps the state, and sends the owner's commands.
// It decides nothing about the business: it shows what the service says and forwards commands.
import {
  CommandId,
  type AuthorizationId,
  type ChannelId,
  type CommandEnvelope,
  type Decision,
  type EventEnvelope,
} from "@foldbots/client-contract";
import { retryable, type CommandRefusal } from "./gaps.ts";
import { STALE, applyEvent, applySnapshot, initialState, type ClientState } from "./state.ts";
import type { Connection, Transport } from "./transport.ts";

export interface ClientOptions {
  /** Makes the id of each new command. */
  readonly newCommandId?: () => CommandId;
  /** Waits before each reconnect attempt, in ms, before jitter. The last one repeats. */
  readonly retryDelays?: readonly number[];
  /** Runs `run` after `ms` and returns a cancel function. */
  readonly setTimer?: (run: () => void, ms: number) => () => void;
  /** A number in [0, 1): each reconnect waits between half and all of its delay. */
  readonly random?: () => number;
}

/** State reads one connection may make for events that refer to what the state does not hold. */
export const RESYNCS_PER_CONNECTION = 3;

const defaultTimer = (run: () => void, ms: number) => {
  const handle = setTimeout(run, ms);
  return () => clearTimeout(handle);
};

export class FoldClient {
  readonly #transport: Transport;
  readonly #newCommandId: () => CommandId;
  readonly #retryDelays: readonly number[];
  readonly #setTimer: (run: () => void, ms: number) => () => void;
  readonly #random: () => number;
  readonly #listeners = new Set<() => void>();
  /** Commands not answered yet, in the order the owner made them. Sent again, same id, after a reconnect. */
  readonly #outbox = new Map<CommandId, CommandEnvelope>();
  #state: ClientState = initialState;
  #connection: Connection | null = null;
  /** Grows with every connection attempt and every loss, so a stale connection's callbacks do nothing. */
  #generation = 0;
  #attempt = 0;
  /** The last connection ended because the service kept sending events the state could not hold. */
  #unstable = false;
  #resyncsLeft = 0;
  /** Events that arrive during a state read, applied over it. Null while following the stream. */
  #held: EventEnvelope[] | null = null;
  #running = false;
  #cancelRetry: (() => void) | null = null;

  constructor(transport: Transport, options: ClientOptions = {}) {
    this.#transport = transport;
    this.#newCommandId = options.newCommandId ?? (() => CommandId(crypto.randomUUID()));
    this.#retryDelays = options.retryDelays ?? [500, 1000, 2000, 5000];
    this.#setTimer = options.setTimer ?? defaultTimer;
    this.#random = options.random ?? Math.random;
  }

  readonly getState = (): ClientState => this.#state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  start(): void {
    if (this.#running) return;
    this.#running = true;
    void this.#connect();
  }

  stop(): void {
    this.#running = false;
    this.#generation++;
    this.#cancelRetry?.();
    this.#cancelRetry = null;
    this.#connection?.close();
    this.#connection = null;
  }

  /** Posts a message as the owner. Returns the command's id. */
  postMessage(channelId: ChannelId, text: string): CommandId {
    const commandId = this.#newCommandId();
    this.#set({ ...this.#state, outgoing: [...this.#state.outgoing, { commandId, channelId, text, status: "sending" }] });
    this.#enqueue({ commandId, command: { type: "postMessage", channelId, text, attachments: [] } });
    return commandId;
  }

  /**
   * Answers an authorization. The first answer wins: answering the same authorization again
   * returns the first command's id and sends nothing, unless the service refused it.
   */
  answer(authorizationId: AuthorizationId, decision: Decision): CommandId {
    const existing = this.#state.answers.get(authorizationId);
    if (existing !== undefined && existing.status !== "failed") return existing.commandId;
    const commandId = this.#newCommandId();
    const answers = new Map(this.#state.answers).set(authorizationId, { commandId, decision, status: "sending" });
    this.#set({ ...this.#state, answers });
    this.#enqueue({ commandId, command: { type: "answerAuthorization", authorizationId, decision } });
    return commandId;
  }

  /** Sends a refused command again, as a new command, when its refusal allows it. */
  retry(commandId: CommandId): void {
    const outgoing = this.#state.outgoing.find((o) => o.commandId === commandId);
    if (outgoing?.status === "failed" && retryable(outgoing.refusal)) {
      this.dismiss(commandId);
      this.postMessage(outgoing.channelId, outgoing.text);
      return;
    }
    for (const [authorizationId, answer] of this.#state.answers) {
      if (answer.commandId === commandId && answer.status === "failed" && retryable(answer.refusal)) {
        this.answer(authorizationId, answer.decision);
        return;
      }
    }
  }

  /** Drops a message the service refused. */
  dismiss(commandId: CommandId): void {
    this.#set({ ...this.#state, outgoing: this.#state.outgoing.filter((o) => o.commandId !== commandId || o.status !== "failed") });
  }

  async #connect(): Promise<void> {
    const generation = ++this.#generation;
    this.#set({ ...this.#state, status: "connecting" });
    this.#held = [];
    try {
      const connection = await this.#transport.connect({
        event: (envelope) => {
          if (!this.#current(generation)) return;
          if (this.#held === null) this.#apply(envelope);
          else this.#held.push(envelope);
        },
        closed: () => {
          if (this.#current(generation)) this.#lost();
        },
      });
      if (!this.#current(generation)) {
        connection.close();
        return;
      }
      this.#connection = connection;
      this.#resyncsLeft = RESYNCS_PER_CONNECTION;
      await this.#read(connection, generation);
      if (!this.#current(generation)) return;
      if (!this.#unstable) this.#attempt = 0;
      for (const envelope of this.#outbox.values()) this.#transmit(connection, envelope);
    } catch {
      if (this.#current(generation)) this.#lost();
    }
  }

  #current(generation: number): boolean {
    return this.#running && generation === this.#generation;
  }

  /** Reads the state, applies the events held meanwhile, and follows the stream from there. */
  async #read(connection: Connection, generation: number): Promise<void> {
    this.#held ??= [];
    const snapshot = await connection.readState();
    if (!this.#current(generation)) return;
    let state = applySnapshot(this.#state, snapshot);
    const held = this.#held;
    this.#held = null;
    let stale = false;
    for (const envelope of held) {
      const applied = applyEvent(state, envelope);
      if (applied === STALE) {
        stale = true;
        break;
      }
      state = applied;
    }
    this.#set({ ...state, status: "live" });
    if (stale) this.#resync(connection, generation);
  }

  #apply(envelope: EventEnvelope): void {
    const applied = applyEvent(this.#state, envelope);
    if (applied !== STALE) this.#set(applied);
    else if (this.#connection !== null) this.#resync(this.#connection, this.#generation);
  }

  /**
   * An event refers to what the state does not hold: read the state again. A connection gets a
   * few reads; past them the service is treated as broken, and the client reconnects with a
   * backoff that does not reset, so a service that keeps doing it cannot make a loop.
   */
  #resync(connection: Connection, generation: number): void {
    if (this.#held !== null) return;
    if (this.#resyncsLeft === 0) {
      this.#lost(true);
      return;
    }
    this.#resyncsLeft--;
    this.#read(connection, generation).catch(() => {
      if (this.#current(generation)) this.#lost();
    });
  }

  #lost(unstable = false): void {
    this.#generation++;
    this.#unstable = unstable;
    this.#held = null;
    this.#connection?.close();
    this.#connection = null;
    this.#set({ ...this.#state, status: "offline" });
    const delay = this.#retryDelays[Math.min(this.#attempt, this.#retryDelays.length - 1)] ?? 1000;
    this.#attempt++;
    this.#cancelRetry = this.#setTimer(
      () => {
        this.#cancelRetry = null;
        if (this.#running) void this.#connect();
      },
      delay / 2 + (this.#random() * delay) / 2,
    );
  }

  #enqueue(envelope: CommandEnvelope): void {
    this.#outbox.set(envelope.commandId, envelope);
    // Before the first state read, the outbox goes out once the read is done.
    if (this.#connection !== null && this.#state.status === "live") this.#transmit(this.#connection, envelope);
  }

  #transmit(connection: Connection, envelope: CommandEnvelope): void {
    connection.send(envelope).then(
      (result) => {
        if (!this.#outbox.delete(envelope.commandId)) return;
        this.#set(result.accepted ? withAccepted(this.#state, envelope) : withRefused(this.#state, envelope, result.refusal));
      },
      () => {
        // Still in the outbox. The next connection sends it again with the same id.
        if (connection === this.#connection) this.#lost();
      },
    );
  }

  #set(state: ClientState): void {
    if (state === this.#state) return;
    this.#state = state;
    for (const listener of this.#listeners) listener();
  }
}

function withAccepted(state: ClientState, { commandId, command }: CommandEnvelope): ClientState {
  switch (command.type) {
    case "postMessage":
      return { ...state, outgoing: state.outgoing.filter((o) => o.commandId !== commandId) };
    case "answerAuthorization": {
      const answer = state.answers.get(command.authorizationId);
      if (answer?.commandId !== commandId) return state;
      return { ...state, answers: new Map(state.answers).set(command.authorizationId, { ...answer, status: "accepted" }) };
    }
    case "renameBot":
    case "$unknown":
      return state;
    // SEAM: contract v2 added kinds this app does not speak yet. The next unit handles each by name
    // and removes this branch, so the switch is exhaustive again.
    default:
      return state;
  }
}

function withRefused(state: ClientState, { commandId, command }: CommandEnvelope, refusal: CommandRefusal): ClientState {
  switch (command.type) {
    case "postMessage":
      return {
        ...state,
        outgoing: state.outgoing.map((o) => (o.commandId === commandId ? { ...o, status: "failed", refusal } : o)),
      };
    case "answerAuthorization": {
      const { authorizationId } = command;
      const answer = state.answers.get(authorizationId);
      if (answer?.commandId !== commandId) return state;
      const answers = new Map(state.answers);
      if (refusal === "alreadyResolved") {
        // Gap: no event resolves an authorization. The service's refusal says it is no longer pending.
        answers.delete(authorizationId);
        return { ...state, answers, authorizations: state.authorizations.filter((a) => a.pending.authorizationId !== authorizationId) };
      }
      return { ...state, answers: answers.set(authorizationId, { commandId, decision: answer.decision, status: "failed", refusal }) };
    }
    case "renameBot":
    case "$unknown":
      return state;
    // SEAM: contract v2 added kinds this app does not speak yet. The next unit handles each by name
    // and removes this branch, so the switch is exhaustive again.
    default:
      return state;
  }
}
