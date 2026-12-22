// The transport to a real service: a WebSocket, one frame of the contract per text message. The
// client says who it is with its key, as a subprotocol.
import { CLIENT_KEY_PREFIX, SUBPROTOCOL } from "@foldbots/client-contract";
import type { Transport } from "./transport.ts";

/** A normal end (RFC 6455, 7.4.1): the only code a page may give besides its own. */
const NORMAL = 1000;

export const webSocketTransport = (address: string, key: string): Transport => ({
  connect: (handlers, signal) =>
    new Promise((resolve, reject) => {
      const socket = new WebSocket(address, [SUBPROTOCOL, `${CLIENT_KEY_PREFIX}${key}`]);
      /** This side ended it, or it already told of its end. */
      let over = false;
      const end = (reason: string) => {
        if (over) return;
        over = true;
        reject(new Error("the socket closed")); // no effect once it opened
        handlers.closed(reason);
      };
      const abandon = () => {
        over = true;
        socket.close();
        reject(new Error("given up before the socket opened"));
      };
      signal.addEventListener("abort", abandon, { once: true });
      socket.addEventListener("open", () => {
        signal.removeEventListener("abort", abandon);
        resolve({
          send: (text) => {
            if (!over && socket.readyState === WebSocket.OPEN) socket.send(text);
          },
          close: () => {
            over = true;
            socket.close(NORMAL);
          },
        });
      });
      socket.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
        if (over) return;
        if (typeof data === "string") {
          handlers.frame(data);
          return;
        }
        // The contract travels as text. What this holds is unknown, so the connection starts over.
        end("");
        socket.close(NORMAL);
      });
      // An error always comes with a close, which says all there is to know.
      socket.addEventListener("close", ({ reason }) => end(reason));
    }),
});
