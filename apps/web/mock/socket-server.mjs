// A WebSocket server for tests, in Node alone: no package of the lockfile brings one. It does the
// part of RFC 6455 a browser needs (the handshake, text and binary frames, fragments, ping, close)
// on 127.0.0.1 and a free port, and it can end a connection badly. What it says is the caller's.
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { createServer as createTcpServer } from "node:net";
import { CLIENT_KEY_MAX, CLIENT_KEY_MIN, CLIENT_KEY_PREFIX, SUBPROTOCOL } from "@foldbots/client-contract";

const ACCEPT_KEY = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"; // RFC 6455, 1.3
const KEY_SHAPE = new RegExp(`^[\\w-]{${CLIENT_KEY_MIN},${CLIENT_KEY_MAX}}$`);
const CONTINUATION = 0;
const TEXT = 1;
const BINARY = 2;
const CLOSE = 8;
const PING = 9;
const PONG = 10;

/** One unmasked frame, as a server sends it. */
function frame(opcode, payload, { final = true } = {}) {
  const { length } = payload;
  const head = Buffer.alloc(length < 126 ? 2 : length < 65_536 ? 4 : 10);
  head[0] = (final ? 0x80 : 0) | opcode;
  if (length < 126) head[1] = length;
  else if (length < 65_536) {
    head[1] = 126;
    head.writeUInt16BE(length, 2);
  } else {
    head[1] = 127;
    head.writeBigUInt64BE(BigInt(length), 2);
  }
  return Buffer.concat([head, payload]);
}

/** Takes one frame of a client, always masked, off the front of `bytes`. Null until it is whole. */
function take(bytes) {
  if (bytes.length < 2) return null;
  const short = bytes[1] & 0x7f;
  const at = short < 126 ? 2 : short === 126 ? 4 : 10;
  if (bytes.length < at + 4) return null;
  const length = short < 126 ? short : short === 126 ? bytes.readUInt16BE(2) : Number(bytes.readBigUInt64BE(2));
  const start = at + 4;
  if (bytes.length < start + length) return null;
  const payload = Buffer.from(bytes.subarray(start, start + length));
  for (let i = 0; i < length; i++) payload[i] ^= bytes[at + (i % 4)];
  return { final: (bytes[0] & 0x80) !== 0, opcode: bytes[0] & 0x0f, payload, rest: bytes.subarray(start + length) };
}

export async function serveSockets(onConnection) {
  const sockets = new Set();
  const server = createServer((_, response) => response.writeHead(426).end());
  server.on("upgrade", (request, socket) => {
    // As the central service does (crates/central/src/server.rs): no key, no connection.
    const offered = (request.headers["sec-websocket-protocol"] ?? "").split(",").map((p) => p.trim());
    const key = offered.find((p) => p.startsWith(CLIENT_KEY_PREFIX))?.slice(CLIENT_KEY_PREFIX.length) ?? "";
    if (!offered.includes(SUBPROTOCOL) || !KEY_SHAPE.test(key)) return socket.end("HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    sockets.add(socket);
    const handlers = { text: () => {}, closed: () => {} };
    let over = false;
    const end = () => {
      if (over) return;
      over = true;
      handlers.closed();
    };
    socket.on("error", () => {}); // a reset is a close, which follows
    socket.on("close", () => {
      sockets.delete(socket);
      end();
    });
    socket.on("end", () => socket.end());
    const write = (bytes) => {
      if (!over && socket.writable) socket.write(bytes);
    };
    const connection = {
      key,
      send: (text) => write(frame(TEXT, Buffer.from(text))),
      sendInPieces: (text, size) => {
        const bytes = Buffer.from(text);
        for (let at = 0; at < bytes.length; at += size) write(frame(at === 0 ? TEXT : CONTINUATION, bytes.subarray(at, at + size), { final: at + size >= bytes.length }));
      },
      sendBinary: (bytes) => write(frame(BINARY, Buffer.from(bytes))),
      sendRaw: (bytes) => write(Buffer.from(bytes)),
      ping: () => write(frame(PING, Buffer.alloc(0))),
      close: (code, reason) => {
        const said = Buffer.from(`  ${reason}`);
        said.writeUInt16BE(code, 0);
        write(frame(CLOSE, said));
        end();
        socket.end();
      },
      drop: () => {
        end();
        socket.destroy();
      },
    };
    const accept = createHash("sha1").update(`${request.headers["sec-websocket-key"]}${ACCEPT_KEY}`).digest("base64");
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\nSec-WebSocket-Protocol: ${SUBPROTOCOL}\r\n\r\n`);
    Object.assign(handlers, onConnection(connection));

    let bytes = Buffer.alloc(0);
    let parts = [];
    socket.on("data", (chunk) => {
      bytes = Buffer.concat([bytes, chunk]);
      for (let next = take(bytes); next !== null; next = take(bytes)) {
        bytes = next.rest;
        if (next.opcode === CLOSE) {
          write(frame(CLOSE, next.payload.subarray(0, 2)));
          end();
          socket.end();
        } else if (next.opcode === PING) write(frame(PONG, next.payload));
        else if (next.opcode === TEXT || next.opcode === CONTINUATION) {
          parts.push(next.payload);
          if (!next.final) continue;
          const text = Buffer.concat(parts).toString();
          parts = [];
          if (!over) handlers.text(text);
        }
      }
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    address: `ws://127.0.0.1:${server.address().port}/`,
    close: () =>
      new Promise((resolve) => {
        for (const socket of sockets) socket.destroy();
        server.close(() => resolve());
      }),
  };
}

/** Takes every TCP connection and never says a word: a WebSocket's handshake with it never ends. */
export async function serveSilence() {
  const sockets = new Set();
  let accepted = 0;
  const server = createTcpServer((socket) => {
    accepted++;
    sockets.add(socket);
    socket.on("error", () => {});
    socket.on("close", () => sockets.delete(socket));
    socket.resume();
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    address: `ws://127.0.0.1:${server.address().port}/`,
    accepted: () => accepted,
    open: () => sockets.size,
    close: () =>
      new Promise((resolve) => {
        for (const socket of sockets) socket.destroy();
        server.close(() => resolve());
      }),
  };
}

/** Answers every request over HTTP the same, and keeps what each said. */
export async function serveDoor(status, headers = {}, answer = "") {
  const heard = [];
  const server = createServer((request, response) => {
    const parts = [];
    request.on("data", (part) => parts.push(part));
    request.on("end", () => {
      heard.push({ method: request.method, path: request.url, type: request.headers["content-type"], body: Buffer.concat(parts).toString() });
      response.writeHead(status, headers).end(answer);
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    address: `ws://127.0.0.1:${server.address().port}/service`,
    heard,
    close: () =>
      new Promise((resolve) => {
        server.closeAllConnections();
        server.close(() => resolve());
      }),
  };
}
