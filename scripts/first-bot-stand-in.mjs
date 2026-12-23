// What scripts/first-bot-check.sh puts in place of the engine and of the two services: programs that
// say what the real ones say when they start, each on its own port, and do nothing else. The first
// argument is which one it is, and the folder of the case; the rest is what scripts/first-bot.sh gave.
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { connect, createServer as createSocket } from "node:net";
import { join } from "node:path";

const [role, orders, ...args] = process.argv.slice(2);
const secret = (name) => readFileSync(join(orders, name), "utf8").trim();
const after = (flag) => args[args.indexOf(flag) + 1];
const forever = () => setInterval(() => {}, 60_000);
const note = (name, line) => appendFileSync(join(orders, name), `${line}\n`);
process.on("SIGINT", () => process.exit(0));
process.on("SIGTERM", () => {
  if (role === "stubborn") return;
  note("ended", args[0] === "pair" ? "pair" : role);
  setTimeout(() => process.exit(0), role === "engine" && existsSync(join(orders, "engine-ends-slowly")) ? 2_000 : 0);
});

const engine = () => {
  // What it was started with, one line for each time: these named values and no other.
  const { PATH, HOME, SHELL } = process.env;
  note("engine-ran-with", JSON.stringify({ PATH, HOME, SHELL }));
  if (args[0] === "auth") {
    note("rights", args.filter((_, at) => args[at - 1] === "--scope").join(" "));
    // The real one ends its token with an empty line.
    process.stdout.write(`${secret("session")}-${args.includes("settings:write") ? "node" : "central"}\n\n`);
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
  // Which providers it found by itself, as the real one leaves it.
  const caches = join(after("--base-dir"), "caches");
  mkdirSync(caches, { recursive: true });
  for (const driver of ["claudeAgent", "codex"]) writeFileSync(join(caches, `${driver}.json`), JSON.stringify({ driver, installed: existsSync(join(orders, `finds-${driver}`)) }));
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
  if (existsSync(join(orders, "node-refuses"))) {
    console.error(`foldbots-node: bot lia: refused: ${secret("node-refuses")}\nfoldbots-node: no bot runs`);
    process.exit(1);
  }
  if (existsSync(join(orders, "node-is-slow"))) {
    writeFileSync(join(orders, "node-began"), "");
    return forever();
  }
  console.error("foldbots-node: ready");
  if (existsSync(join(orders, "node-dies"))) process.exit(1);
  forever();
};

const server = () => {
  const { listen, store } = JSON.parse(readFileSync(after("--config"), "utf8"));
  const socket = join(store, "../control.sock");
  note("server-home", `${args[0] === "pair" ? "pair" : "serve"} ${process.env.HOME}`);
  if (args[0] === "pair") {
    const asked = connect(socket);
    asked.on("data", (code) => console.log(`On this computer:   http://${listen}/pair#${code}\n\nWaiting...`));
    asked.on("close", () => process.exit(1));
    return;
  }
  // One that was killed leaves its socket, and the real one takes its place.
  rmSync(socket, { force: true });
  let made = 0;
  const control = createSocket((asked) => {
    asked.on("error", () => {});
    if (existsSync(join(orders, "no-link"))) asked.destroy();
    else asked.write(`${secret("code")}${made++}`);
  });
  control.listen(socket, () => {
    const [host, port] = listen.split(":");
    createServer((_, response) => response.end()).listen(Number(port), host, () => console.log(`listening on ws://${listen}`));
  });
  process.on("exit", () => control.close());
};

// Two parts of a bot's session: one that ends when it is told to, and one that does not.
const session = () => {
  note("session", role);
  forever();
};

({ engine, node, server, session, stubborn: session })[role]();
