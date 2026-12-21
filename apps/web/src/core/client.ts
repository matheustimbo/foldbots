// The client core: connects through a transport, keeps the state, and sends the owner's commands.
// It decides nothing about the business: it shows what the service says and forwards commands.
import {
  CommandId,
  type AuthorizationId,
  type ChannelId,
  type Command,
  type CommandEnvelope,
  type Decision,
  type EventEnvelope,
} from "@foldbots/client-contract";
import { applyEvent, applySnapshot, initialState, type ClientState } from "./state.ts";
import type { Connection, Transport } from "./transport.ts";

export interface ClientOptions {
  /** Makes the id of each new command. */
  readonly newCommandId?: () => CommandId;
  /** Waits before each reconnect attempt, in ms. The last one repeats. */
  readonly retryDelays?: readonly number[];
  /** Runs `run` after `ms` and returns a cancel function. */
  readonly setTimer?: (run: () => void, ms: number) => () => void;
}

const defaultTimer = (run: () => void, ms: number) => {
  const handle = setTimeout(run, ms);
  return () => clearTimeout(handle);
};

export class FoldClient {
  readonly #transport: Transport;
  readonly #newCommandId: () => CommandId;
  readonly #retryDelays: readonly number[];
  readonly #setTimer: (run: () => void, ms: number) => () => void;
  readonly #listeners = new Set<() => void>();
  /** Commands not accepted yet, in the order the owner made them. Sent again, same id, after a reconnect. */
  readonly #outbox = new Map<CommandId, CommandEnvelope>();
  #state: ClientState = initialState;
  #connection: Connection | null = null;
  /** Grows with every connection attempt and every loss, so a stale connection's callbacks do nothing. */
  #generation = 0;
  #attempt = 0;
  #running = false;
  #cancelRetry: (() => void) | null = null;

  constructor(transport: Transport, options: ClientOptions = {}) {
    this.#transport = transport;
    this.#newCommandId = options.newCommandId ?? (() => CommandId(crypto.randomUUID()));
    this.#retryDelays = options.retryDelays ?? [500, 1000, 2000, 5000];
    this.#setTimer = options.setTimer ?? defaultTimer;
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
    this.#set({ ...this.#state, outgoing: [...this.#state.outgoing, { commandId, channelId, text }] });
    this.#enqueue({ commandId, command: { type: "postMessage", channelId, text, attachments: [] } });
    return commandId;
  }

  /**
   * Answers an authorization. The first answer wins: answering the same authorization again
   * returns the first command's id and sends nothing.
   */
  answer(authorizationId: AuthorizationId, decision: Decision): CommandId {
    const existing = this.#state.answers.get(authorizationId);
    if (existing !== undefined) return existing.commandId;
    const commandId = this.#newCommandId();
    const answers = new Map(this.#state.answers).set(authorizationId, { commandId, decision, status: "sending" });
    this.#set({ ...this.#state, answers });
    this.#enqueue({ commandId, command: { type: "answerAuthorization", authorizationId, decision } });
    return commandId;
  }

  async #connect(): Promise<void> {
    const generation = ++this.#generation;
    const current = () => this.#running && generation === this.#generation;
    this.#set({ ...this.#state, status: "connecting" });
    // Events that arrive before the state read are held, then applied over it. `applyEvent`
    // drops the ones the read already covers.
    const held: EventEnvelope[] = [];
    let following = false;
    try {
      const connection = await this.#transport.connect({
        event: (envelope) => {
          if (!current()) return;
          if (following) this.#set(applyEvent(this.#state, envelope));
          else held.push(envelope);
        },
        closed: () => {
          if (current()) this.#lost();
        },
      });
      if (!current()) {
        connection.close();
        return;
      }
      this.#connection = connection;
      const snapshot = await connection.readState();
      if (!current()) return;
      let state = applySnapshot(this.#state, snapshot);
      for (const envelope of held) state = applyEvent(state, envelope);
      following = true;
      this.#attempt = 0;
      this.#set({ ...state, status: "live" });
      for (const envelope of this.#outbox.values()) this.#transmit(connection, envelope);
    } catch {
      if (current()) this.#lost();
    }
  }

  #lost(): void {
    this.#generation++;
    this.#connection?.close();
    this.#connection = null;
    this.#set({ ...this.#state, status: "offline" });
    const delay = this.#retryDelays[Math.min(this.#attempt, this.#retryDelays.length - 1)] ?? 1000;
    this.#attempt++;
    this.#cancelRetry = this.#setTimer(() => {
      this.#cancelRetry = null;
      if (this.#running) void this.#connect();
    }, delay);
  }

  #enqueue(envelope: CommandEnvelope): void {
    this.#outbox.set(envelope.commandId, envelope);
    if (this.#connection !== null && this.#state.status === "live") this.#transmit(this.#connection, envelope);
  }

  #transmit(connection: Connection, envelope: CommandEnvelope): void {
    connection.send(envelope).then(
      () => this.#accepted(envelope),
      () => {
        // Still in the outbox. The next connection sends it again with the same id.
        if (connection === this.#connection) this.#lost();
      },
    );
  }

  #accepted({ commandId, command }: CommandEnvelope): void {
    if (!this.#outbox.delete(commandId)) return;
    this.#set(withAccepted(this.#state, commandId, command));
  }

  #set(state: ClientState): void {
    if (state === this.#state) return;
    this.#state = state;
    for (const listener of this.#listeners) listener();
  }
}

function withAccepted(state: ClientState, commandId: CommandId, command: Command): ClientState {
  switch (command.type) {
    case "postMessage":
      return { ...state, outgoing: state.outgoing.filter((o) => o.commandId !== commandId) };
    case "answerAuthorization": {
      const answer = state.answers.get(command.authorizationId);
      if (answer === undefined || answer.commandId !== commandId) return state;
      return { ...state, answers: new Map(state.answers).set(command.authorizationId, { ...answer, status: "accepted" }) };
    }
    case "renameBot":
    case "$unknown":
      return state;
  }
}
