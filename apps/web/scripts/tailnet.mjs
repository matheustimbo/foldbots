// What stands before the service when a phone calls it, for `central.mjs`: a server of TLS that does to a
// request what `tailscale serve` does. The names are made up, and only the browser of the tests knows
// where they lead. Its certificate is made in the lab's folder, and nothing else trusts it.
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { connect } from "node:net";
import { join } from "node:path";
import { createServer } from "node:tls";

/** The tailnet of the tests. Each computer of it is a name before this. */
export const TAILNET = "example-tailnet.ts.net";

/** What the proxy sets itself, and takes out when a caller sent it. */
const ITS_OWN = /^(x-forwarded-|tailscale-|forwarded:)/i;

/** The request's head as Tailscale passes it on: the `Host` is the caller's. */
function passedOn(head, host) {
  const [first, ...headers] = head.split("\r\n");
  const own = [`X-Forwarded-Host: ${host}`, "X-Forwarded-Proto: https", "X-Forwarded-For: 100.64.0.7", "Tailscale-User-Login: owner@example.com", "Tailscale-User-Name: Owner"];
  return [first, ...headers.filter((line) => !ITS_OWN.test(line)), ...own].join("\r\n");
}

export async function layTailnet(lab) {
  const [key, cert] = [join(lab, "tailnet-key.pem"), join(lab, "tailnet-cert.pem")];
  execFileSync("openssl", ["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "2", "-subj", `/CN=${TAILNET}`, "-addext", `subjectAltName=DNS:*.${TAILNET}`, "-keyout", key, "-out", cert], { stdio: "ignore" });
  /** `leads`: the port each computer's name leads to. `asked`: who asked for what, and whether with a cookie. */
  const tailnet = { leads: new Map(), asked: [] };
  const sockets = new Set();
  const server = createServer({ key: readFileSync(key), cert: readFileSync(cert) }, (caller) => {
    let read = Buffer.alloc(0);
    const hear = (bytes) => {
      read = Buffer.concat([read, bytes]);
      const end = read.indexOf("\r\n\r\n");
      if (end < 0) return;
      caller.off("data", hear);
      const head = read.subarray(0, end).toString("latin1");
      const value = (name) => new RegExp(`^${name}: *(.*)$`, "im").exec(head)?.[1];
      const host = value("host");
      tailnet.asked.push({ host, path: head.split(" ")[1], origin: value("origin"), cookie: value("cookie") !== undefined });
      const to = connect(tailnet.leads.get(host) ?? 0, "127.0.0.1");
      sockets.add(to);
      to.on("error", () => {}).on("close", () => (sockets.delete(to), caller.end()));
      caller.on("close", () => to.destroy());
      to.write(Buffer.concat([Buffer.from(passedOn(head, host), "latin1"), read.subarray(end)]));
      caller.pipe(to);
      to.pipe(caller);
    };
    sockets.add(caller);
    caller.on("data", hear).on("error", () => {}).on("close", () => sockets.delete(caller));
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address();
  tailnet.browserArgs = [`--host-resolver-rules=MAP *.${TAILNET}:443 127.0.0.1:${port}`];
  tailnet.stop = () => {
    for (const socket of sockets) socket.destroy();
    server.close();
  };
  return tailnet;
}
