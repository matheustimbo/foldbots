// The transport to a real service: a WebSocket, one frame of the contract per text message.
import type { Transport } from "./transport.ts";

/** A normal end (RFC 6455, 7.4.1): the only code a page may give besides its own. */
const NORMAL = 1000;

export const webSocketTransport = (address: string): Transport => ({
  connect: (handlers) =>
    new Promise((resolve, reject) => {
      const socket = new WebSocket(address);
      /** This side ended it, or it already told of its end. */
      let over = false;
      const end = (reason: string) => {
        if (over) return;
        over = true;
        reject(new Error("the socket closed")); // no effect once it opened
        handlers.closed(reason);
      };
      socket.addEventListener("open", () => {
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
