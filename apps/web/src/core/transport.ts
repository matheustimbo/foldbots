/**
 * How the client reaches the service: the text of frames, one frame per message, both ways. The
 * client decodes and encodes them with the contract's codec, so the socket and the mock carry the
 * same bytes and the client cannot tell them apart.
 */
export interface Transport {
  /** Opens a connection. Rejects when it cannot. */
  connect(handlers: TransportHandlers): Promise<Connection>;
}

export interface TransportHandlers {
  /** The text of one frame from the service. */
  frame(text: string): void;
  /** The other side, or the network, ended the connection. Nothing arrives after this. */
  closed(reason: string): void;
}

export interface Connection {
  /** Sends the text of one frame. Does nothing once the connection ended. */
  send(text: string): void;
  /** Ends the connection. `closed` is not called for it. */
  close(): void;
}

/** The reason the service closes with when it could not decode a frame. Those bytes are never sent again. */
export const UNDECODABLE_FRAME = "undecodableFrame";
