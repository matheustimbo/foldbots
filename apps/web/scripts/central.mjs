#!/usr/bin/env node
// The production build in headless Chromium against the real central service, on loopback. Each flow
// has a service, a store and a page of its own, so they can overlap. A flow is judged twice: by what
// the page shows, and by what the service holds, read by a second client or from the stopped store.
// Usage: node scripts/central.mjs <foldbots-central> <empty private folder> [chromium path]
// `mise run web-central` builds both sides, runs this, and checks that nothing is left behind.
import assert from "node:assert/strict";
import { AsyncLocalStorage } from "node:async_hooks";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { chmodSync, cpSync, mkdirSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer, request as ask } from "node:http";
import { connect, createServer as createTcpServer } from "node:net";
import { availableParallelism } from "node:os";
import { extname, join } from "node:path";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as wait } from "node:timers/promises";
import { CLIENT_KEY_PREFIX, CONTRACT_VERSION, ChannelId, CommandId, GIVE_UP_AFTER_MS, PING_AFTER_MS, SUBPROTOCOL, decodeServiceFrame, encodeCommandEnvelope } from "@foldbots/client-contract";
import { chromium } from "playwright-core";
import { geometry } from "../../../packages/foldies/src/geometry.ts";
import { BUSY_FIRST_MS, BUSY_TRIES, RECONNECT_MAX_MS } from "../src/core/client.ts";
import { read, stands, watch } from "./approval-lock.mjs";
import { end } from "./end.mjs";
import { AGAINST, firstPaint } from "./first-paint.mjs";
import { confirm, middle, press, steady, unfold } from "./moving.mjs";
import { PlayedUpdater } from "./played-updater.mjs";
import { TAILNET, layTailnet } from "./tailnet.mjs";
import { tellable } from "./tell.mjs";

const [binary, lab, executablePath = "/usr/bin/chromium"] = process.argv.slice(2);
if (!lab) throw new Error("usage: central.mjs <foldbots-central> <empty private folder> [chromium path]");
const limit = process.env.FOLDBOTS_WEB_CENTRAL_CONCURRENCY;
const concurrency = limit === undefined ? Math.min(8, Math.max(2, availableParallelism())) : Number(limit);
if (limit !== undefined && (!/^\d+$/.test(limit) || !Number.isSafeInteger(concurrency) || concurrency < 1)) {
  throw new Error("FOLDBOTS_WEB_CENTRAL_CONCURRENCY must be a positive integer");
}
const dist = new URL("../dist/", import.meta.url).pathname;
/** The build as it is installed: a copy no one else can write. */
const web = join(lab, "web");
cpSync(dist, web, { recursive: true });
for (const name of ["", ...readdirSync(web, { recursive: true })]) chmodSync(join(web, name), 0o755);
/** For what must happen: long, because a loaded machine is slow and not wrong. */
const WITHIN = 20_000;
/** What a loaded machine may add to a wait whose length is the point. */
const SLACK = 5_000;
/** The longest the app itself waits, over all its tries, before it says a service is busy. */
const BUSY_WAITS = BUSY_FIRST_MS * (2 ** (BUSY_TRIES - 1) - 1);
/** For a page to be back after its connection broke. The app waits longer after each try, and a slow flow leaves it many. */
const BACK_WITHIN = RECONNECT_MAX_MS + WITHIN;

/** What `promise` gives, or a failure that says what never came. */
const within = (promise, never) => Promise.race([promise, wait(WITHIN, null, { ref: false }).then(() => assert.fail(`${never} in ${WITHIN / 1000} s`))]);

const flowStops = new AsyncLocalStorage();
const listen = async (server) => {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server.address().port;
};

/** Serves the build from an origin that is not the service's: the page says where the service is. */
async function serveApp(address) {
  const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2" };
  const server = createServer((request, response) => {
    const path = new URL(request.url, "http://app").pathname;
    const name = path === "/" ? "index.html" : path.slice(1);
    if (name === "favicon.ico") return response.writeHead(204).end(); // the app names no icon, and a browser asks
    if (!files.has(name)) return response.writeHead(404).end();
    const body = readFileSync(join(dist, name));
    response.writeHead(200, { "content-type": types[extname(name)] ?? "application/octet-stream" });
    response.end(name === "index.html" ? String(body).replace('name="foldbots-service" content=""', `name="foldbots-service" content="${address}"`) : body);
  });
  const files = new Set(readdirSync(dist, { recursive: true }));
  const port = await listen(server);
  flowStops.getStore().push(() => {
    server.closeAllConnections();
    server.close();
  });
  return port;
}

/** Reads what a browser sends on one connection: gives each command as its last byte comes by. */
function commandReader() {
  let held = Buffer.alloc(0);
  let socket = null; // whether the connection is a WebSocket, once its first request is whole
  return (bytes) => {
    const commands = [];
    if (socket === false) return commands;
    held = Buffer.concat([held, bytes]);
    if (socket === null) {
      const end = held.indexOf("\r\n\r\n");
      if (end < 0) return commands;
      socket = /^upgrade: *websocket\r?$/im.test(held.toString("latin1", 0, end));
      held = held.subarray(end + 4);
    }
    // A frame of a browser: two bytes, the rest of a length over 125, four bytes of mask, the text (RFC 6455, 5.2).
    while (socket && held.length >= 2) {
      const short = held[1] & 0x7f;
      const mask = { 126: 4, 127: 10 }[short] ?? 2;
      if (held.length < mask + 4) break;
      const length = short === 126 ? held.readUInt16BE(2) : short === 127 ? Number(held.readBigUInt64BE(2)) : short;
      const from = mask + 4;
      if (held.length < from + length) break;
      const text = held.subarray(from, from + length).map((byte, i) => byte ^ held[mask + (i % 4)]);
      if ((held[0] & 0x0f) === 1) commands.push(JSON.parse(text.toString()));
      held = held.subarray(from + length);
    }
    return commands;
  };
}

/**
 * The network between a page and its service: it carries bytes as they are, and can fail. What goes
 * the way that `loses` names ("toPage" or "toService") never arrives.
 */
async function layWire() {
  const pairs = new Set();
  const wire = { to: 0, loses: null, holds: false, down: false, taken: 0, mayFail: false };
  let breaking = null;
  let held = []; // what the pages are to hear later, in order
  const server = createTcpServer((page) => {
    wire.taken++;
    if (wire.down) return page.destroy();
    const service = connect(wire.to, "127.0.0.1");
    const pair = [page, service];
    pairs.add(pair);
    // What one side sent before it left still arrives: the service closes after a file.
    for (const [socket, other] of [pair, [service, page]]) socket.on("error", () => {}).on("close", () => (pairs.delete(pair), other.end()));
    const read = commandReader();
    let unheard = null; // the command whose answer the page is not to hear, and what came since
    const breaks = (done, commandId) => {
      for (const socket of pair) socket.destroy();
      done(commandId);
    };
    page.on("data", (bytes) => {
      const hit = read(bytes).find(({ command }) => command.type === breaking?.type);
      if (hit !== undefined) {
        const { way, done, first } = breaking;
        breaking = null;
        if (way === "toService") return breaks(done, hit.commandId);
        unheard = { done, first, commandId: hit.commandId, said: "" };
      }
      if (wire.loses !== "toService") service.write(bytes);
    });
    service.on("data", (bytes) => {
      if (unheard === null && wire.holds) return held.push(() => page.write(bytes));
      if (unheard === null) return wire.loses === "toPage" || page.write(bytes);
      unheard.said += bytes.toString("latin1");
      if (unheard.said.includes(unheard.commandId) && !unheard.answered) {
        const { first, done, commandId } = unheard;
        unheard.answered = true;
        Promise.resolve(first?.()).catch((error) => error).then((failed) => breaks(done, failed ?? commandId));
      }
    });
  });
  wire.port = await listen(server);
  /** The pages hear all that came since `holds`. */
  wire.frees = () => {
    wire.holds = false;
    for (const write of held) write();
    held = [];
  };
  /** Cuts every connection, with no close frame. */
  wire.drop = () => {
    for (const pair of pairs) for (const socket of pair) socket.destroy();
  };
  /**
   * The page's next command of this `type` breaks the connection it goes on: before it arrives ("toService"), or once
   * the service answered and before the page hears of it ("toPage"). Gives the id of the command, once it broke.
   * With "toPage", `first` runs while the answer is held, so that it sees what the page shows before it could know;
   * if it fails, its error is given in place of the id.
   *
   * No clock has a part in it. With `loses`, the line is silent from before the owner's presses until `drop`. A loaded
   * machine takes longer over those than the app waits on a silent line (`PING_AFTER_MS` + `GIVE_UP_AFTER_MS`): it
   * gives the line up, as it should, and then asks nothing, or `drop` finds it making another.
   */
  wire.breaksAt = (way, type, first) => new Promise((done) => (breaking = { way, type, done, first }));
  /** Cuts every connection and takes no other until `mend`. */
  wire.cut = () => {
    wire.down = wire.mayFail = true;
    wire.drop();
  };
  wire.mend = () => {
    wire.loses = null;
    wire.down = false;
  };
  flowStops.getStore().push(() => {
    wire.drop();
    server.close();
  });
  return wire;
}

/** The most devices a space takes, as the contract says it (`bounds::DEVICES_MAX`). */
const DEVICES_MAX = 32;
/** What the second client calls itself: the devices a flow counts are the others. */
const SECOND = "o outro cliente";

/** `foldbots-central` over a store of its own. With `--lab`, a seeded space, and bots that follow scripts. */
class Service {
  args = ["--lab"];

  constructor(name) {
    this.folder = join(lab, name);
    this.config = join(this.folder, "config.json");
    this.store = join(this.folder, "store", "central.db");
    this.settings = { store: this.store, listen: "127.0.0.1:0", web, space: "Casa", machine: "torre" };
    mkdirSync(this.folder, { mode: 0o700 });
    // The owner's home, with the program where `docs/install.md` puts it.
    mkdirSync(join(this.folder, ".foldbots"), { mode: 0o700 });
    symlinkSync(binary, join(this.folder, ".foldbots", "foldbots-central"));
    this.configure({});
  }

  /** Changes the configuration. The service reads it when it starts. */
  configure(more) {
    Object.assign(this.settings, more);
    writeFileSync(this.config, JSON.stringify(this.settings), { mode: 0o600 });
  }

  async start() {
    this.child = spawn(binary, ["--config", this.config, ...this.args], { env: { HOME: this.folder }, stdio: ["ignore", "pipe", "inherit"] });
    this.ended = once(this.child, "exit");
    flowStops.getStore().push(() => this.end("SIGKILL"));
    const lines = createInterface({ input: this.child.stdout });
    const ended = this.ended.then(([code]) => assert.fail(`the service ended with ${code}`));
    const [line] = await within(Promise.race([once(lines, "line"), ended]), "the service never said where it listens");
    this.port = Number(line.split(":").at(-1));
  }

  end(signal) {
    return end(this.child, signal, WITHIN);
  }

  /** One of the commands of the computer, as the owner gives it: what starts the service, with more words at the end. */
  #command(...words) {
    return this.#spawn(binary, ["--config", this.config, ...words]);
  }

  #spawn(program, args) {
    const child = spawn(program, args, { env: { HOME: this.folder, PATH: "/usr/bin:/bin" }, stdio: ["ignore", "pipe", "inherit"] });
    flowStops.getStore().push(() => child.kill("SIGKILL"));
    return child;
  }

  /** What a command says, once it ended well. */
  async command(...words) {
    const child = this.#command(...words);
    let said = "";
    child.stdout.on("data", (part) => (said += part));
    const [code] = await within(once(child, "close"), `${words[0]} never ended`);
    assert.equal(code, 0, words[0]);
    return said;
  }

  /**
   * The code of a new link, and the link for another device when there is one. `used` ends when a device got in with it.
   * With `typed`, the link is of that line, typed in the owner's shell.
   */
  async link(typed) {
    const child = typed === undefined ? this.#command("pair") : this.#spawn("/bin/sh", ["-c", typed]);
    const used = once(child, "exit").then(([code]) => assert.equal(code, 0, "pair"));
    used.catch(() => {}); // a link that no one uses is no failure
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    const next = async () => (await within(lines.next(), "pair never said its link")).value;
    const line = await next();
    const [, code] = /^On this computer: +http:\/\/127\.0\.0\.1:\d+\/pair#([\w-]{22})$/.exec(line) ?? assert.fail("pair said something else than a link");
    const there = /^On another device: +(\S+)$/.exec(await next())?.[1];
    return { code, there, used };
  }

  /** Each device that is authorised, but for the second client's: its name and its id. */
  async devices() {
    const all = [...(await this.command("devices")).matchAll(/^(\S.*)\n {2}id (\S+)$/gm)].map(([, name, id]) => ({ name, id }));
    return all.filter(({ name }) => name !== SECOND);
  }

  /** Lets in a client that is no browser: what it brings to every connection. */
  async letIn(name) {
    const { code, used } = await this.link();
    const device = await this.enters(code, name);
    await within(used, "pair never heard that the link was used");
    return device;
  }

  /** The same, by the link with this code. */
  async enters(code, name) {
    const { status, key, body } = await this.asksToEnter(code, name);
    assert.equal(status, 200, "/pair");
    return { key, headers: { authorization: `Bearer ${JSON.parse(body).token}` } };
  }

  /** What the door answers one that brings this code, and the key it brought. */
  async asksToEnter(code, name) {
    const key = randomBytes(24).toString("base64url");
    const asking = ask({ host: "127.0.0.1", port: this.port, path: "/pair", method: "POST" });
    asking.end(JSON.stringify({ code, key, name }));
    const [response] = await within(once(asking, "response"), "the service never answered /pair");
    return { status: response.statusCode, key, body: Buffer.concat(await response.toArray()).toString() };
  }

  /** Runs `use` on the store. The service locks it, so only while it is stopped. */
  onStore(use) {
    const db = new DatabaseSync(this.store);
    try {
      return use(db);
    } finally {
      db.close();
    }
  }
}

/** Another client of the same owner, straight to the service: a device of its own, unless `device` says which. */
class Client {
  static async connect(service, device, port = service.port) {
    const { key, headers } = device ?? (await service.letIn(SECOND));
    const client = new Client();
    client.replies = new Map();
    client.socket = new WebSocket(`ws://127.0.0.1:${port}/`, { protocols: [SUBPROTOCOL, `${CLIENT_KEY_PREFIX}${key}`], headers });
    client.socket.addEventListener("message", ({ data }) => {
      const frame = decodeServiceFrame(data);
      if ("commandId" in frame) client.replies.get(frame.commandId)?.(frame.reply);
    });
    const closed = once(client.socket, "close").then(() => client.leaving || assert.fail("the service closed the second client's connection"));
    await within(Promise.race([once(client.socket, "open"), closed]), "the service never took the second client's connection");
    client.id = (await client.ask({ type: "hello", contractVersion: CONTRACT_VERSION })).clientId;
    flowStops.getStore().push(() => client.socket.close());
    return client;
  }

  ask(command) {
    const commandId = CommandId(randomBytes(18).toString("base64url"));
    const reply = new Promise((resolve) => this.replies.set(commandId, resolve));
    this.socket.send(JSON.stringify(encodeCommandEnvelope({ commandId, command })));
    return within(reply, `the service never answered ${command.type}`);
  }

  leave() {
    this.leaving = true;
    this.socket.close();
  }

  state = () => this.ask({ type: "readState" });
  post = (channel, text) => this.ask({ type: "postMessage", channelId: ChannelId(channel), text, attachments: [] });
  channel = async (id) => (await this.state()).channels.find((c) => c.channelId === id);

  /** Every message of a channel, oldest first. */
  async messages(channel) {
    const all = [];
    for (let page = null; page === null || page.hasOlder; ) {
      page = await this.ask({ type: "readMessages", channelId: ChannelId(channel), ...(page && { before: all[0].messageId }) });
      all.unshift(...page.messages);
    }
    return all;
  }
}

/** Asks until `check` throws no more. */
async function until(check, ms = WITHIN) {
  const deadline = Date.now() + ms;
  for (;;) {
    try {
      return await check();
    } catch (error) {
      if (Date.now() > deadline) throw error;
      await wait(50);
    }
  }
}

/** Everything the page says of the space, as its owner reads it. */
const shown = (page) =>
  page.evaluate(() => {
    const text = (el, selector) => el.querySelector(selector)?.textContent ?? null;
    const all = (selector, read) => [...document.querySelectorAll(selector)].map(read);
    return {
      banner: text(document, ".connection-banner"),
      groups: all(".group-button", (el) => el.textContent),
      rows: all(".row", (el) => [el.closest(".rows").dataset.rows, text(el, ".row-name"), text(el, ".row-hint"), text(el, ".unread")]),
      standing: all(".standing-bot", (el) => el.textContent),
      bot: [text(document, ".conversation-header h1"), text(document, ".conversation-header .situation")],
      messages: all("[data-message]", (el) => [el.dataset.message, text(el, ".message-text"), text(el, ".message-stopped")]),
      // Each letter whose request ended, the message it stands after, and the owner's answer under it.
      ended: all(".request-ended", (el) => {
        const answer = el.nextElementSibling;
        return [el.closest("[data-message]")?.dataset.message ?? null, text(el, ".letter-from"), text(el, ".letter-question"), answer?.matches(".message-owner") ? answer.textContent : null];
      }),
      full: [...document.querySelectorAll(".composer-note")].some((el) => el.textContent.startsWith("O espaço está cheio.")),
      own: all(".column > .message-owner", (el) => (el.previousElementSibling?.matches(".letter") ? null : el.textContent)).filter((said) => said !== null), // not yet replaced by the service's copy
      requests: all(".request-card", (el) => text(el, ".letter-question")),
    };
  });
/** The frames of the contract each page sent and received, on every connection it made, as far as they were told of here. */
const traffic = new WeakMap();
/**
 * Those frames, up to now. The browser tells of a frame after it went, and the service may have acted on it by then. The
 * page answers a question only after all it told before, so with its answer nothing that went is missing.
 */
const framesOf = async (page) => {
  await page.evaluate(() => null);
  return traffic.get(page);
};
/** The pages the service may refuse at its door: only there may the browser's console say so. */
const mayBeRefused = new WeakSet();
const refusable = (page) => (mayBeRefused.add(page), page);
/** The connections a page tried, as far as the browser told of them. */
const triedBy = (page) => traffic.get(page).tried;
const sentBy = async (page, type) => (await framesOf(page)).sent.map((f) => f.command).filter((c) => c.type === type);
/** The texts the page posted and has no answer about. */
const unanswered = async (page) => {
  const { sent, received } = await framesOf(page);
  const answered = new Set(received.map(({ commandId }) => commandId));
  return sent.filter(({ command, commandId }) => command.type === "postMessage" && !answered.has(commandId)).map(({ command }) => command.text);
};
const welcomes = async (page) => (await framesOf(page)).received.flatMap(({ reply }) => (reply?.type === "welcome" ? [reply.clientId] : []));
const texts = async (page) => (await shown(page)).messages.map(([, text]) => text);
const times = (list, text) => list.filter((t) => t === text).length;

/** The page shows the channel's messages as the service holds them, each once and in order. */
const showsWhatIsHeld = (page, client, channel) =>
  until(async () => {
    const { messages, own } = await shown(page);
    const held = await client.messages(channel);
    assert.deepEqual(
      messages.map(([id, text, stopped]) => [id, text, stopped !== null]),
      held.map((m) => [m.messageId, m.text, m.state === "failed"]),
    );
    assert.deepEqual(own, []);
    return held;
  });

const say = async (page, text) => {
  await page.getByRole("textbox", { name: /^Mensagem para/ }).fill(text);
  await page.keyboard.press("Enter");
};
/** The answers to requests that the page sent. */
const answersOf = (page) => sentBy(page, "answerBotRequest");
/**
 * The second in which no letter answers does not begin before `release`: it counts from when the page draws, and until
 * then this page is given no frame. A loaded machine takes longer than that from one
 * press to the next, and what is pressed after it says nothing of it. How long it is, moving.mjs checks.
 */
const holdTheLock = async (page) => {
  await page.evaluate(() => {
    const { requestAnimationFrame, cancelAnimationFrame } = window;
    const held = new Map();
    let last = 0;
    window.requestAnimationFrame = (run) => (held.set(--last, run), last);
    window.cancelAnimationFrame = (id) => void (held.delete(id) || cancelAnimationFrame.call(window, id));
    window.releaseTheLock = () => {
      Object.assign(window, { requestAnimationFrame, cancelAnimationFrame });
      for (const run of held.values()) requestAnimationFrame.call(window, run);
    };
  });
  return () => page.evaluate(() => window.releaseTheLock());
};
/** The bots of the lab answer in pieces: this is the end of one answer. */
const answerTo = (text) => `You said: ${text}. I am a bot of the lab, and this is all I do.`;

const flows = {
  async "opens on the seeded space"({ open, client }) {
    const page = await open();
    const { bots, channels } = await client.state();
    const now = await shown(page);
    assert.equal(await page.locator(".home h1").textContent(), "Lume");
    // Bento is pinned. A bot goes by what it does, and then by its name.
    assert.deepEqual(now.rows.slice(0, 2), [["talks", "Release Bento", "Você: Can you fix the HEIC test?", null], ["talks", "Alerts Lola", "No alert since yesterday.", "1 mensagem não lida"]]);
    assert.deepEqual(now.rows.slice(2).map(([group, name]) => [group, name]).sort(), [["talks", "#Release"], ["talks", "Nino"]]);
    assert.equal(now.rows.length, channels.length);
    // Nothing is open, and nobody needs the owner.
    assert.equal(await page.locator(".empty-side h2").textContent(), "Ninguém precisa de você agora.");
    await page.getByRole("button", { name: /^Release Bento/ }).click();
    await showsWhatIsHeld(page, client, "ch_bento");
    assert.deepEqual(bots.map((b) => b.name), ["Bento", "Lola", "Nino"]);
    assert.deepEqual(await texts(page), ["Good morning", "Can you fix the HEIC test?"]);
  },

  async "a theme that is fixed is there from the first paint, before the app"({ open }) {
    const page = await open();
    const seen = new Set();
    for (const [theme, device] of AGAINST) {
      const { isAlone, first, then } = await firstPaint(page, theme, device);
      assert.ok(isAlone, "the app was there already");
      assert.equal(first, then, `${theme} on a ${device} device`);
      seen.add(first);
    }
    assert.equal(seen.size, 3, "one for each theme");
  },

  async "a message of the owner lands once"({ open, client, service, wire }) {
    const page = await open("ch_nino");
    await say(page, "Olá 👩\u200D💻, uma vez");
    await page.getByText(answerTo("Olá 👩\u200D💻, uma vez")).first().waitFor();
    const held = await showsWhatIsHeld(page, client, "ch_nino");
    assert.deepEqual(held.map((m) => m.text), ["Olá 👩\u200D💻, uma vez", answerTo("Olá 👩\u200D💻, uma vez")]);
    await page.reload();
    await showsWhatIsHeld(page, client, "ch_nino");
    const [before, after, ...more] = await welcomes(page);
    assert.ok(before);
    assert.deepEqual([after, more], [before, []], "the reloaded page is the same client");
    assert.equal(times(await texts(page), "Olá 👩\u200D💻, uma vez"), 1);
    wire.mayFail = true; // the page is still open, and tries again
    await service.end("SIGTERM");
    assert.equal(service.onStore((db) => db.prepare("SELECT count(*) AS n FROM messages WHERE text = ?").get("Olá 👩\u200D💻, uma vez").n), 1);
  },

  async "a request is read whole, approved with its token, and only once"({ open, client, service, wire }) {
    const page = await open("ch_bento");
    // The request of the lab fits a common window. In this one it takes a scroll to read.
    await page.setViewportSize({ width: 1440, height: 400 });
    await page.addInitScript(watch);
    await page.reload();
    await say(page, "ask");
    const approve = page.getByRole("log").getByRole("button", { name: "Aprovar", exact: true });
    await unfold(page);
    await approve.waitFor();
    const heading = await page.locator(".request-card h3").textContent();
    const [request] = (await client.state()).requests;
    const detail = page.locator(".request-detail");
    for (const line of ["git push origin fix/tile-stack", "/srv/lume", "The tests pass on this branch."]) await detail.getByText(line).waitFor();

    // A token of another client's read is not this client's.
    const theirs = await Client.connect(service);
    const token = (await theirs.ask({ type: "readRequest", requestId: request.requestId })).approvalToken;
    const answer = (who, approvalToken) => who.ask({ type: "answerBotRequest", requestId: request.requestId, reply: { answer: "approveOnce", approvalToken } });
    assert.deepEqual(await answer(client, token), { type: "commandRejected", reason: "notShown" });
    assert.equal((await client.state()).requests.length, 1);

    // Part of it was on screen by now. The approval waits for the rest, and then waits no more.
    const unread = await stands(page, "Aprovar");
    assert.deepEqual([unread.whole, unread.enabled], [false, false], `opened with ${unread.seen} of ${unread.all} lines seen`);
    await read(page, async () => {
      const now = await stands(page, "Aprovar");
      assert.ok(now.whole || !now.enabled, `an approval is offered with "${now.missing}" never on screen`);
      return now.whole;
    });
    await until(async () => assert.deepEqual(await stands(page, "Aprovar").then((now) => [now.whole, now.enabled]), [true, true]));
    await press(page, approve);
    await page.getByRole("log").locator(".request-ended").getByText("Respondido", { exact: true }).waitFor();
    await page.getByText("You said yes, once.").first().waitFor();
    assert.equal(await page.locator(".receipt:not([inert])").count(), 0);
    await page.locator(".receipt").waitFor({ state: "detached" });
    assert.deepEqual((await shown(page)).requests, []);
    assert.deepEqual((await client.state()).requests, []);
    assert.equal(heading, "Posso rodar este comando?", "the heading is in the owner's language");

    const given = (await framesOf(page)).received.findLast((f) => f.reply?.type === "requestRead").reply.approvalToken;
    assert.deepEqual((await answersOf(page)).map((c) => c.reply), [{ answer: "approveOnce", approvalToken: given }]);
    assert.deepEqual(await answer(theirs, token), { type: "commandRejected", reason: "requestEnded" });

    const me = (await welcomes(page)).at(-1);
    wire.mayFail = true; // the page is still open, and tries again
    await service.end("SIGTERM");
    const resolution = service.onStore((db) => db.prepare("SELECT resolution FROM requests WHERE request_id = ?").get(request.requestId).resolution);
    assert.deepEqual(JSON.parse(resolution), { by: "client", clientId: me, answer: "approveOnce" });
  },

  async "a request is a sign in the list, and is answered in its conversation"({ open, client }) {
    const page = await open();
    await client.post("ch_nino", "ask");
    await until(async () => assert.deepEqual((await shown(page)).standing, ["Nino"]));
    const { requests } = await client.state();
    const waiting = async () => (await shown(page)).rows.filter(([group]) => group === "waiting").map(([, name, hint]) => [name, hint]);
    assert.deepEqual(await waiting(), [["Nino", requests[0].summary]]);
    assert.equal(await page.getByRole("button", { name: "Aprovar" }).count(), 0);
    assert.deepEqual(await sentBy(page, "readRequest"), [], "the list does not read the request");
    await page.locator(".standing-bot").click();
    await press(page, page.getByRole("log").getByRole("button", { name: "Aprovar", exact: true }));
    await page.getByRole("log").getByText("You said yes, once.").waitFor();
    assert.equal((await answersOf(page)).length, 1);
    assert.deepEqual((await client.state()).requests, []);
    await until(async () => assert.deepEqual([await waiting(), (await shown(page)).ended.map(([, ...line]) => line)], [[], [["Respondido", "Posso rodar este comando?", "Aprovar"]]]));
  },

  async "with two questions open, the owner's text goes where the line over the field says"({ open, client }) {
    const page = await open("ch_nino");
    const log = page.getByRole("log");
    const line = page.locator(".going-to-question");
    const asked = async () => (await client.state()).requests.map((r) => r.requestId);
    const wonder = async (question, count) => {
      await client.post("ch_nino", `wonder ${question}`);
      await log.locator(".request-card").filter({ hasText: question }).waitFor();
      const ids = await asked();
      assert.equal(ids.length, count);
      return ids;
    };
    const [older] = await wonder("How many tries?", 1);
    const newer = (await wonder("Which branch?", 2)).find((id) => id !== older);
    const inWords = (question) => log.locator(".request-card").filter({ hasText: question }).getByRole("button", { name: "Responder com suas palavras" });
    const field = page.locator(".composer textarea");
    const answered = async () => (await answersOf(page)).map((c) => [c.requestId, JSON.stringify(c.reply)]);

    // Nothing was chosen: it is a message, and both questions go on waiting.
    await say(page, "só uma nota");
    await log.getByText(answerTo("só uma nota")).waitFor();
    assert.deepEqual([await answered(), (await asked()).length], [[], 2]);

    // Each came while the conversation was open: the owner opens it to answer it.
    for (const question of ["How many tries?", "Which branch?"]) await unfold(page, question);

    // The older one is chosen, and a third arrives while the owner writes: the text stays with the older.
    await press(page, inWords("How many tries?"));
    assert.equal(await line.textContent(), "How many tries?");
    await field.pressSequentially("Três ");
    const third = (await wonder("Who reviews it?", 3)).find((id) => id !== older && id !== newer);
    await field.pressSequentially("vezes");
    assert.equal(await line.textContent(), "How many tries?");
    await field.press("Enter");
    await until(async () => assert.deepEqual((await asked()).sort(), [newer, third].sort()));
    assert.deepEqual((await answered()).map(([id]) => id), [older]);

    await unfold(page, "Who reviews it?");
    await press(page, inWords("Who reviews it?"));
    await field.fill("A Lola");
    await field.press("Enter");
    await until(async () => assert.deepEqual(await asked(), [newer]));
    const both = await answered();
    assert.deepEqual(both.map(([id]) => id), [older, third]);
    for (const [i, text] of ["Três vezes", "A Lola"].entries()) assert.ok(both[i][1].includes(`"${text}"`));
    assert.deepEqual((await client.messages("ch_nino")).filter((m) => ["Três vezes", "A Lola"].includes(m.text)), [], "an answer is no message");
  },

  async "a request that arrives while the owner writes a message does not take it"({ open, client }) {
    const page = await open("ch_nino");
    const field = page.getByRole("textbox", { name: /^Mensagem para/ });
    await field.pressSequentially("Pode ");
    await client.post("ch_nino", "wonder May I delete the old data?");
    await page.getByRole("log").locator(".request-card").waitFor();
    await field.pressSequentially("seguir");
    await field.press("Enter");
    await until(async () => assert.equal(times((await client.messages("ch_nino")).map((m) => m.text), "Pode seguir"), 1));
    assert.equal((await client.state()).requests.length, 1, "the question still waits");
    assert.deepEqual(await answersOf(page), []);
  },

  async "a request that arrives is closed, and a click where a button was answers no other"({ open, client }) {
    await client.post("ch_nino", "ask");
    await until(async () => assert.equal((await client.state()).requests.length, 1));
    const page = await open("ch_nino");
    const log = page.getByRole("log");
    const approve = log.getByRole("button", { name: "Aprovar", exact: true });
    await until(async () => assert.equal(await approve.isEnabled(), true));
    await steady(page);
    const spot = await middle(approve);
    const [first] = (await client.state()).requests;
    await client.post("ch_nino", "ask");
    const closed = page.locator(".letter-closed");
    await closed.waitFor({ state: "attached" });
    const second = (await client.state()).requests.find((r) => r.requestId !== first.requestId);
    const reads = async () => (await sentBy(page, "readRequest")).map((c) => c.requestId);
    // The conversation is short: nothing but the space around the letters keeps this one there. No lock is left.
    await wait(1500);
    assert.deepEqual([await approve.count(), await closed.count(), (await reads()).includes(second.requestId)], [1, 1, false]);
    const now = await middle(approve);
    assert.ok(spot.every((n, i) => Math.abs(n - now[i]) <= 1), `Aprovar went from ${spot} to ${now}`);
    await page.mouse.click(...spot);
    await until(async () => assert.deepEqual((await client.state()).requests.map((r) => r.requestId), [second.requestId]));
    assert.deepEqual((await answersOf(page)).map((c) => [c.requestId, c.reply.answer]), [[first.requestId, "approveOnce"]]);

    // Two of them open, and a double click on one.
    await client.post("ch_nino", "ask");
    await until(async () => assert.equal(await closed.count(), 2));
    await unfold(page);
    await unfold(page);
    const refuse = log.getByRole("button", { name: "Negar", exact: true });
    await until(async () => assert.equal(await refuse.count(), 2));
    await refuse.last().scrollIntoViewIfNeeded();
    await steady(page);
    const last = await middle(refuse.last());
    await page.mouse.dblclick(...last, { delay: 30 });
    await wait(300);
    assert.equal((await client.state()).requests.length, 2, "a double click only asks");
    await wait(1100);
    await page.mouse.dblclick(...last, { delay: 30 });
    await until(async () => assert.equal((await client.state()).requests.length, 1));
    await wait(300);
    assert.equal((await answersOf(page)).filter((c) => c.reply.answer === "deny").length, 1);
    assert.equal((await client.state()).requests.length, 1);
  },

  async "a key or a click on a button right after a request arrives answers nothing"({ open, client }) {
    await client.post("ch_nino", "ask");
    await until(async () => assert.equal((await client.state()).requests.length, 1));
    const page = await open("ch_nino");
    const refuse = page.getByRole("log").getByRole("button", { name: "Negar", exact: true });
    await refuse.waitFor();
    await steady(page);
    const spot = await middle(refuse);
    await refuse.focus();
    const release = await holdTheLock(page);
    await client.post("ch_nino", "ask");
    await page.locator(".letter-closed").waitFor({ state: "attached" });
    for (const key of ["Enter", "Space"]) await page.keyboard.press(key);
    await page.mouse.click(...spot);
    const waits = await page.evaluate(() => [document.querySelector("[data-moved]") !== null, document.activeElement.getAttribute("aria-disabled")]);
    assert.deepEqual(await answersOf(page), []);
    assert.deepEqual(waits, [true, "true"], "they came within the second");
    await page.getByText("A conversa acabou de mudar. Os botões voltam em um segundo.").waitFor();
    await release();
    await steady(page);
    await refuse.focus();
    await page.keyboard.press("Enter");
    await page.locator("[data-asking=ready]").waitFor();
    assert.deepEqual(await answersOf(page), [], "the first press only asks");
    await page.keyboard.press("Enter");
    await until(async () => assert.deepEqual((await answersOf(page)).map((c) => c.reply.answer), ["deny"]));
  },

  async "without the guard of the screen, the client still takes no answer to another request right after one"({ newPage, letIn, origin, client }) {
    for (let i = 1; i <= 2; i++) {
      await client.post("ch_nino", "ask");
      await until(async () => assert.equal((await client.state()).requests.length, i));
    }
    const page = await newPage();
    // The screen's guard asks what was pressed. Here it never finds out.
    await page.addInitScript(() => {
      const closest = Element.prototype.closest;
      Element.prototype.closest = function (selector) {
        return selector.includes(".going-to button") ? null : closest.call(this, selector);
      };
    });
    await letIn(page);
    await page.goto(`${origin}/#/c/ch_nino`);
    const refuse = page.getByRole("log").getByRole("button", { name: "Negar", exact: true });
    await until(async () => assert.equal(await refuse.count(), 2));
    // What approves is one press. Both are offered once all of each was on screen.
    const approve = page.locator(".answer-approves:enabled").filter({ hasText: /^Aprovar$/ });
    for (const letter of await page.locator("[data-asks]").all()) await letter.scrollIntoViewIfNeeded();
    await until(async () => assert.equal(await approve.count(), 2));
    await approve.evaluateAll((buttons) => buttons.forEach((button) => button.click()));
    await page.getByText("Sua resposta não saiu. Tente de novo em um instante.").waitFor();
    await until(async () => assert.equal((await client.state()).requests.length, 1));
    assert.equal((await answersOf(page)).length, 1);
    await confirm(page, refuse);
    await until(async () => assert.equal((await client.state()).requests.length, 0));
  },

  async "a refusal shows its sentence"({ open, client, service, wire }) {
    const page = await open("ch_nino");
    // Blank to the contract and not to the browser's own `trim`: a next line, U+0085. The page
    // does not send what the service would refuse.
    assert.deepEqual(await client.post("ch_nino", "\u0085"), { type: "commandRejected", reason: "invalid" });
    await say(page, "\u0085");
    assert.equal(await page.getByRole("button", { name: "Enviar mensagem" }).isDisabled(), true);
    assert.deepEqual(await sentBy(page, "postMessage"), []);
    assert.deepEqual(await client.messages("ch_nino"), []);

    // The 100,000 commands the service remembers of a client would take over half an hour to send.
    wire.mayFail = true;
    await service.end("SIGTERM");
    service.onStore((db) => db.exec("UPDATE clients SET remembered = 100000"));
    await service.start();
    wire.to = service.port;
    const second = await Client.connect(service);
    await until(async () => assert.equal((await shown(page)).banner, null));
    await say(page, "não cabe");
    await page.getByText("Não enviada. O serviço está ocupado agora.").waitFor({ timeout: BUSY_WAITS + WITHIN });
    assert.deepEqual(await second.messages("ch_nino"), []);
  },

  async "a page of another origin is kept out of the owner's own browser, and sees what it would of a service that is down"({ appPort, newPage, open, origin, wire, service }) {
    wire.mayFail = true; // the browser writes the refused upgrade down, for its developer
    const own = await open();
    const [key] = await keysOf(own);
    /** Opens the socket by hand with the key of the app: the browser puts its cookie on it, whoever asks. */
    const opens = (page) =>
      page.evaluate(
        ([url, ...protocols]) =>
          new Promise((resolve) => {
            const socket = new WebSocket(url, protocols);
            socket.onopen = () => (socket.close(), resolve(true));
            socket.onerror = () => resolve(false);
          }),
        [`${origin.replace("http", "ws")}/service`, SUBPROTOCOL, `${CLIENT_KEY_PREFIX}${key}`],
      );
    assert.equal(await opens(own), true, "from the service's own page it opens");
    // The first proves the door: another port is the same site, so the browser sends the owner's cookie along. To the second
    // it sends none (`SameSite=Strict`), which alone would keep it out: that one is here for what its page says and does.
    for (const host of ["127.0.0.1", "localhost"]) {
      const before = wire.taken;
      const page = await newPage(own.context());
      await page.goto(`http://${host}:${appPort}/`);
      await page.getByText("O computador do FoldBots não respondeu.").waitFor();
      assert.ok(wire.taken > before);
      const { sent, received } = await framesOf(page);
      assert.deepEqual([sent, received], [[], []], "it was never let in");
      assert.ok(triedBy(page) > 0, "what it heard of the door is no answer, so it tried");
      assert.equal(await opens(page), false, host);
    }
    assert.equal((await service.devices()).length, 1);
    assert.equal((await shown(own)).banner, null);
  },

  async "a page of another origin gets nothing of the app into a frame"({ open, origin }) {
    const own = await open();
    const framed = async (address) => {
      const server = createServer((_, response) => response.writeHead(200, { "content-type": "text/html" }).end(`<iframe src="${address}"></iframe>`));
      flowStops.getStore().push(() => server.close());
      const port = await listen(server);
      // The browser writes down that it refused, and that is no error of the app's: `newPage` would take it for one.
      const page = await own.context().newPage();
      await page.goto(`http://127.0.0.1:${port}/`, { waitUntil: "load" });
      return page.frames()[1];
    };
    const textOf = (frame) => frame.evaluate(() => document.body.textContent);
    // A frame does show what lets it.
    const plain = createServer((_, response) => response.writeHead(200, { "content-type": "text/html" }).end("dentro"));
    flowStops.getStore().push(() => plain.close());
    const lets = await framed(`http://127.0.0.1:${await listen(plain)}/`);
    await until(async () => assert.equal(await textOf(lets), "dentro"));
    for (const path of ["/", "/pair"]) {
      const frame = await framed(`${origin}${path}`);
      await until(async () => assert.match(frame.url(), /^chrome-error:/)); // the browser's own page in its place
      assert.doesNotMatch(await textOf(frame), /Lume|Nino|FoldBots/, path);
    }
  },

  async "a tab past the most the service takes says so, and gets in when another closes"({ origin, newPage, open, service }) {
    const page = await open();
    const [key] = await keysOf(page);
    const cookie = (await page.context().cookies()).map(({ name, value }) => `${name}=${value}`).join("; ");
    const { port } = new URL(origin);
    const tabs = await Promise.all(Array.from({ length: 7 }, () => Client.connect(service, { key, headers: { origin, cookie } }, port)));
    const ninth = await newPage(page.context());
    await ninth.goto(`${origin}/`);
    await ninth.getByText("O serviço já tem todas as conexões que aceita. Feche outra aba do FoldBots.").waitFor();
    tabs[0].leave();
    await ninth.locator(".app").waitFor();
    assert.deepEqual(await welcomes(ninth), await welcomes(page), "it is the same client");
  },

  async "a message that failed says why, and still does after a reload"({ open, client }) {
    const page = await open("ch_nino");
    await say(page, "fail");
    await page.getByText("I started on this and").first().waitFor();
    const stopped = async () => (await shown(page)).messages.map(([, text, why]) => [text, why]);
    const both = [["fail", null], ["I started on this and", "Parou antes de terminar esta mensagem. O bot parou de trabalhar."]];
    await until(async () => assert.deepEqual(await stopped(), both));
    assert.equal((await client.messages("ch_nino")).at(-1).failure, "stopped");
    await page.reload();
    await until(async () => assert.deepEqual(await stopped(), both));
  },

  async "how a request ended stays where the bot asked, after a reload too"({ open, client }) {
    const page = await open("ch_nino");
    await say(page, "antes");
    await page.getByText(answerTo("antes")).first().waitFor();
    await say(page, "ask");
    await unfold(page);
    await confirm(page, page.getByRole("log").getByRole("button", { name: "Negar", exact: true }));
    await page.getByRole("log").getByText("You said no.").waitFor();
    await say(page, "depois");
    await page.getByRole("log").getByText(answerTo("depois")).waitFor();
    const held = await showsWhatIsHeld(page, client, "ch_nino");
    const asked = held.find((m) => m.text === "ask").messageId;
    const line = [[asked, "Respondido", "Posso rodar este comando?", "Negar"]];
    assert.deepEqual((await shown(page)).ended, line);
    const kept = await client.ask({ type: "readEndedRequests", channelId: ChannelId("ch_nino") });
    assert.deepEqual(kept.requests.map(({ request, resolution }) => [request.kind, request.place, resolution.by]), [["runCommand", { after: asked }, "client"]]);
    await page.reload();
    await until(async () => assert.deepEqual((await shown(page)).ended, line));
    // Another client of the owner reads the same line, and that the answer was not its own.
    const other = await open("ch_nino");
    await until(async () => assert.deepEqual((await shown(other)).ended, [[asked, "Respondido em outro aparelho", "Posso rodar este comando?", "Negar"]]));
  },

  async "a service that goes silent is noticed within the contract's bound"({ open, wire }) {
    const page = await open("ch_nino");
    await until(async () => assert.equal((await shown(page)).banner, null));
    const pings = async () => (await sentBy(page, "ping")).length;
    const before = await pings();
    // The page's bytes still go, no socket closes, and no command of the owner waits.
    wire.loses = "toPage";
    const since = Date.now();
    const bound = PING_AFTER_MS + GIVE_UP_AFTER_MS;
    await until(async () => assert.equal((await shown(page)).banner, "Sem conexão. Tentando de novo…"), bound + SLACK);
    const took = Date.now() - since;
    console.log(`     a silent service was noticed in ${(took / 1000).toFixed(1)} s, of ${bound / 1000} s`);
    assert.ok(took <= bound + SLACK, `it took ${took} ms`);
    assert.equal((await pings()) - before, 1);
    wire.mayFail = true;
    wire.mend();
    wire.drop(); // the connection it was making in the silence
    await until(async () => assert.equal((await shown(page)).banner, null));
  },

  async "a full space is said, with what it stopped, and keeps what the owner wrote until there is room"({ open, service, wire }) {
    wire.mayFail = true;
    await service.end("SIGTERM");
    // An empty store takes some 340 kB of it.
    service.configure({ storedBytes: 400_000 });
    await service.start();
    wire.to = service.port;
    const second = await Client.connect(service);
    const page = await open("ch_nino");
    assert.equal((await shown(page)).full, false);
    // Nino writes small pieces for a minute. What Lola writes meanwhile fills the space.
    await say(page, "flood");
    await page.getByText("0123456789ab").first().waitFor();
    for (let i = 0; i < 25; i++) await second.post("ch_lola", "long");
    const says = async (who) => {
      const { full, messages } = await shown(who);
      assert.deepEqual([full, messages.find(([, text]) => text?.startsWith("0123456789ab"))?.[2]], [true, "Parou antes de terminar esta mensagem. O espaço está cheio."]);
    };
    await until(() => says(page));
    assert.equal((await second.state()).spaceFull, true);
    await page.reload();
    await until(() => says(page));
    await say(page, "ainda cabe?");
    await page.getByText("Não enviada. O espaço está cheio.").waitFor();
    assert.equal((await second.messages("ch_nino")).some(({ text }) => text === "ainda cabe?"), false);
    // The way out the page names, which takes no message: a larger bound, and a restart.
    await service.end("SIGTERM");
    service.configure({ storedBytes: 3_000_000 });
    await service.start();
    wire.to = service.port;
    await until(async () => {
      const { full, banner, own } = await shown(page);
      assert.deepEqual([full, banner, own.length], [false, null, 1]);
    });
    await press(page, page.getByRole("button", { name: "Tentar de novo" }));
    const after = await Client.connect(service);
    await until(async () => assert.equal(times((await after.messages("ch_nino")).map((m) => m.text), "ainda cabe?"), 1));
    await until(async () => assert.deepEqual((await shown(page)).own, []));
  },

  async "a dropped socket loses nothing and doubles nothing"({ open, client, wire }) {
    const page = await open("ch_bento");
    // More than one page of history, and the owner at its start.
    for (let i = 0; i < 10; i++) await client.post("ch_bento", `nota ${i}`);
    await page.getByText(answerTo("nota 9")).first().waitFor();
    await showsWhatIsHeld(page, client, "ch_bento");

    const heldTimes = async (text) => times((await client.messages("ch_bento")).map((m) => m.text), text);

    // One message leaves the page and never reaches the service. Another is written with no connection.
    wire.loses = "toService";
    await say(page, "no caminho");
    await until(async () => assert.equal((await sentBy(page, "postMessage")).filter((c) => c.text === "no caminho").length, 1));
    wire.cut();
    await until(async () => assert.equal((await shown(page)).banner, "Sem conexão. Tentando de novo…"));
    await say(page, "sem linha");
    await client.post("ch_bento", "enquanto isso");
    await client.post("ch_lola", "e aqui também");
    assert.deepEqual([await heldTimes("no caminho"), await heldTimes("sem linha")], [0, 0]);
    wire.mend();
    await until(async () => assert.deepEqual([await heldTimes("no caminho"), await heldTimes("sem linha")], [1, 1]));

    // The service takes the message, and the page never hears so. Only once it heard of the ones before: a channel
    // sends one text at a time, so without their answers this one would not leave the page.
    await until(async () => assert.deepEqual(await unanswered(page), []));
    wire.loses = "toPage";
    await say(page, "no escuro");
    await until(async () => assert.equal(await heldTimes("no escuro"), 1));
    wire.cut();
    await until(async () => assert.equal((await shown(page)).banner, "Sem conexão. Tentando de novo…"));
    wire.mend();

    const written = ["no caminho", "sem linha", "no escuro"];
    for (const text of [...written, "enquanto isso"]) await until(async () => assert.equal(await heldTimes(answerTo(text)), 1));
    await until(async () => assert.equal((await client.messages("ch_lola")).at(-1).text, answerTo("e aqui também")));
    await endsAsAFreshLoad(page, { open, client });
    for (const text of written) assert.deepEqual([await heldTimes(text), times(await texts(page), text)], [1, 1], text);
  },

  async "a killed service comes back to the same state"({ open, client, service, wire }) {
    const page = await open("ch_bento");
    await say(page, "silent");
    await page.getByText("Let me think about").first().waitFor();
    // The service takes a message, and is killed before the page hears so.
    wire.loses = "toPage";
    wire.mayFail = true;
    await say(page, "ask");
    await until(async () => assert.equal((await client.state()).requests.length, 1));
    await service.end("SIGKILL");
    wire.drop();
    wire.mend();
    await service.start();
    wire.to = service.port;
    const again = await Client.connect(service);
    await unfold(page); // it came while the conversation was open
    await page.getByRole("log").getByRole("button", { name: "Aprovar", exact: true }).waitFor();
    await endsAsAFreshLoad(page, { open, client: again });
    const { messages, requests } = await shown(page);
    assert.equal(times(messages.map(([, text]) => text), "ask"), 1);
    assert.equal(requests.length, 1);
    // Nobody writes it any more.
    const stopped = messages.find(([, text]) => text?.startsWith("Let me think"));
    assert.equal(stopped[2], "Parou antes de terminar esta mensagem. O serviço parou e começou de novo.");
  },

  async "reading moves the marker, and it stays"({ open, client }) {
    const unread = async (page) => (await shown(page)).rows.find(([, name]) => name === "Alerts Lola")[3];
    const page = await open("ch_bento");
    assert.equal(await unread(page), "1 mensagem não lida");
    assert.deepEqual([(await client.channel("ch_lola")).unread, (await client.channel("ch_lola")).readUpTo], [1, null]);
    await page.getByRole("button", { name: /^Alerts Lola/ }).click();
    await until(async () => assert.equal(await unread(page), null));
    const { unread: left, readUpTo } = await client.channel("ch_lola");
    assert.deepEqual([left, readUpTo], [0, (await client.messages("ch_lola")).at(-1).messageId]);
    await page.goto(page.url().replace("ch_lola", "ch_bento"));
    await page.reload();
    await showsWhatIsHeld(page, client, "ch_bento");
    assert.equal(await unread(page), null);
  },

  async "the service serves the app itself, under a policy the app keeps"({ newPage, letIn, service }) {
    const watchPolicy = () => {
      globalThis.refused = [];
      document.addEventListener("securitypolicyviolation", (e) => globalThis.refused.push(`${e.effectiveDirective} ${e.blockedURI}`));
    };
    const page = await newPage();
    await page.addInitScript(watchPolicy);
    const answers = [];
    // A link is opened in a tab of its own, which is closed by the time the answers are judged.
    const lets = [];
    page.context().on("response", (response) => {
      answers.push(response);
      if (response.request().method() === "POST" && response.url().endsWith("/pair")) lets.push(Promise.all([response.headerValue("set-cookie"), response.json()]));
    });
    for (const [i, [at, colorScheme, name]] of [["127.0.0.1", "dark", "/"], ["localhost", "light", "/pair"]].entries()) {
      await page.emulateMedia({ colorScheme });
      await letIn(page, `http://${at}:${service.port}`);
      await page.goto(`http://${at}:${service.port}${name}#/c/ch_nino`);
      await page.locator(".app").waitFor();
      await say(page, `por ${at}`);
      await page.getByRole("log").getByText(answerTo(`por ${at}`)).waitFor();
      // A request shows every part the app has: its card, its buttons, a command in the other font.
      await say(page, "ask");
      await unfold(page);
      await confirm(page, page.getByRole("log").getByRole("button", { name: "Negar", exact: true }));
      await page.getByRole("log").getByText("You said no.").nth(i).waitFor(); // the one before is still there
      const fonts = await page.evaluate(async () => [...(await document.fonts.ready)].map((font) => font.status));
      assert.ok(fonts.includes("loaded") && !fonts.includes("error"), String(fonts));
      assert.deepEqual(await page.evaluate(() => globalThis.refused), []);
    }
    assert.ok(answers.length >= 8, `${answers.length} answers`);
    assert.ok(answers.some((answer) => new URL(answer.url()).pathname === "/theme.js"));
    // What a tab with a link asks before it is in: as it loads, and again once the owner named the device.
    const mayAsk = new Set(answers.filter((answer) => answer.url().endsWith("/session") && answer.status() === 401));
    assert.equal(mayAsk.size, 4);
    for (const answer of answers) {
      const { "content-security-policy": policy, "cache-control": cache } = answer.headers();
      if (!mayAsk.has(answer)) assert.equal(answer.status(), answer.url().endsWith("/session") ? 204 : 200, answer.url());
      assert.match(policy, /^default-src 'none'; script-src 'self'; style-src 'self';/);
      // The script of the theme has the same name in every build, so the browser asks for it again each time.
      // So it does for a hash with no capital, which the service takes for a word (`cache` in crates/central/src/web.rs).
      const { pathname } = new URL(answer.url());
      const hashed = /^\/assets\/.*-(?=[\w-]*[A-Z])[\w-]{8}\.\w+$/.test(pathname);
      const kept = hashed ? "public, max-age=31536000, immutable" : pathname.startsWith("/assets/") || pathname === "/theme.js" ? "no-cache" : "no-store";
      assert.equal(cache, kept, answer.url());
    }
    assert.equal(lets.length, 2, "one for each name of the service");
    for (const [cookie, said] of await Promise.all(lets)) {
      // What the cookie is worth, and a token, are not shown when this fails.
      assert.deepEqual(cookie.split("; ").slice(1), ["Path=/", "HttpOnly", "SameSite=Strict", "Max-Age=34560000"]);
      assert.deepEqual(Object.keys(said), ["clientId"], "a page never gets its token");
    }
    // The browser does hold the page to it: what a stranger would put in the page does not run.
    const other = await page.context().newPage();
    await other.addInitScript(watchPolicy);
    await other.goto(`http://127.0.0.1:${service.port}/`);
    await other.locator(".app").waitFor();
    await other.evaluate(() => {
      const script = document.createElement("script");
      script.textContent = "globalThis.ran = true";
      document.body.append(script, Object.assign(new Image(), { src: "http://127.0.0.1:1/x" }));
    });
    await until(async () => assert.deepEqual((await other.evaluate(() => globalThis.refused)).sort(), ["img-src http://127.0.0.1:1/x", "script-src-elem inline"]));
    assert.equal(await other.evaluate(() => globalThis.ran), undefined);
  },

  async "a bot declared in the configuration shows with its name and its face, and a new name keeps its history"({ open, service, wire }) {
    const declare = (name, color) => {
      const look = { shape: "cat", color, eyes: "moon", mouth: "smile", cheek: "spot", temperament: "calm" };
      service.configure({ bots: [{ id: "lia", name, job: "Revisora", role: "Lê cada mudança antes de ela entrar", look }] });
      return look;
    };
    /** What the face beside the conversation's name is drawn with. */
    const face = (page) =>
      page.locator(".conversation-header .avatar").evaluate((svg) => ({
        skin: svg.querySelector('[data-part="skin"]').getAttribute("fill").toUpperCase(),
        eyes: svg.querySelector('[data-part="pupil0"] path').getAttribute("d"),
        spot: svg.querySelector('[data-part="body"] > circle') !== null,
      }));
    const drawn = (color) => ({ skin: geometry.paints[color], eyes: geometry.eyes.moon.d, spot: true });

    // As it is installed: no lab, and a store that holds nothing yet.
    await service.end("SIGTERM");
    service.args = [];
    service.configure({ store: join(service.folder, "declared", "central.db") });
    const look = declare("Lia", "grape");
    await service.start();
    wire.to = service.port;
    let client = await Client.connect(service);
    const { bots, channels: [{ channelId }, ...others] } = await client.state();
    assert.deepEqual([bots.map((b) => [b.botId, b.look]), others], [[["lia", look]], []]);
    const page = await open(channelId);
    const names = async () => {
      const { rows, bot } = await shown(page);
      return [...rows.map(([, name]) => name), bot[0]];
    };
    await until(async () => assert.deepEqual(await names(), ["Revisora Lia", "Revisora Lia"]));
    await page.locator(".panel-bot").getByText("Lê cada mudança antes de ela entrar").waitFor();
    assert.deepEqual(await face(page), drawn("grape"));
    await say(page, "Oi, Lia");
    await showsWhatIsHeld(page, client, channelId);

    wire.mayFail = true;
    client.leave();
    await service.end("SIGTERM");
    declare("Lis", "mint");
    await service.start();
    wire.to = service.port;
    client = await Client.connect(service);
    await until(async () => assert.deepEqual(await names(), ["Revisora Lis", "Revisora Lis"]));
    await until(async () => assert.deepEqual(await face(page), drawn("mint")));
    const held = await showsWhatIsHeld(page, client, channelId);
    assert.deepEqual(held.map((m) => m.text), ["Oi, Lia"]);
  },

  async "the build names no service of its own"({ newPage }) {
    const built = readdirSync(dist, { recursive: true }).filter((name) => /\.(js|html)$/.test(name));
    const said = (name) => readFileSync(join(dist, name), "utf8").replace(/<!--[^]*?-->/g, "");
    // The one place where the app has the names a computer has for itself: how it tells that a link opens on no other
    // device (`OWN_NAMES` in core/devices.ts). It is a pattern to compare with, and is taken out, whole and once.
    const [, ownNames] = /^const OWN_NAMES = (.+);$/m.exec(readFileSync(new URL("../src/core/devices.ts", import.meta.url), "utf8"));
    assert.equal(built.map(said).join("").split(ownNames).length, 2, "the pattern is in the build once");
    for (const name of built) assert.doesNotMatch(said(name).replace(ownNames, ""), /wss?:\/\/\w|127\.0\.0\.1|localhost/, name);
    const page = await newPage();
    const sockets = [];
    page.on("websocket", (socket) => sockets.push(socket.url()));
    await page.goto(`http://127.0.0.1:${await serveApp("")}/`);
    await page.getByText("Esta instalação não diz onde está o serviço do FoldBots.").waitFor();
    assert.deepEqual(sockets, []);
  },

  async "a device gets in by the link of the computer's command, once, and its code stays nowhere"({ newPage, origin, service }) {
    const page = refusable(await newPage());
    const watched = await keepsWatch(page);
    await page.goto(`${origin}/#/c/ch_nino`);
    await page.getByText("Este aparelho ainda não entrou.").waitFor();
    await wait(1500); // longer than a first try after a failure
    assert.equal(triedBy(page), 0, "it opens no connection");
    assert.doesNotMatch(await page.content(), /Nino|Lume|ch_/);

    const { code, used } = await service.link();
    await page.goto(`${origin}/pair#${code}`);
    await page.getByRole("button", { name: "Entrar" }).click();
    await page.getByText(/^Pronto\. Este aparelho entrou como .?Chrome no Linux.?\.$/).waitFor();
    await used;
    assert.deepEqual((await inMemory(page, [code])).said, [false], "the page forgot the code as soon as it was of no more use");
    await page.locator(".app").waitFor();
    assert.equal(page.url(), `${origin}/`);
    // The address the page was loaded by stays in the browser's own log of times until the next load. No page can erase it.
    const timed = () => page.evaluate((code) => performance.getEntries().flatMap((entry) => (JSON.stringify(entry).includes(code) ? [entry.entryType] : [])), code);
    assert.deepEqual(await timed(), ["navigation"]);
    const cookies = await page.context().cookies();
    assert.deepEqual(cookies.map(({ name, httpOnly, sameSite }) => [name, httpOnly, sameSite]), [[`foldbots-${new URL(origin).port}`, true, "Strict"]]);
    const token = cookies[0].value;
    await page.reload();
    await page.locator(".app").waitFor();
    assert.deepEqual(await timed(), []);
    // Only where it has to be, and once.
    assert.deepEqual(await watched.placesOf(code), ["POST /pair"]);
    assert.deepEqual(await watched.placesOf(token), []);
    assert.deepEqual((await service.devices()).map((d) => d.name), ["Chrome no Linux"]);

    // The same link, opened by who saw it on the way.
    const late = refusable(await newPage());
    await late.goto(`${origin}/pair#${code}`);
    await late.getByRole("button", { name: "Entrar" }).click();
    await late.getByText("Outro aparelho já entrou com este link.").waitFor();
    assert.deepEqual([triedBy(late), late.url()], [0, `${origin}/`]);
    assert.deepEqual((await inMemory(late, [code])).said, [false]);
    // Opened again where it was used, once the page forgot that it did.
    await page.goto(`${origin}/pair#${code}`);
    await page.getByText("Este aparelho já estava dentro.").waitFor();
    assert.deepEqual((await inMemory(page, [code])).said, [false]);
    await getIn(page);
    assert.equal((await service.devices()).length, 1);

    // The search does find what is there.
    const planted = "P".repeat(22);
    await page.evaluate(async (planted) => {
      localStorage.setItem("planted", planted);
      sessionStorage.setItem("planted", planted);
      const opening = indexedDB.open("planted", 1);
      opening.onupgradeneeded = () => opening.result.createObjectStore("planted").put(planted, "planted");
      await new Promise((resolve) => (opening.onsuccess = resolve));
      document.body.append(planted);
      console.log(planted);
      await fetch("/session", { method: "POST", body: JSON.stringify({ key: planted }) });
      history.pushState(null, "", `/#${planted}`);
      history.pushState(null, "", `/?at=${planted}`);
    }, planted);
    assert.deepEqual(await watched.placesOf(planted), ["address", "console", "history", "history", "indexedDB", "localStorage", "page", "POST /session", "sessionStorage"].sort());
  },

  async "a link cut short, or with no code, lets no one in and is not spent"({ newPage, origin, service }) {
    const { code } = await service.link();
    const page = refusable(await newPage());
    for (const wrong of [code.slice(0, -1), "", `${code}x`]) {
      await page.goto("about:blank");
      await page.goto(`${origin}/pair#${wrong}`);
      await page.getByText("Este link não está inteiro.").waitFor();
      assert.deepEqual([triedBy(page), page.url()], [0, `${origin}/`]);
    }
    // Pasted over the address of a conversation on the same path.
    await page.goto(`${origin}/pair#/c/ch_nino`);
    await page.getByText("Este aparelho ainda não entrou.").waitFor();
    await page.goto(`${origin}/pair#${code}`);
    await getIn(page);
  },

  async "a link opened in two tabs at once lets one device in, and both go on"({ newPage, origin, service }) {
    const { code } = await service.link();
    const first = refusable(await newPage());
    const second = refusable(await newPage(first.context()));
    const tabs = [first, second];
    await Promise.all(tabs.map((tab) => tab.goto(`${origin}/pair#${code}`)));
    await Promise.all(tabs.map((tab) => getIn(tab, { behind: true })));
    assert.equal((await service.devices()).length, 1);
    await Promise.all(tabs.map((tab) => tab.reload()));
    await Promise.all(tabs.map((tab) => tab.locator(".app").waitFor()));
  },

  async "a page opened by a link waits its turn, and asks nothing before it"({ newPage, origin, service }) {
    const { code } = await service.link();
    const other = refusable(await newPage());
    await other.goto(`${origin}/`);
    await other.evaluate(() => new Promise((held) => void navigator.locks.request("foldbots.entry", () => (held(), new Promise((end) => (window.endTurn = end))))));
    const page = refusable(await newPage(other.context()));
    const asked = [];
    page.on("request", (request) => request.method() === "POST" && asked.push(new URL(request.url()).pathname));
    await page.goto(`${origin}/pair#${code}`);
    await until(async () => assert.equal((await other.evaluate(() => navigator.locks.query())).pending.length, 1));
    assert.deepEqual(asked, []);
    await other.evaluate(() => window.endTurn());
    await getIn(page);
    assert.deepEqual(asked, ["/session", "/session", "/pair", "/session"], "the first one is before the owner names the device");
  },

  async "a tab that never ends its turn does not keep another out"({ newPage, origin, service }) {
    const { code } = await service.link();
    const stuck = refusable(await newPage());
    await stuck.goto(`${origin}/`);
    await stuck.evaluate(() => new Promise((held) => void navigator.locks.request("foldbots.entry", () => (held(), new Promise(() => {})))));
    const page = refusable(await newPage(stuck.context()));
    await page.addInitScript(() => {
      const { timeout } = AbortSignal;
      AbortSignal.timeout = (ms) => timeout.call(AbortSignal, ms / 60); // the wait is long, and its length is not the point
    });
    await page.goto(`${origin}/pair#${code}`);
    await getIn(page);
  },

  async "two first tabs of a browser use one key, whichever keeps its own last: by one link both get in, and stay in"({ newPage, origin, service }) {
    const { code } = await service.link();
    const tabs = await firstTabsAtOnce(newPage, `${origin}/pair#${code}`);
    await Promise.all(tabs.map((tab) => getIn(tab, { behind: true })));
    for (const tab of tabs) {
      await tab.reload();
      await tab.locator(".app").waitFor();
    }
    assert.equal(new Set((await Promise.all(tabs.map(welcomes))).flat()).size, 1, "they are one client");
    assert.equal((await service.devices()).length, 1);
  },

  async "two first tabs of a browser with no link offer the service one key"({ newPage, origin }) {
    const keys = new Set();
    const tabs = await firstTabsAtOnce(newPage, `${origin}/`, (request) => request.url().endsWith("/session") && keys.add(request.postDataJSON().key));
    await Promise.all(tabs.map((tab) => tab.getByText("Este aparelho ainda não entrou.").waitFor()));
    assert.equal(keys.size, 1);
  },

  async "a browser that keeps nothing says so, and leaves the link to another"({ newPage, origin, service }) {
    const { code } = await service.link();
    const page = refusable(await newPage());
    await page.addInitScript(() => {
      indexedDB.open = () => {
        throw new DOMException("denied", "SecurityError");
      };
    });
    await page.goto(`${origin}/pair#${code}`);
    await page.getByText("Este navegador não guardou o que identifica este aparelho.").waitFor();
    assert.deepEqual([triedBy(page), await service.devices()], [0, []]);
    const other = refusable(await newPage());
    await other.goto(`${origin}/pair#${code}`);
    await getIn(other);
  },

  async "a browser that never answers for its key keeps the page waiting in words, and then says so"({ newPage, origin, service }) {
    const { code } = await service.link();
    const page = refusable(await newPage());
    await page.addInitScript(() => {
      indexedDB.open = () => new EventTarget();
    });
    await page.goto(`${origin}/pair#${code}`);
    await page.getByText("Conectando ao FoldBots…").waitFor();
    await page.getByText("Este navegador não guardou o que identifica este aparelho.").waitFor({ timeout: 2 * WITHIN });
    assert.deepEqual([triedBy(page), await service.devices()], [0, []]);
  },

  async "a browser that lost its key and not its cookie is not authorised, and comes back by a new link"({ open, letIn, service }) {
    const page = refusable(await open());
    await page.evaluate(async () => {
      for (const { name } of await indexedDB.databases()) await new Promise((resolve) => (indexedDB.deleteDatabase(name).onsuccess = resolve));
    });
    await page.reload();
    await page.getByText("Este aparelho ainda não entrou.").waitFor();
    await letIn(page);
    await page.reload();
    await page.locator(".app").waitFor();
    assert.equal((await service.devices()).length, 2, "the service cannot tell that it is the one it knew");
  },

  async "a device removed on the computer drops the space at once, and comes back by a new link"({ newPage, open, letIn, origin, client, service, wire }) {
    const secret = "um segredo do bot Nino";
    await client.post("ch_nino", secret);
    const other = await open("ch_nino");
    const [{ id: others }] = await service.devices();
    const page = refusable(await open("ch_nino"));
    const { id } = (await service.devices()).find((d) => d.id !== others);
    await page.getByText(answerTo(secret)).first().waitFor();
    wire.loses = "toService";
    await say(page, "uma mensagem que não chegou");
    await page.getByRole("textbox", { name: /^Mensagem para/ }).fill("um rascunho que ninguém recebeu");
    const written = [secret, "uma mensagem que não chegou", "um rascunho que ninguém recebeu"];
    assert.deepEqual((await inMemory(page, written)).said, [true, true, true]);

    await service.command("remove", id);
    await page.getByText("Este aparelho foi removido.").waitFor();
    assert.equal(await page.getByText("A mensagem que você ainda não tinha enviado se perdeu.").count(), 1);
    wire.loses = null;
    const tried = triedBy(page);
    assert.doesNotMatch(await page.content(), /Nino|Lume|ch_|segredo|rascunho|não chegou/);
    assert.equal(page.url(), `${origin}/#/`);
    assert.deepEqual(await inMemory(page, written), { said: [false, false, false], detached: 0 });
    await wait(3000); // longer than the first tries after a failure
    assert.equal(triedBy(page), tried, "it connects no more");
    // Only the device that was named.
    assert.equal((await shown(other)).banner, null);
    await say(other, "ainda aqui");
    await other.getByText(answerTo("ainda aqui")).first().waitFor();

    await page.reload();
    await page.getByText("Este aparelho foi removido.").waitFor();
    assert.equal(await page.getByText("A mensagem que você ainda não tinha enviado se perdeu.").count(), 0);
    assert.equal(triedBy(page), tried);
    await letIn(page);
    await page.reload();
    await page.locator(".app").waitFor();
    const fresh = await newPage(page.context());
    await fresh.goto(`${origin}/#/c/ch_nino`);
    assert.equal(await fresh.getByRole("textbox", { name: /^Mensagem para/ }).inputValue(), "");
  },

  async "a device removed while its network was gone hears so when it is back, and tries no more"({ open, service, wire }) {
    const page = refusable(await open("ch_nino"));
    const [{ id }] = await service.devices();
    wire.cut();
    await until(async () => assert.equal((await shown(page)).banner, "Sem conexão. Tentando de novo…"));
    await service.command("remove", id);
    wire.mend();
    await page.getByText("Este aparelho foi removido.").waitFor();
    // It was away, so it does not know who else is in: it says what is true with others and with none.
    await page.getByText("As conversas continuam guardadas no computador do FoldBots.").waitFor();
    await page.getByText(/^Se outro aparelho ainda está dentro/).waitFor();
    assert.doesNotMatch(await page.content(), /Nino|Lume|ch_/);
    const tried = triedBy(page);
    await wait(3000); // longer than the first tries after a failure
    assert.equal(triedBy(page), tried, "it connects no more");
  },

  async "the last device that removes itself is told the one way back, and it works"({ open, letIn, origin, service }) {
    const page = refusable(await open());
    const other = /^o outro cliente\n {2}id (\S+)$/m.exec(await service.command("devices"))[1];
    await service.command("remove", other);
    await page.goto(`${origin}/#/ajustes/aparelhos`);
    await page.getByText("Só este pode abrir o FoldBots").waitFor();
    await page.locator(".device-row").click();
    await page.getByText("É o único aparelho dentro. Se ele sair, a volta é só com o comando no computador.").waitFor();
    await page.getByRole("button", { name: "Remover este aparelho" }).click();
    await wait(1000); // longer than the second press has to wait
    await page.getByRole("button", { name: "Confirmar: remover este aparelho" }).click();
    await page.getByText("Para voltar, rode este comando no computador onde o FoldBots está instalado.").waitFor();
    const told = await page.locator(".copy-box code").innerText();
    assert.doesNotMatch(await page.content(), /outros aparelhos|que já entrou|Nenhum aparelho/);
    assert.deepEqual(await service.devices(), []);
    await letIn(page, origin, told);
    await page.reload();
    await page.locator(".app").waitFor();
  },

  async "a browser that got a new credential in one tab keeps it, and the other tab comes back by itself"({ newPage, open, origin, client, service }) {
    const page = await open("ch_nino");
    const [key] = await keysOf(page);
    const value = async () => (await page.context().cookies())[0].value;
    const old = await value();
    const { code, used } = await service.link();
    const other = await newPage(page.context());
    await other.goto(`${origin}/`);
    await other.locator(".app").waitFor();
    // As a tab does whose answer was lost.
    const status = await other.evaluate(async (body) => (await fetch("/pair", { method: "POST", body: JSON.stringify(body) })).status, { code, key, name: "Chrome no Linux" });
    assert.equal(status, 200);
    await used;
    const given = await value();
    assert.ok(given !== old, "the same credential");
    for (const tab of [page, other]) await until(async () => assert.equal((await welcomes(tab)).length, 2));
    await say(page, "ainda aqui");
    await until(async () => assert.equal(times((await client.messages("ch_nino")).map((m) => m.text), "ainda aqui"), 1));
    for (const tab of [page, other]) {
      await tab.reload();
      await tab.locator(".app").waitFor();
    }
    assert.ok((await value()) === given, "another credential");
    assert.equal((await service.devices()).length, 1);
  },

  async "a phone gets in by the outside name, stays in when it loses what the page keeps, and leaves when it is removed"({ client, newPage, newPhone, letIn, service }) {
    const name = await onTheTailnet(service, client, "machine");
    const { there, code, used } = await service.link();
    assert.ok(there === `https://${name}/pair#${code}`, "the link is another");
    const page = refusable(await newPhone());
    await page.addInitScript(() => {
      globalThis.refused = [];
      document.addEventListener("securitypolicyviolation", (e) => globalThis.refused.push(`${e.effectiveDirective} ${e.blockedURI}`));
    });
    await page.goto(there);
    await page.getByRole("button", { name: "Entrar" }).click();
    await page.getByText(/^Pronto\. Este aparelho entrou como .?Safari no iPhone.?\.$/).waitFor();
    await used;
    await page.locator(".app").waitFor();
    assert.equal(page.url(), `https://${name}/`);
    const cookies = await page.context().cookies();
    assert.deepEqual(
      cookies.map((c) => [c.name, c.domain, c.path, c.secure, c.httpOnly, c.sameSite]),
      [["__Host-foldbots-443", name, "/", true, true, "Strict"]],
    );
    const answer = await page.goto(`https://${name}/#/c/ch_nino`).then(() => page.reload());
    assert.ok(answer.headers()["content-security-policy"].includes(`connect-src 'self' wss://${name};`));
    await say(page, "do telefone");
    await page.getByRole("log").getByText(answerTo("do telefone")).waitFor();
    assert.deepEqual(await page.evaluate(() => globalThis.refused), []);

    // What Safari does to a page that was not used for a week.
    await page.evaluate(async () => {
      localStorage.clear();
      for (const db of await indexedDB.databases()) await new Promise((resolve) => (indexedDB.deleteDatabase(db.name).onsuccess = resolve));
    });
    await page.reload();
    await page.getByRole("log").getByText(answerTo("do telefone")).waitFor();
    const clients = await welcomes(page);
    assert.ok(clients.length >= 3);
    assert.equal(new Set(clients).size, 1, "it is another client");
    const [{ id }, ...others] = await service.devices();
    assert.deepEqual(others, []);
    assert.match(await service.command("devices"), /^Safari no iPhone\n.*\n {2}added \S+ over the network,/m);

    // A link made on its screen has the name that another device reaches, and is a code for a camera too.
    await toDevices(page);
    const made = await makeLink(page);
    assert.match(made, new RegExp(`^${name.replaceAll(".", "\\.")}/pair#[\\w-]{22}$`));
    assert.equal(await page.getByRole("img", { name: "Código com o link para o outro aparelho" }).count(), 1);

    // This computer goes on as before, by its own name.
    const here = await newPage();
    await letIn(here, `http://127.0.0.1:${service.port}`);
    await here.goto(`http://127.0.0.1:${service.port}/#/c/ch_nino`);
    await here.getByRole("log").getByText(answerTo("do telefone")).waitFor();

    await service.command("remove", id);
    await page.getByText(/^Este aparelho foi removido\./).waitFor();
    assert.equal((await shown(here)).banner, null);
  },

  async "a page of another computer of the tailnet has the phone's cookie, and is kept out"({ client, newPhone, service, tailnet, wire }) {
    wire.mayFail = true; // the browser writes the refused upgrade down, for its developer
    const name = await onTheTailnet(service, client, "tower");
    const other = `other.${TAILNET}`;
    const { there } = await service.link();
    const own = refusable(await newPhone());
    await own.goto(there);
    await getIn(own);
    const [key] = await keysOf(own);
    const page = await newPhone(own.context());
    tailnet.leads.set(other, await serveApp(`wss://${name}/service`));
    await page.goto(`https://${other}/`);
    await page.getByText("O computador do FoldBots não respondeu.").waitFor();
    assert.deepEqual([await opensBy(own, `wss://${name}/service`, key), await opensBy(page, `wss://${name}/service`, key)], [true, false]);
    // The two are one site to the browser, so `SameSite` does not stop it: the exact `Origin` does.
    assert.ok(tailnet.asked.some(({ host, path, origin, cookie }) => host === name && path === "/service" && origin === `https://${other}` && cookie));
    const { sent, received } = await framesOf(page);
    assert.deepEqual([sent, received], [[], []], "it was let in");
    assert.equal((await service.devices()).length, 1);
  },

  async "a key that an older build kept goes on, and is the one the device is let in with"({ newPage, letIn, origin }) {
    const page = await newPage();
    const old = "k".repeat(32);
    await page.context().addInitScript((old) => localStorage.setItem("foldbots.key", old), old);
    const offered = new Set();
    page.context().on("request", (request) => /\/(session|pair)$/.test(request.url()) && request.method() === "POST" && offered.add(request.postDataJSON().key));
    await letIn(page);
    await page.goto(`${origin}/`);
    await page.locator(".app").waitFor();
    assert.deepEqual([...offered], [old]);
    assert.deepEqual(await keysOf(page), [old]);
  },

  async "a link made on the screen lets another device in, and the screen says who came in"({ newPage, open, client, service }) {
    const page = await open();
    await toDevices(page);
    const url = await makeLink(page);
    const other = refusable(await newPage());
    await comesIn(other, url, "Notebook da sala");
    await other.locator(".app").waitFor();
    await saysOnCard(page, "Link usado", "Notebook da sala entrou.");
    const [first, second] = await named(client, "Chrome no Linux", "Notebook da sala");
    assert.deepEqual([second.addedBy, second.authorRemoved], [first.clientId, false]);
    assert.equal((await service.devices()).length, 2);
    // Known here, so no notice of it is left, and the list has it under the one that let it in.
    await when(page, page.locator(".link-card, .card").getByRole("button", { name: "Fui eu", exact: true }), async () => assert.equal(new URL(page.url()).hash, DEVICES));
    await until(async () => assert.match(await rowOf(page, "Notebook da sala"), /Por Chrome no Linux, hoje/));
    await until(async () => assert.equal((await named(client, "Notebook da sala"))[0].noticed, true));
    assert.equal((await sentBy(page, "noticeDevice")).length, 1);
    // Whoever has the link now gets nothing by it.
    const late = refusable(await newPage());
    await comesIn(late, url, "Outro");
    await late.getByText("Outro aparelho já entrou com este link.").waitFor();
    assert.equal((await service.devices()).length, 2);
  },

  async "the code of a link made on the screen is nowhere but in the entry of the one that got in"({ newPage, open }) {
    const page = await newPage();
    const maker = await keepsWatch(page);
    await open(undefined, page);
    await toDevices(page);
    const url = await makeLink(page);
    const code = codeIn(url);
    // While it is open, the screen shows it, and the service sent it once.
    assert.deepEqual(await maker.placesOf(code), ["page", "socket"]);
    const other = refusable(await newPage());
    const guest = await keepsWatch(other);
    await comesIn(other, url, "Notebook da sala");
    await other.locator(".app").waitFor();
    await saysOnCard(page, "Link usado", "Notebook da sala entrou.");
    assert.deepEqual(await maker.placesOf(code), ["socket"]);
    assert.deepEqual(await guest.placesOf(code), ["POST /pair"]);
    for (const tab of [page, other]) {
      await tab.reload();
      await tab.locator(".app").waitFor();
    }
    // Loaded again, neither says it any more, and no request of either has it but the one.
    assert.deepEqual([await maker.placesOf(code), await guest.placesOf(code)], [["socket"], ["POST /pair"]]);
    for (const tab of [page, other]) assert.deepEqual((await inMemory(tab, [code])).said, [false]);
  },

  async "a device removed on the screen leaves at once, and every other device reads that who it let in came by a removed one"({ newPage, open, client, service }) {
    const page = await open();
    const [guest, second, bystander] = [refusable(await newPage()), await newPage(), await newPage()];
    await toDevices(page);
    await comesIn(guest, await makeLink(page), "Notebook da sala");
    await guest.locator(".app").waitFor();
    await toDevices(guest);
    await comesIn(refusable(second), await makeLink(guest), "Tablet");
    await second.locator(".app").waitFor();
    const { code, used } = await service.link();
    await comesIn(refusable(bystander), `${new URL(page.url()).origin}/pair#${code}`, "Celular da Ana");
    await used;
    await bystander.locator(".app").waitFor();
    for (const tab of [page, second, bystander]) {
      await toDevices(tab);
      await until(async () => assert.match(await rowOf(tab, "Tablet"), /Por Notebook da sala, hoje/));
    }

    await removes(page, "Notebook da sala");
    await guest.getByText("Este aparelho foi removido.").waitFor();
    assert.doesNotMatch(await guest.content(), /Nino|Lume|ch_/);
    const card = async (tab) => {
      const after = tab.locator(".after");
      await after.waitFor();
      return plain(await after.innerText());
    };
    const says = async () => {
      const said = await card(page);
      for (const line of ["Notebook da sala saiu", "1 aparelho entrou por Notebook da sala.", "Tablet"]) assert.ok(said.includes(line), `the card has no "${line}"`);
    };
    await says();
    const cameByOne = (tab) => until(async () => assert.match(await rowOf(tab, "Tablet"), /Entrou por um aparelho removido, hoje/));
    const others = [second, bystander];
    for (const tab of others) await cameByOne(tab);
    // The one it let in is still in.
    assert.equal((await shown(second)).banner, null);
    const [tablet] = await named(client, "Tablet");
    const [maker] = await named(client, "Chrome no Linux");
    assert.deepEqual([tablet.addedBy, tablet.authorRemoved], [maker.clientId, true]);

    // The service keeps it: each says the same once loaded again.
    for (const tab of [page, ...others]) {
      await tab.reload();
      await tab.locator(".app").waitFor();
    }
    await says();
    for (const tab of others) await cameByOne(tab);
    await when(page, page.locator(".after").getByRole("button", { name: "Manter", exact: true }), async () => assert.equal(await page.locator(".after").count(), 0));
    await cameByOne(page);
    await page.reload();
    await cameByOne(page);
    assert.equal(await page.locator(".after").count(), 0, "what was looked at asks no more");
    assert.deepEqual((await service.devices()).map((d) => d.name).sort(), ["Celular da Ana", "Chrome no Linux", "Tablet"]);
  },

  async "a device that removes itself is at the entry, with nothing of the space, and the others go on"({ newPage, open, client, service }) {
    const secret = "um segredo do bot Nino";
    await client.post("ch_nino", secret);
    const other = await open("ch_nino");
    const page = refusable(await newPage());
    await open("ch_nino", page);
    await page.getByText(answerTo(secret)).first().waitFor();
    await page.getByRole("textbox", { name: /^Mensagem para/ }).fill("um rascunho");
    await toDevices(page);
    const written = [secret, "um rascunho"];
    await removes(page, null);
    await page.getByText("Este aparelho foi removido.").waitFor();
    await page.getByText("As conversas saíram daqui e continuam nos outros aparelhos.").waitFor();
    assert.doesNotMatch(await page.content(), /Nino|Lume|ch_|segredo|rascunho/);
    // The page draws the entry before it lets go of the last of what it had drawn.
    await until(async () => assert.deepEqual(await inMemory(page, written), { said: [false, false], detached: 0 }));
    const tried = triedBy(page);
    await wait(3000); // longer than the first tries after a failure
    assert.equal(triedBy(page), tried, "it connects no more");
    await page.reload();
    await page.getByText("Este aparelho foi removido.").waitFor();
    assert.equal(triedBy(page), tried);
    const left = await kept(page);
    assert.doesNotMatch(JSON.stringify([left, await page.evaluate(() => [{ ...localStorage }, { ...sessionStorage }])]), /Nino|Lume|ch_|segredo|rascunho/);
    assert.equal((await shown(other)).banner, null);
    await say(other, "ainda aqui");
    await other.getByText(answerTo("ainda aqui")).first().waitFor();
    assert.equal((await service.devices()).length, 1);
  },

  async "the notice of a new device goes away everywhere once one device answers it"({ newPage, open, client }) {
    const page = await open();
    await client.ask({ type: "noticeDevice", clientId: (await welcomes(page)).at(-1) });
    const second = await open();
    const strip = (tab) => tab.locator(".strip");
    const mine = (tab) => strip(tab).getByRole("button", { name: "Fui eu", exact: true });
    await when(page, mine(page), async () => assert.equal(await strip(page).count(), 0));
    const third = await newPage();
    await open(undefined, third);
    for (const tab of [page, second]) await until(async () => assert.match(plain(await strip(tab).innerText()), /^Chrome no Linux entrou/));
    assert.equal(await strip(third).count(), 0, "a device is not asked about itself");
    const asked = (await client.state()).devices.find((d) => !d.noticed);
    assert.equal(asked.clientId, (await welcomes(third)).at(-1));
    await when(second, mine(second), async () => assert.equal(await strip(second).count(), 0));
    await until(async () => assert.equal(await strip(page).count(), 0));
    assert.deepEqual([(await sentBy(page, "noticeDevice")).length, (await sentBy(second, "noticeDevice")).length], [1, 1]);
    assert.ok((await client.state()).devices.every((d) => d.noticed));
    for (const tab of [page, second, third]) {
      await tab.reload();
      await tab.locator(".app").waitFor();
      await until(async () => assert.equal((await shown(tab)).banner, null));
      assert.equal(await strip(tab).count(), 0);
    }
  },

  async "a link cancelled on the screen lets no one in"({ newPage, open, client, service }) {
    const page = await open();
    await toDevices(page);
    const url = await makeLink(page);
    // Looked for from before the press: it is on screen for a moment alone.
    const told = page.getByText("Link cancelado", { exact: true }).waitFor({ timeout: 3 * WITHIN });
    told.catch(() => {}); // said below
    await when(page, page.getByRole("button", { name: "Cancelar o link", exact: true }), async () => assert.equal(new URL(page.url()).hash, DEVICES));
    await told;
    assert.equal((await sentBy(page, "endDeviceLink")).length, 1);
    const late = refusable(await newPage());
    await comesIn(late, url, "Outro");
    await saysOnCard(late, "Link encerrado", "Este link não vale mais.");
    assert.equal(await late.locator(".app").count(), 0);
    assert.deepEqual([(await service.devices()).length, (await client.state()).devices.length], [1, 2]);
    assert.equal(await page.getByRole("button", { name: /^Ver o link aberto/ }).count(), 0);
  },

  async "a link replaced by another device, and by the computer's command, says so and lets no one in"({ newPage, open, service }) {
    const page = await open();
    const other = await open();
    for (const tab of [page, other]) await toDevices(tab);
    const refused = async (url) => {
      const late = refusable(await newPage());
      await comesIn(late, url, "Outro");
      await saysOnCard(late, "Link encerrado", "Este link não vale mais.");
      await late.context().close();
    };
    const first = await makeLink(page);
    const second = await makeLink(other);
    await saysOnCard(page, "Link trocado", "Este link não vale mais.");
    await refused(first);
    const { code, used } = await service.link();
    await saysOnCard(other, "Link trocado", "Um link mais novo foi feito em outro lugar");
    await refused(second);
    assert.equal((await service.devices()).length, 2);
    // Only the last one lets a device in, and no refused try spent it.
    const guest = refusable(await newPage());
    await comesIn(guest, `${new URL(page.url()).origin}/pair#${code}`, "Notebook da sala");
    await used;
    await guest.locator(".app").waitFor();
    assert.equal((await service.devices()).length, 3);
  },

  async "a link that runs out with the screen open says so, and another can be made"({ newPage, open, client, service, wire }) {
    // Five minutes is what the owner gets. The lab gives less, and nothing else is changed.
    const LIFE = 20;
    const page = await open();
    await toDevices(page);
    wire.mayFail = true;
    client.leave();
    const startsWith = async (...args) => {
      await service.end("SIGTERM");
      service.args = ["--lab", ...args];
      await service.start();
      wire.to = service.port;
      await until(async () => assert.equal((await shown(page)).banner, null));
    };
    await startsWith("--lab-link-life", String(LIFE));
    const url = await makeLink(page);
    assert.match(await page.locator(".lasts").textContent(), /0:[012]\d$/);
    await saysOnCard(page, "Link vencido", "Ninguém entrou com ele. Faça outro quando estiver com o aparelho na mão.", LIFE * 1000 + WITHIN);
    const late = refusable(await newPage());
    await comesIn(late, url, "Outro");
    await saysOnCard(late, "Link encerrado", "Este link não vale mais.");
    assert.equal((await service.devices()).length, 1);
    await startsWith();
    await page.getByRole("button", { name: "Fazer outro link", exact: true }).click();
    const another = await linkOn(page);
    assert.ok(codeIn(another) !== codeIn(url), "the same link");
    await comesIn(late, another, "Notebook da sala");
    await late.locator(".app").waitFor();
    await saysOnCard(page, "Link usado", "Notebook da sala entrou.");
  },

  async "past 32 devices the link page and the entry say so, and each goes on once there is room"({ newPage, open, client, service }) {
    const page = await open();
    await toDevices(page);
    // The computer's command makes ten links in a minute, and so does each device: these make them for one another.
    const makers = [{ client, made: 0 }];
    for (let n = 3; n <= DEVICES_MAX; n++) {
      const maker = makers.find((m) => m.made < 9);
      maker.made++;
      const device = await service.enters((await maker.client.ask({ type: "makeDeviceLink" })).code, `Aparelho ${n}`);
      if (makers.length < 5) makers.push({ client: await Client.connect(service, device), made: 0 });
    }
    assert.equal((await client.state()).devices.length, DEVICES_MAX);
    await until(async () => assert.equal(await page.locator(".device-row").count(), DEVICES_MAX));
    await page.getByRole("button", { name: "Adicionar aparelho", exact: true }).click();
    await saysOnCard(page, "Sem lugar", "Já são 32 aparelhos, o máximo.");
    assert.equal((await client.state()).devices.length, DEVICES_MAX);
    await page.getByRole("button", { name: "Ver os aparelhos", exact: true }).click();
    await removes(page, `Aparelho ${DEVICES_MAX}`);
    await until(async () => assert.equal(await page.locator(".device-row").count(), DEVICES_MAX - 1));
    const url = await makeLink(page);

    // One link is open at a time, it is made only with a place left, and it is what fills that place. So the service has
    // no way to refuse an entry for the number of devices, and here its answer is made up, in the contract's words.
    const guest = refusable(await newPage());
    await guest.route("**/pair", (route) => (route.request().method() === "POST" ? route.fulfill({ status: 409, contentType: "application/json", body: JSON.stringify({ reason: "tooManyDevices" }) }) : route.fallback()));
    await comesIn(guest, url, "O último");
    await saysOnCard(guest, "Sem lugar", "Já são 32 aparelhos, o máximo.");
    assert.equal(await guest.locator(".app").count(), 0);
    await guest.unroute("**/pair");
    await guest.getByRole("button", { name: "Tentar de novo", exact: true }).click();
    await guest.locator(".app").waitFor();
    await saysOnCard(page, "Link usado", "O último entrou.");
    assert.equal((await client.state()).devices.length, DEVICES_MAX);
  },

  async "the pause after many wrong codes is said and counted, and stops no good link, during it or after"({ newPage, open, service }) {
    const page = await open();
    await toDevices(page);
    const during = await makeLink(page);
    const wrong = (n) => String(n).padStart(22, "x");
    const statuses = await Promise.all(Array.from({ length: 10 }, (_, n) => service.asksToEnter(wrong(n), "Alguém").then(({ status }) => status)));
    const since = Date.now();
    assert.deepEqual(statuses, Array(10).fill(404));
    // Whoever guesses hears the pause, and the owner's own link is not kept waiting by them.
    const paused = refusable(await newPage());
    await comesIn(paused, `${new URL(page.url()).origin}/pair#${wrong(10)}`, "Alguém");
    await saysOnCard(paused, "Um minuto de pausa", "Foram muitas tentativas seguidas.");
    const again = paused.getByRole("button", { name: /^Tentar de novo/ });
    assert.match(await again.innerText(), /^Tentar de novo em [01]:\d\d$/);
    assert.equal(await again.getAttribute("aria-disabled"), "true");
    const guest = refusable(await newPage());
    await comesIn(guest, during, "Notebook da sala");
    await guest.locator(".app").waitFor();
    await saysOnCard(page, "Link usado", "Notebook da sala entrou.");
    // One more link, made in the pause.
    await when(page, page.locator(".card").getByRole("button", { name: "Fui eu", exact: true }), async () => assert.equal(new URL(page.url()).hash, DEVICES));
    const after = await makeLink(page);
    assert.ok(Date.now() - since < 60_000, "the pause was over before the check of it");
    await until(async () => assert.equal(await again.innerText(), "Tentar de novo"), 60_000 + WITHIN);
    assert.ok(Date.now() - since >= 60_000, "the pause was too short");
    await again.click();
    await saysOnCard(paused, "Link encerrado", "Este link não vale mais."); // the service hears the tries again, and it is still a wrong code
    await comesIn(paused, after, "Tablet");
    await paused.locator(".app").waitFor();
    await saysOnCard(page, "Link usado", "Tablet entrou.");
    assert.equal((await service.devices()).length, 3);
  },

  async "a connection that drops in the middle of a removal ends in what the service did, and nothing is removed later"({ open, client, service, wire }) {
    const page = await open();
    await service.letIn("Notebook da sala");
    await service.letIn("Tablet");
    await toDevices(page);
    const inside = async () => (await client.state()).devices.map((d) => d.name).filter((name) => name !== SECOND && name !== "Chrome no Linux").sort();
    const failed = page.getByText("Nada foi removido. O computador do FoldBots não respondeu.");
    const live = () => until(async () => assert.equal((await shown(page)).banner, null), BACK_WITHIN);

    // The command never arrives.
    const lost = wire.breaksAt("toService", "removeDevice");
    await removes(page, "Notebook da sala");
    await within(lost, "the first removal never went");
    await failed.waitFor({ timeout: BACK_WITHIN });
    assert.deepEqual(await inside(), ["Notebook da sala", "Tablet"]);

    // It arrives, and the answer does not.
    const unheard = wire.breaksAt("toPage", "removeDevice", async () => assert.equal(await rowNamed(page, "Tablet").count(), 1, "the page does not know yet"));
    await removes(page, "Tablet");
    const commandId = await within(unheard, "the second removal was never answered");
    if (commandId instanceof Error) throw commandId;
    assert.deepEqual(await inside(), ["Notebook da sala"]);
    await until(async () => assert.equal(await rowNamed(page, "Tablet").count(), 0), BACK_WITHIN);
    await live();
    assert.ok(!(await framesOf(page)).received.some((frame) => frame.commandId === commandId), "the page was told the answer, or asked again");

    // With no connection it fails at once, and does not wait to be done.
    wire.cut();
    await until(async () => assert.equal((await shown(page)).banner, "Sem conexão. Tentando de novo…"));
    const sent = (await sentBy(page, "removeDevice")).length;
    assert.equal(sent, 2, "each was asked once");
    await removes(page, "Notebook da sala", async () => assert.equal(await failed.count(), 1));
    wire.mend();
    await live();
    await wait(1500); // longer than a page that is back takes to send what waited
    assert.deepEqual([(await sentBy(page, "removeDevice")).length, await inside()], [sent, ["Notebook da sala"]]);

    await removes(page, "Notebook da sala");
    await until(async () => assert.deepEqual(await inside(), []));
    await until(async () => assert.equal(await rowNamed(page, "Notebook da sala").count(), 0));
    assert.equal((await sentBy(page, "removeDevice")).length, sent + 1);
  },

  async "a connection that drops in the middle of a link leaves no link that the screen says is over, and none is lost"({ open, service, wire }) {
    const page = await open();
    await toDevices(page);
    const add = page.getByRole("button", { name: "Adicionar aparelho", exact: true });
    const cancel = page.getByRole("button", { name: "Cancelar o link", exact: true });
    const live = () => until(async () => assert.equal((await shown(page)).banner, null), BACK_WITHIN);
    const asked = (type, n) => async () => assert.equal((await sentBy(page, type)).length, n);
    const status = async (url) => (await service.asksToEnter(codeIn(url), "Alguém")).status;

    // The question never arrives, and then the answer does not: each says that there is no link, and the way on.
    for (const [i, way] of ["toService", "toPage"].entries()) {
      const broke = wire.breaksAt(way, "makeDeviceLink");
      await (i === 0 ? add : page.getByRole("button", { name: "Tentar de novo", exact: true })).click();
      await until(asked("makeDeviceLink", i + 1));
      await within(broke, "the question for a link never went as far as it should");
      await saysOnCard(page, "Sem contato", "Não deu para fazer o link.");
      await live();
    }
    await page.getByRole("button", { name: "Tentar de novo", exact: true }).click();
    const url = await linkOn(page);

    // The same link is on screen after a drop, and can still be cancelled.
    wire.drop();
    await until(async () => assert.equal((await welcomes(page)).length, 4), BACK_WITHIN);
    await live();
    assert.ok((await linkOn(page)) === url, "another link");

    // The cancelling never arrives: the link is good, and the screen says so.
    const lost = wire.breaksAt("toService", "endDeviceLink");
    await when(page, cancel, asked("endDeviceLink", 1));
    await within(lost, "the cancelling never went");
    await saysOnCard(page, "Link para um aparelho", "O link não foi cancelado. O computador do FoldBots não respondeu.", BACK_WITHIN);
    await live();
    assert.equal(await status(url), 200);
    await saysOnCard(page, "Link usado", "Alguém entrou.");
    await when(page, page.locator(".card").getByRole("button", { name: "Fui eu", exact: true }), async () => assert.equal(new URL(page.url()).hash, DEVICES));

    // It arrives, and the answer does not: no one gets in, and the screen does not show it as good.
    const other = await makeLink(page);
    const unheard = wire.breaksAt("toPage", "endDeviceLink");
    await when(page, cancel, asked("endDeviceLink", 2));
    await within(unheard, "the cancelling was never answered");
    await saysOnCard(page, "Link encerrado", "Este link não vale mais.", BACK_WITHIN);
    assert.equal(await status(other), 410);

    // Someone got in while the page was away.
    await page.getByRole("button", { name: "Fazer outro link", exact: true }).click();
    const last = await linkOn(page);
    wire.cut();
    await until(async () => assert.equal((await shown(page)).banner, "Sem conexão. Tentando de novo…"));
    const guest = await service.enters(codeIn(last), "Notebook da sala");
    assert.ok(guest);
    wire.mend();
    await saysOnCard(page, "Link encerrado", "Se um aparelho entrou com ele, está na lista.", BACK_WITHIN);
    await page.getByRole("button", { name: "Ver os aparelhos", exact: true }).click();
    await until(async () => assert.match(await rowOf(page, "Notebook da sala"), /Por Chrome no Linux, hoje/));
    assert.equal((await service.devices()).length, 3);
    // Two were lost and three made, and each was cancelled once, however many presses it took.
    for (const check of [asked("makeDeviceLink", 5), asked("endDeviceLink", 2)]) await check();
  },

  async "an update from the app is offered, goes through its three steps with a yes, and the pages come back on the new version"(flow) {
    const { open, service } = flow;
    const updater = await withUpdater(flow);
    const [page, other] = [await open(), await open()];
    // Whoever opens the page has the computer look.
    await toUpdate(page);
    await saysOnCard(page, "Procurando", "Procurando uma versão nova…");
    await updater.toHave("look");
    updater.found();
    await saysOnCard(page, "Versão nova", "Os bots aceitam fotos grandes.");
    await other.goto(`${new URL(other.url()).origin}/#/ajustes`);
    await other.getByRole("button", { name: /^Atualização.*Nova/ }).waitFor();
    await saysYes(page);
    await saysOnCard(page, "Atualizando", "Passo 1 de 3");
    await updater.toHave("look", "start");
    // The strip at the top of every other device, and never of the one that said yes.
    const strip = (at) => at.getByText(/começou uma atualização$/);
    await other.goto(`${new URL(other.url()).origin}/#/`);
    // The device that came in before it is first in the strip.
    await when(other, other.getByRole("button", { name: "Fui eu", exact: true }), () => strip(other).waitFor({ timeout: 900 }));
    updater.enters("building");
    await saysOnCard(page, "Atualizando", "Passo 2 de 3");
    assert.equal(await strip(page).count(), 0);
    updater.enters("changing");
    await saysOnCard(page, "Atualizando", "Passo 3 de 3");
    await other.locator(".band", { hasText: "Trocando de versão" }).waitFor();
    assert.equal(await page.getByRole("button", { name: "Cancelar a atualização", exact: true }).count(), 0, "a change is not to be left");
    await changes(flow, () => updater.updated());
    // Each page is of the version before, and loads itself again.
    await saysOnCard(page, "Atualizado", "O FoldBots está na versão de");
    await until(async () => assert.equal(await other.locator(".band").count(), 0));
    assert.equal(await other.evaluate(() => performance.getEntriesByType("navigation")[0].type), "reload");
    const now = await updateHeld(service);
    assert.deepEqual([now.phase, now.offer, now.last.result, now.last.run.by.clientId], ["idle", undefined, "updated", (await welcomes(page)).at(-1)]);
    assert.deepEqual(updater.taken, ["look", "start"]);
    for (const at of [page, other]) assert.ok(!(await at.content()).includes("c0ffee"), "a page shows the name of a version");
  },

  async "an update that fails says why, and leads back to the offer"(flow) {
    const { open } = flow;
    const updater = await withUpdater(flow);
    const page = await open();
    await begun(page, updater);
    updater.enters("building");
    await saysOnCard(page, "Atualizando", "Passo 2 de 3");
    updater.fails("cannotBuild");
    await saysOnCard(page, "Não atualizou", "A versão nova não pôde ser montada.");
    await page.reload();
    await saysOnCard(page, "Não atualizou", "A versão nova não pôde ser montada.");
    await page.getByRole("button", { name: "Tentar de novo", exact: true }).click();
    await saysOnCard(page, "Versão nova", "Os bots aceitam fotos grandes.");
    await saysYes(page);
    await updater.toHave("look", "start", "start");
    await saysOnCard(page, "Atualizando", "Passo 1 de 3");
  },

  async "an update that went back says which version runs, and the page stays"(flow) {
    const { open, service } = flow;
    const updater = await withUpdater(flow);
    const page = await open();
    await begun(page, updater);
    updater.enters("changing");
    await saysOnCard(page, "Atualizando", "Passo 3 de 3");
    await changes(flow, () => updater.wentBack());
    await saysOnCard(page, "Não atualizou", "A versão nova não ligou, e o FoldBots voltou para a de");
    const { running, last } = await updateHeld(service);
    assert.deepEqual([running.madeAt, last.result], ["2026-12-23T15:00:00Z", "wentBack"]);
  },

  async "a message sent while the version changes is neither lost nor shown twice"(flow) {
    const { open, wire, service } = flow;
    const updater = await withUpdater(flow);
    updater.found();
    const page = await open("ch_nino");
    const teller = await Client.connect(service);
    const { offer } = (await teller.state()).update;
    assert.equal((await teller.ask({ type: "startUpdate", offerId: offer.offerId })).type, "commandAccepted");
    await updater.toHave("start");
    updater.enters("building");
    // The service knows that the change began, and takes no message. The page is not told yet, and the owner writes one.
    wire.holds = true;
    updater.enters("changing");
    await until(async () => assert.equal((await teller.state()).update.phase, "changing"));
    await say(page, "Antes da troca");
    await until(async () => assert.equal((await sentBy(page, "postMessage")).length, 1));
    assert.deepEqual(await teller.post("ch_nino", "De outro aparelho"), { type: "commandRejected", reason: "busy" });
    wire.frees();
    const own = page.locator(".message-owner", { hasText: "Antes da troca" });
    await page.locator(".band", { hasText: "Trocando de versão" }).waitFor();
    // The app asks again by itself, says so meanwhile, and then says why it stopped.
    const refused = page.getByText(/ocupado/);
    await until(async () => {
      assert.equal(await own.count(), 1);
      assert.equal(await refused.count(), 1);
    }, BUSY_WAITS + SLACK + WITHIN);
    assert.equal((await sentBy(page, "postMessage")).length, BUSY_TRIES);
    // What is written from then on stays in the field.
    const field = page.getByRole("textbox", { name: /^Mensagem para/ });
    await say(page, "Durante a troca");
    await page.getByText("Ainda não dá para enviar. O texto continua aqui.").first().waitFor();
    assert.equal(await field.inputValue(), "Durante a troca");
    teller.leave();
    await changes(flow, () => updater.updated());
    // The page is of the version before, and waits for both: it would load itself again and lose them.
    await page.locator(".band", { hasText: "O FoldBots foi atualizado" }).waitFor();
    assert.deepEqual([await own.count(), await field.inputValue()], [1, "Durante a troca"]);
    await page.getByRole("button", { name: "Tentar de novo", exact: true }).click();
    const after = await Client.connect(service);
    const held = async () => (await after.messages("ch_nino")).map((m) => m.text).filter((text) => !text.startsWith("You said"));
    await until(async () => assert.deepEqual(await held(), ["Antes da troca"]));
    await field.press("Enter");
    await until(async () => assert.deepEqual(await held(), ["Antes da troca", "Durante a troca"]));
    // Then nothing holds it, and it is the page of the new version, with each message once.
    await until(async () => assert.equal(await page.locator(".band").count(), 0));
    await until(async () => assert.equal(new Set(await welcomes(page)).size, 1));
    await showsWhatIsHeld(page, after, "ch_nino");
  },

};

/** Starts the service anew with an updater to ask, which the flow plays from here on. Before any page is open. */
async function withUpdater({ service, wire, client }) {
  client.leave();
  await service.end("SIGTERM");
  const updater = new PlayedUpdater(join(service.folder, "update"));
  flowStops.getStore().push(() => updater.stop());
  updater.toHave = (...words) => until(() => assert.deepEqual(updater.taken, words));
  service.configure({ update: { folder: updater.folder } });
  await service.start();
  wire.to = service.port;
  return updater;
}

/** The service stops for the change, the updater says how it ended, and the service is back. */
async function changes({ service, wire }, ended) {
  wire.mayFail = true;
  await service.end("SIGTERM");
  ended();
  await service.start();
  wire.to = service.port;
}

/** What the service holds of updates, read by another client. */
async function updateHeld(service) {
  const other = await Client.connect(service);
  const { update } = await other.state();
  other.leave();
  return update;
}

const toUpdate = (page) => page.goto(`${new URL(page.url()).origin}/#/ajustes/atualizacao`);
/** Says yes to the offer: a press, and a second one that counts once the button was still on screen for long enough. */
async function saysYes(page) {
  const before = (await sentBy(page, "startUpdate")).length;
  await page.getByRole("button", { name: "Atualizar", exact: true }).click();
  await when(page, page.getByRole("button", { name: "Confirmar: atualizar", exact: true }), async () => assert.equal((await sentBy(page, "startUpdate")).length, before + 1));
}

/** An update that this page looked for and began. */
async function begun(page, updater) {
  await toUpdate(page);
  await updater.toHave("look");
  updater.found();
  await saysYes(page);
  await updater.toHave("look", "start");
  await saysOnCard(page, "Atualizando", "Passo 1 de 3");
}

/** Starts the service again as the computer `machine` of the tailnet, and gives its whole name there. */
async function onTheTailnet(service, client, machine) {
  const name = `${machine}.${TAILNET}`;
  client.leave();
  await service.end("SIGTERM");
  service.configure({ address: `https://${name}` });
  await service.start();
  tailnet.leads.set(name, service.port);
  return name;
}

/** Whether a page can open the socket by hand with this key. The browser puts its cookie on it, whoever asks. */
const opensBy = (page, url, key) =>
  page.evaluate(
    ([url, ...protocols]) =>
      new Promise((resolve) => {
        const socket = new WebSocket(url, protocols);
        socket.onopen = () => (socket.close(), resolve(true));
        socket.onerror = () => resolve(false);
      }),
    [url, SUBPROTOCOL, `${CLIENT_KEY_PREFIX}${key}`],
  );

/**
 * Goes through the door with the link that `page` was opened by, as the owner does: under the name it suggests, by a
 * press that a covered button would not get. With another tab at the same link, this one may be in already.
 * `behind`: tabs that get in at once. One behind another draws nothing and gets no press, so a script makes it.
 */
async function getIn(page, { behind = false } = {}) {
  const app = page.locator(".app");
  const goOn = page.getByRole("button", { name: /^(Entrar|Abrir o FoldBots)$/ });
  if (!behind) await page.bringToFront();
  for (let presses = 0; ; presses++) {
    await goOn.or(app).first().waitFor();
    if ((await app.count()) > 0) return;
    assert.ok(presses < 10, "the door never opens");
    const press = behind ? goOn.dispatchEvent("click", {}, { timeout: 1000 }) : goOn.click({ timeout: 3000 });
    await press.catch(() => {}); // it went away meanwhile: look again
  }
}

/** Where the owner's devices are in the address. */
const DEVICES = "#/ajustes/aparelhos";
/** A text of the page without the marks that keep a name apart from the words around it. */
const plain = (text) => text.replace(/[\u2066-\u2069]/g, "");

async function toDevices(page) {
  await page.goto(new URL(`/${DEVICES}`, page.url()).href);
  await page.getByRole("heading", { name: "Aparelhos", exact: true }).waitFor();
}

/** The row of the device of this name. Another may say it too, of who let it in. */
const rowNamed = (page, name) => page.locator(".device-row").filter({ has: page.locator(".row-text > .fb-text-strong", { hasText: new RegExp(`^${name}$`) }) });
/** What that row says under the name. */
const rowOf = async (page, name) => plain(await rowNamed(page, name).locator(".device-hint").textContent({ timeout: 1000 }));

/** The devices of the space with these names, in the order of the names. */
const named = async (client, ...names) => {
  const { devices } = await client.state();
  return names.map((name) => devices.find((d) => d.name === name) ?? assert.fail(`no device is called ${name}`));
};

/** The link on screen, whole. Never in what a failure says. */
const linkOn = (page) => page.locator(".link-card .copy-box > span").textContent();
const makeLink = async (page) => {
  await page.getByRole("button", { name: "Adicionar aparelho", exact: true }).click();
  return linkOn(page);
};
const codeIn = (url) => url.split("#")[1];

/** Opens a link in `page` and asks to come in under `name`, as the owner does. Whether it gets in is for the flow to see. */
async function comesIn(page, url, name) {
  await page.goto(url);
  await page.getByRole("textbox", { name: "Nome deste aparelho" }).fill(name);
  await page.getByRole("button", { name: "Entrar", exact: true }).click();
}

/** A card of the page has this head and says this. */
const saysOnCard = (page, head, text, ms) =>
  until(async () => {
    const cards = (await page.locator(".card").allTextContents()).map(plain);
    assert.ok(cards.some((card) => card.startsWith(head) && card.includes(text)), `no card says "${head}" and "${text}"`);
  }, ms);

/**
 * Presses a button that takes no press in its first second on screen, until `done` holds. A loaded machine draws it
 * late, and a press that came early did nothing, so it is made again. `done` says how things are now and waits for
 * nothing: while it waited, no press would be made. What a press sends, count it with `sentBy`: once, however many it took.
 */
async function when(page, button, done) {
  await button.waitFor();
  await until(async () => {
    await wait(1100);
    // Once it is gone, the press before did it. A loaded machine may take seconds to see that a button is still, so the
    // press has them: given up each time before it was made, it would never be.
    if (await button.isVisible()) await button.click({ timeout: WITHIN / 2 }).catch(() => {});
    await until(done, 1000);
  }, 2 * WITHIN);
}

/**
 * Removes a device on the devices page, or this one when `name` is null: a press, and a second one once the question
 * was on screen long enough. It ends when `done` holds, as in `when`, or once the page asked the service.
 */
async function removes(page, name, done) {
  const row = name === null ? page.locator(".device-row").filter({ hasText: "Este aparelho" }) : rowNamed(page, name);
  if ((await row.getAttribute("aria-expanded")) === "false") await row.click();
  const asked = async () => (await sentBy(page, "removeDevice")).length;
  const before = await asked();
  const button = page.locator(".device-detail .remove");
  await when(page, button, done ?? (async () => assert.equal(await asked(), before + 1)));
}

/**
 * Two tabs of a browser that never opened the app, at the worst moment: the first just read that there is no key,
 * and stays there until the second went as far as it goes.
 */
async function firstTabsAtOnce(newPage, address, onRequest = () => {}) {
  const first = refusable(await newPage());
  const second = refusable(await newPage(first.context()));
  for (const tab of [first, second]) tab.on("request", onRequest);
  const release = Promise.withResolvers();
  const held = Promise.withResolvers();
  await first.route("**/held", async (route) => {
    held.resolve();
    await release.promise;
    await route.fulfill({ status: 204 });
  });
  await first.addInitScript(() => {
    const hold = () => {
      const waits = new XMLHttpRequest();
      waits.open("GET", "/held", false); // the page stands still, as one the system gives no time
      waits.send();
    };
    // As it hears what is kept, before the page does.
    const { get } = IDBObjectStore.prototype;
    IDBObjectStore.prototype.get = function (...args) {
      const reading = get.apply(this, args);
      reading.addEventListener("success", hold);
      return reading;
    };
    const { setItem } = Storage.prototype;
    Storage.prototype.setItem = function (...args) {
      hold();
      setItem.apply(this, args);
    };
  });
  const opened = first.goto(address);
  await within(held.promise, "the first tab never came to keep a key");
  await second.goto(address);
  await Promise.race([second.locator(".app").waitFor().catch(() => {}), wait(3000)]);
  release.resolve();
  await opened;
  return [first, second];
}

/** All that the page keeps in its databases, each with its name. */
const kept = (page) =>
  page.evaluate(async () => {
    const done = (request) => new Promise((resolve, reject) => Object.assign(request, { onsuccess: () => resolve(request.result), onerror: () => reject(request.error) }));
    const all = [];
    for (const { name } of await indexedDB.databases()) {
      const db = await done(indexedDB.open(name));
      for (const store of db.objectStoreNames) {
        const read = db.transaction(store).objectStore(store);
        const [names, values] = await Promise.all([done(read.getAllKeys()), done(read.getAll())]);
        all.push(...names.map((name, i) => [name, values[i]]));
      }
      db.close();
    }
    return all;
  });

/** The key the app keeps in this browser. */
const keysOf = async (page) => (await kept(page)).flatMap(([name, value]) => (name === "own" ? [value] : []));

/** Follows a page from before its first load, to say where a text of it can be found. A text itself is never printed. */
async function keepsWatch(page) {
  const [requests, said] = [[], []];
  page.on("request", (request) => requests.push(request));
  page.on("console", (message) => said.push(message.text() + message.location().url));
  const devtools = await page.context().newCDPSession(page);
  return {
    async placesOf(text) {
      const { entries } = await devtools.send("Page.getNavigationHistory");
      const inPage = await page.evaluate((text) => {
        const has = (value) => JSON.stringify(value).includes(text);
        return [...(has({ ...localStorage }) ? ["localStorage"] : []), ...(has({ ...sessionStorage }) ? ["sessionStorage"] : []), ...(has(document.cookie) ? ["cookie"] : []), ...(has(document.documentElement.outerHTML) ? ["page"] : [])];
      }, text);
      const inDatabase = JSON.stringify(await kept(page)).includes(text) ? ["indexedDB"] : [];
      const { sent, received } = await framesOf(page);
      const inRequest = (request) => [request.url().split("#")[0], request.postData(), JSON.stringify(request.headers())].some((part) => part?.includes(text));
      return [
        ...(page.url().includes(text) ? ["address"] : []),
        ...entries.filter((entry) => entry.url.includes(text)).map(() => "history"),
        ...inPage,
        ...inDatabase,
        ...(said.some((line) => line.includes(text)) ? ["console"] : []),
        ...([...sent, ...received].some((frame) => JSON.stringify(frame).includes(text)) ? ["socket"] : []),
        ...requests.filter(inRequest).map((request) => `${request.method()} ${new URL(request.url()).pathname}`),
      ].sort();
    },
  };
}

/** For each text, whether the page's memory still says it, and how many elements are held that are on no page, once what no one holds is gone. */
async function inMemory(page, texts) {
  // The browser keeps the last text a regular expression matched, for `RegExp.input`, until another matches.
  await page.evaluate(() => /^/.test(""));
  const devtools = await page.context().newCDPSession(page);
  let heap = "";
  devtools.on("HeapProfiler.addHeapSnapshotChunk", ({ chunk }) => (heap += chunk));
  await devtools.send("HeapProfiler.collectGarbage");
  await devtools.send("HeapProfiler.takeHeapSnapshot", { reportProgress: false });
  await devtools.detach();
  const { snapshot, nodes, strings } = JSON.parse(heap);
  const fields = snapshot.meta.node_fields;
  const DETACHED = 2;
  const detached = nodes.filter((value, i) => i % fields.length === fields.indexOf("detachedness") && value === DETACHED).length;
  return { said: texts.map((text) => strings.some((string) => string.includes(text))), detached };
}

/** The page that lived through it and one that just opened say the same, and the service agrees. */
async function endsAsAFreshLoad(page, { open, client }) {
  const channel = decodeURIComponent(new URL(page.url()).hash.replace("#/c/", ""));
  const fresh = await open(channel);
  await until(async () => {
    const [lived, opened] = [await shown(page), await shown(fresh)];
    assert.equal(lived.banner, null);
    // The page that lived through it may hold more of the history: it had read further back.
    const from = lived.messages.length - opened.messages.length;
    assert.ok(from >= 0);
    assert.deepEqual({ ...lived, messages: lived.messages.slice(from) }, opened);
  });
  await page.getByRole("log").evaluate((log) => (log.scrollTop = 0));
  await until(async () => {
    const older = page.getByRole("button", { name: "Ver mensagens anteriores" });
    if (await older.count()) await older.click({ timeout: 500 }).catch(() => {});
    assert.equal(await older.count(), 0);
  });
  await showsWhatIsHeld(page, client, channel);
}

async function run(browser, name, flow, folder) {
  const wire = await layWire();
  const appPort = await serveApp(`ws://127.0.0.1:${wire.port}`);
  const service = new Service(folder);
  const pages = [];
  const errors = [];
  const newPage = async (sameBrowserAs) => {
    const context = sameBrowserAs ?? (await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: "pt-BR", timezoneId: "America/Sao_Paulo" }));
    context.setDefaultTimeout(WITHIN);
    const page = await context.newPage();
    pages.push(page);
    const frames = { tried: 0, sent: [], received: [] };
    traffic.set(page, frames);
    page.on("websocket", (socket) => {
      frames.tried++;
      socket.on("framesent", ({ payload }) => frames.sent.push(JSON.parse(payload)));
      socket.on("framereceived", ({ payload }) => frames.received.push(JSON.parse(payload)));
    });
    page.on("pageerror", (error) => errors.push(`the page threw: ${error.stack}`));
    page.on("console", (message) => {
      // The browser itself logs a connection that fails. Only a flow that breaks one may see that.
      const failed = wire.mayFail && /^WebSocket connection to '[^']+' failed|^Failed to load resource: net::|^Access to fetch at '[^']+\/session' .* blocked by CORS policy/.test(message.text());
      // It logs as well what the service answers a device that is not in, or a link that lets no one in.
      const refused = mayBeRefused.has(page) && /\/(session|pair)$/.test(message.location().url) && /the server responded with a status of 4(01|04|09|10|29) /.test(message.text());
      // The app names no icon, and a browser asks its server for one all the same.
      const icon = message.location().url.endsWith("/favicon.ico");
      if (message.type() === "error" && !failed && !refused && !icon) errors.push(`the console says: ${message.text()} (${message.location().url})`);
    });
    return page;
  };
  /** A page in a browser with the size and the name of a phone's, which takes the tailnet's certificate. */
  const newPhone = async (sameBrowserAs) => {
    const userAgent = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1";
    const phone = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true, userAgent, ignoreHTTPSErrors: true };
    return newPage(sameBrowserAs ?? (await browser.newContext({ ...phone, locale: "pt-BR", timezoneId: "America/Sao_Paulo" })));
  };
  const origin = `http://127.0.0.1:${wire.port}`;
  /** Authorises the browser of `page`, as the owner does: the computer's command, and its link in another tab. */
  const letIn = async (page, at = origin, typed = undefined) => {
    const { code, used } = await service.link(typed);
    const tab = refusable(await newPage(page.context()));
    await tab.goto(`${at}/pair#${code}`);
    await getIn(tab);
    await within(used, "pair never heard that the link was used");
    await tab.close();
  };
  /** The app in a browser of its own that is authorised, once it holds the space. In `page`, when it is given. */
  const open = async (channel, page) => {
    page ??= await newPage();
    await letIn(page);
    await page.goto(`${origin}/${channel ? `#/c/${channel}` : ""}`);
    await page.locator(".app").waitFor();
    return page;
  };
  try {
    await service.start();
    wire.to = service.port;
    await flow({ service, wire, appPort, tailnet, origin, newPage, newPhone, letIn, open, client: await Client.connect(service) });
    if (errors.length > 0) throw new Error("the page had an error of its own");
    console.log(`ok   ${name}`);
    return true;
  } catch (error) {
    const tell = (text) => console.log(tellable(text));
    tell([`FAIL ${name}`, error.stack, ...errors].join("\n"));
    for (const page of pages) tell(`the page showed: ${await page.evaluate(() => document.body.innerText).catch(String)}`);
    return false;
  } finally {
    for (const page of pages) await page.context().close();
  }
}

async function drain(stops) {
  let first = null;
  for (const stop of stops.splice(0).reverse()) {
    try {
      await stop();
    } catch (error) {
      first ??= error;
    }
  }
  return first;
}

const tailnet = await layTailnet(lab);
const entries = Object.entries(flows);
const pending = entries.entries();
const passed = new Array(entries.length);
let failed = null;
const active = new Set();
let browser = null;
try {
  browser = await chromium.launch({ executablePath, headless: true, args: tailnet.browserArgs, env: { HOME: lab, PATH: "/usr/bin:/bin", TMPDIR: lab } });
  const work = async () => {
    for (const [i, [name, flow]] of pending) {
      if (failed !== null) break;
      const stops = [];
      active.add(stops);
      try {
        passed[i] = await flowStops.run(stops, run, browser, name, flow, `flow-${i}`);
      } catch (error) {
        failed ??= error;
        break;
      } finally {
        active.delete(stops);
        const stopError = await drain(stops);
        failed ??= stopError;
      }
    }
  };
  await Promise.allSettled(Array.from({ length: Math.min(concurrency, entries.length) }, work));
} finally {
  for (const stops of active) {
    const stopError = await drain(stops);
    failed ??= stopError;
  }
  if (browser !== null) {
    try {
      await browser.close();
    } catch (error) {
      failed ??= error;
    }
  }
  try {
    await tailnet.stop();
  } catch (error) {
    failed ??= error;
  }
}
if (failed !== null) throw failed;
const count = passed.filter(Boolean).length;
console.log(`${count}/${passed.length} flows ok`);
process.exitCode = count === passed.length ? 0 : 1;
