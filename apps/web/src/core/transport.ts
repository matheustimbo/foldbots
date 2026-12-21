import type { CommandEnvelope, EventEnvelope } from "@foldbots/client-contract";
import type { CommandRefusal, Snapshot } from "./gaps.ts";

/**
 * How the client reaches the service. The real transport (not built yet) decodes the wire with
 * the contract's `decodeEventEnvelope` and encodes with `encodeCommandEnvelope`; this interface
 * speaks the decoded types so the client core never sees JSON.
 */
export interface Transport {
  /** Opens a connection. Events start flowing to `handlers.event` as soon as it resolves. */
  connect(handlers: TransportHandlers): Promise<Connection>;
}

export interface TransportHandlers {
  event(envelope: EventEnvelope): void;
  /** The connection ended. No event arrives after this. */
  closed(): void;
}

/** The service's answer to one command. Gap: the contract has no command result. */
export type SendResult = { readonly accepted: true } | { readonly accepted: false; readonly refusal: CommandRefusal };

export interface Connection {
  /** Gap: the contract has no state read (see `gaps.ts`). */
  readState(): Promise<Snapshot>;
  /**
   * Sends one command and resolves with the service's answer: accepted, or refused with a reason.
   * Rejects only when the connection fails before the answer arrives. Sending the same
   * `commandId` again has the effect of sending it once, and gets the same answer.
   */
  send(envelope: CommandEnvelope): Promise<SendResult>;
  close(): void;
}

/** The transport of a production build until the real one exists: it never connects. */
export const unavailableTransport: Transport = {
  connect: () => Promise.reject(new Error("no transport to the service yet")),
};
