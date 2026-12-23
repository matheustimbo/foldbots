/** One client of the server. Nothing is sent once it ended. */
export interface ServerConnection {
  /** The key the client says who it is with. */
  readonly key: string;
  send(text: string): void;
  /** One text message in fragments of `size` bytes. */
  sendInPieces(text: string, size: number): void;
  sendBinary(bytes: Uint8Array): void;
  /** Bytes on the wire as they are, which need not be a frame. */
  sendRaw(bytes: Uint8Array): void;
  ping(): void;
  close(code: number, reason: string): void;
  /** Cuts the connection with no close frame, as a lost network does. */
  drop(): void;
}

export interface ConnectionHandlers {
  text(text: string): void;
  closed?(): void;
}

export interface SocketServer {
  readonly address: string;
  /** Cuts every connection and stops listening. */
  close(): Promise<void>;
}

export function serveSockets(onConnection: (connection: ServerConnection) => ConnectionHandlers): Promise<SocketServer>;

export interface SilentServer extends SocketServer {
  /** Connections taken since the start. */
  accepted(): number;
  /** Connections open now. */
  open(): number;
}

export function serveSilence(): Promise<SilentServer>;

export interface DoorServer {
  /** Where the socket beside it would be. */
  readonly address: string;
  readonly heard: readonly { readonly method: string; readonly path: string; readonly type: string | undefined; readonly body: string }[];
  close(): Promise<void>;
}

export function serveDoor(status: number, headers?: Readonly<Record<string, string>>, answer?: string): Promise<DoorServer>;
