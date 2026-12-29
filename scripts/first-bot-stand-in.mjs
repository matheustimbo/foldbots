// What scripts/first-bot-check.sh puts in place of the engine and of the two services: programs that
// say what the real ones say when they start, each on its own port, and do nothing else. The first
// argument is which one it is, with the version it is of behind an `@`, and the second the folder of the
// case; the rest is what scripts/first-bot.sh gave. Each writes its version into the data it opens.
import { appendFileSync, chmodSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { connect, createServer as createSocket } from "node:net";
import { dirname, join } from "node:path";

const [name, orders, ...args] = process.argv.slice(2);
const [role, version = ""] = name.split("@");
const secret = (name) => readFileSync(join(orders, name), "utf8").trim();
const after = (flag) => args[args.indexOf(flag) + 1];
const forever = () => setInterval(() => {}, 60_000);
const note = (name, line) => appendFileSync(join(orders, name), `${line}\n`);
/** Whether the case wants this of every version, or of this one. */
const told = (order) => existsSync(join(orders, order)) || (version !== "" && existsSync(join(orders, `${order}-${version}`)));
const opens = (folder) => {
  mkdirSync(folder, { recursive: true });
  appendFileSync(join(folder, "opened"), `${version}\n`);
};
process.on("SIGINT", () => process.exit(0));
process.on("SIGTERM", () => {
  if (role === "stubborn") return;
  note("ended", args[0] === "pair" ? "pair" : role);
  // What the page's service writes last: a copy that was made before its end does not have it.
  if (role === "server" && args[0] === "--config") appendFileSync(join(dirname(JSON.parse(readFileSync(after("--config"), "utf8")).store), "closed"), `${version}\n`);
  setTimeout(() => process.exit(0), role === "engine" && existsSync(join(orders, "engine-ends-slowly")) ? 2_000 : 0);
});

const engine = () => {
  // What it was started with, one line for each time: these named values and no other.
  const { PATH, HOME, SHELL } = process.env;
  note("engine-ran-with", JSON.stringify({ PATH, HOME, SHELL }));
  opens(after("--base-dir"));
  if (args[0] === "auth" && args[2] === "list") {
    const held = join(orders, "sessions");
    console.log(existsSync(held) ? readFileSync(held, "utf8").trim() : "[]");
    return;
  }
  if (args[0] === "auth" && args[2] === "revoke") {
    if (told("keeps-sessions")) process.exit(1);
    note("taken-back", `${version} ${args[3]}`);
    return;
  }
  if (args[0] === "auth") {
    note("rights", args.filter((_, at) => args[at - 1] === "--scope").join(" "));
    // The real one ends its token with an empty line.
    process.stdout.write(`${secret("session")}-node\n\n`);
    return;
  }
  if (existsSync(join(orders, "engine-fails"))) {
    // Words with no time before them, as an error that nothing caught.
    console.log(`\u001b[31mError: no space left on device\u001b[0m\n    at open (t3.mjs:1:1)\nToken: ${secret("pairing")}`);
    process.exit(1);
  }
  // What it is told before it starts, as the desktop app tells the real one.
  const { mode, shellEnvironmentPrepared, desktopBootstrapToken } = JSON.parse(readFileSync(Number(after("--bootstrap-fd")), "utf8"));
  note("told", JSON.stringify({ flag: after("--mode"), mode, shellEnvironmentPrepared, desktopBootstrapToken }));
  // Which providers it found by itself, as the real one leaves it. A case may give the whole file.
  const caches = join(after("--base-dir"), "caches");
  mkdirSync(caches, { recursive: true });
  for (const driver of ["claudeAgent", "codex"]) {
    const [found, odd] = [join(orders, `finds-${driver}`), join(orders, `leaves-${driver}`)];
    const says = existsSync(found)
      ? { installed: true, version: "2.1.355", status: "ready", auth: { status: "authenticated", email: "MADE-UP-owner@example.invalid" }, checkedAt: "2026-12-24T10:00:00.000Z" }
      : { installed: false, version: null, status: "error", auth: { status: "unknown" }, checkedAt: "2026-12-24T10:00:00.000Z", message: "Claude Agent CLI (`claude`) was not found on PATH." };
    writeFileSync(join(caches, `${driver}.json`), existsSync(odd) ? readFileSync(odd) : `${JSON.stringify({ ...says, driver }, null, 2)}\n`);
    if (existsSync(join(orders, `locks-${driver}`))) chmodSync(join(caches, `${driver}.json`), 0);
  }
  const port = Number(after("--port"));
  createServer((_, response) => response.end("{}")).listen(port, "127.0.0.1", () => {
    console.log(`[10:00:00.000] INFO (#1): Listening on http://127.0.0.1:${port}`);
    console.log(`Token: ${secret("pairing")}\nPairing URL: http://127.0.0.1:${port}/pair#token=${secret("pairing")}`);
    console.log("\n   ");
    console.log(`App link: t3code://pair?pairingUrl=${secret("pairing")}\n  \u2588\u2580 \u2584 \u2588\u2588\n  \u2580\u2580 \u2588 ${secret("pairing")}`);
    // Words with a time before them, each with one word alone that says there is a secret in them.
    for (const words of ["The token is", "Open the pairing page with", "Its secret is"]) console.log(`[10:00:00.001] INFO (#1): ${words} ${secret("pairing")}`);
  });
};

const node = () => {
  if (told("node-refuses")) {
    console.error(`foldbots-node: bot lia: refused: ${existsSync(join(orders, "node-refuses")) ? secret("node-refuses") : "by the case"}\nfoldbots-node: no bot runs`);
    process.exit(1);
  }
  if (existsSync(join(orders, "node-is-slow"))) {
    writeFileSync(join(orders, "node-began"), "");
    return forever();
  }
  if (told("node-waits")) {
    note("node-began", version);
    return setTimeout(node, 50);
  }
  console.error("foldbots-node: ready");
  if (existsSync(join(orders, "node-dies"))) process.exit(1);
  forever();
};

const server = () => {
  const { listen, store, address } = JSON.parse(readFileSync(after("--config"), "utf8"));
  const socket = join(store, "../control.sock");
  note("server-home", `${args[0] === "pair" ? "pair" : "serve"} ${process.env.HOME}`);
  if (args[0] === "pair" || args[0] === "remove") {
    const asked = connect(socket, () => asked.write(args.join(" ")));
    asked.on("data", (told) => {
      if (args[0] !== "pair") return console.log(`${told}`);
      // As the real one: the same code at both, and the second line is empty when there is no address.
      const [code, address] = `${told}`.split(" ");
      console.log(`On this computer:   http://${listen}/pair#${code}\n${address ? `On another device:  ${address}/pair#${code}\n` : ""}\nWaiting...`);
    });
    asked.on("close", () => process.exit(args[0] === "pair" ? 1 : 0));
    asked.on("error", () => process.exit(1));
    return;
  }
  // The store: what was said, and the devices that are in, a line each.
  const [said, devices] = ["said", "devices"].map((file) => join(dirname(store), file));
  const read = (file) => (existsSync(file) ? readFileSync(file, "utf8").split("\n").filter(Boolean) : []);
  opens(dirname(store));
  const [host, port] = listen.split(":");
  note("doors", `${port} ${version} ${read(devices).join(",")}`);
  // One that was killed leaves its socket, and the real one takes its place.
  rmSync(socket, { force: true });
  let made = 0;
  const control = createSocket((asked) => {
    asked.on("error", () => {});
    asked.on("data", (order) => {
      if (existsSync(join(orders, "no-link"))) return asked.destroy();
      if (!`${order}`.startsWith("remove --all")) return asked.write(`${secret("code")}${made++}${address ? ` ${address}` : ""}`);
      writeFileSync(devices, "");
      asked.end("Removed\n");
    });
  });
  control.listen(socket, () => {
    createServer((_, response) => response.end(JSON.stringify({ version, said: read(said), devices: read(devices) }))).listen(Number(port), host, () => {
      console.log(`listening on ws://${listen}`);
      if (told("server-dies")) setTimeout(() => process.exit(1), 100);
    });
  });
  process.on("exit", () => control.close());
};

// Two parts of a bot's session: one that ends when it is told to, and one that does not.
const session = () => {
  note("session", role);
  forever();
};

({ engine, node, server, session, stubborn: session })[role]();
