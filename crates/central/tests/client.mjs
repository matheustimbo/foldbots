// A client of the service in another language, over the contract's generated TypeScript package
// (packages/client-contract-ts). `program.rs` starts the service with the lab's bots and runs
//
//   node client.mjs ws://127.0.0.1:<port>/ <the control socket>
//
// Each device gets in by a link it asks for at that socket, as the computer's own command does. No code and
// no token is printed.
//
// Every frame goes through the package's own decoder. Each check prints a line; the last line is
// a JSON summary. A failed check ends the run with an error.

import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { request } from "node:http";
import { connect } from "node:net";
import { createInterface } from "node:readline";
import {
  CONTRACT_VERSION,
  ChannelId,
  CommandId,
  decodeServiceFrame,
  encodeCommandEnvelope,
  encodeMessageState,
} from "../../../packages/client-contract-ts/src/index.ts";

const [url, control] = process.argv.slice(2);
const newId = () => CommandId(randomBytes(18).toString("base64url"));
let passed = 0;
const check = async (name, run) => {
  await run();
  passed += 1;
  console.log(`ok ${name}`);
};

/** Asks for a link, and gives its code. The link lives until `end`. */
async function link() {
  const call = connect(control);
  call.write('{"order":"pair"}\n');
  for await (const line of createInterface({ input: call })) {
    const told = JSON.parse(line);
    assert.equal(told.told, "link");
    return { code: told.code, end: () => call.destroy() };
  }
  throw new Error("the control socket gave no link");
}

/** Lets a new device in: the headers and the subprotocols that open its connections. */
async function letIn(name) {
  const key = randomBytes(24).toString("base64url");
  const { code, end } = await link();
  const answer = await new Promise((resolve, reject) => {
    const post = request(new URL("/pair", url.replace("ws:", "http:")), { method: "POST" });
    post.on("error", reject);
    post.on("response", async (response) => {
      const body = await response.toArray();
      resolve({ status: response.statusCode, body: Buffer.concat(body).toString() });
    });
    post.end(JSON.stringify({ code, name, key }));
  });
  end();
  assert.equal(answer.status, 200);
  const { clientId, token } = JSON.parse(answer.body);
  return { clientId, protocols: ["foldbots", `foldbots.key.${key}`], headers: { authorization: `Bearer ${token}` } };
}

/** One connection: what it received, in order, and a way to wait for more. */
class Connection {
  constructor({ protocols, headers }) {
    this.frames = [];
    this.waiting = [];
    this.socket = new WebSocket(url, { protocols, headers });
    this.closed = new Promise((resolve) => {
      this.socket.addEventListener("close", (e) => resolve([e.code, e.reason]));
    });
    this.opened = new Promise((resolve, reject) => {
      this.socket.addEventListener("open", () => resolve());
      this.socket.addEventListener("error", () => reject(new Error("the connection failed")));
    });
    this.socket.addEventListener("message", (e) => {
      this.frames.push(decodeServiceFrame(e.data));
      for (const wake of this.waiting.splice(0)) wake();
    });
  }

  /** The first frame `pick` takes, from `from` on. */
  async first(pick, from = 0) {
    const deadline = Date.now() + 20_000;
    for (let at = from; ; at += 1) {
      while (at >= this.frames.length) {
        assert.ok(Date.now() < deadline, "nothing came for 20 s");
        await new Promise((resolve) => {
          this.waiting.push(resolve);
          setTimeout(resolve, 1_000).unref();
        });
      }
      const found = pick(this.frames[at]);
      if (found !== undefined) return found;
    }
  }

  send(command, commandId = newId()) {
    this.socket.send(JSON.stringify(encodeCommandEnvelope({ commandId, command })));
    return commandId;
  }

  async ask(command, commandId = newId()) {
    const from = this.frames.length;
    this.send(command, commandId);
    return this.first((f) => ("commandId" in f && f.commandId === commandId ? f.reply : undefined), from);
  }

  event(type, from = 0, holds = () => true) {
    return this.first((f) => ("seq" in f && f.event.type === type && holds(f.event) ? f.event : undefined), from);
  }

  async hello() {
    await this.opened;
    return this.ask({ type: "hello", contractVersion: CONTRACT_VERSION });
  }
}

const channelId = ChannelId("ch_bento");
const newestPage = { type: "readMessages", channelId };
const post = (text) => ({ type: "postMessage", channelId, text, attachments: [] });
const shown = (m) => ({ id: m.messageId, text: m.text, state: encodeMessageState(m.state) });

const own = await letIn("connection");
let connection = new Connection(own);
let clientId;

await check("connects and is welcomed", async () => {
  const welcome = await connection.hello();
  assert.equal(welcome.type, "welcome");
  assert.equal(connection.socket.protocol, "foldbots");
  clientId = welcome.clientId;
  assert.equal(clientId, own.clientId);
});

await check("reads the state and a page", async () => {
  const state = await connection.ask({ type: "readState" });
  assert.equal(state.type, "stateRead");
  assert.equal(state.bots.length, 3);
  const page = await connection.ask(newestPage);
  assert.deepEqual(page.messages.map((m) => m.text), ["Good morning", "Can you fix the HEIC test?"]);
});

await check("is kept out without its credential", async () => {
  const stranger = new Connection({ protocols: own.protocols });
  await assert.rejects(stranger.opened);
});

const steady = new Connection(await letIn("steady"));
await steady.hello();

let postId;
await check("posts, and drops while the reply streams in", async () => {
  const from = connection.frames.length;
  postId = newId();
  const reply = await connection.ask(post("Olá 🌍, how are the tests?"), postId);
  assert.deepEqual(reply, { type: "commandAccepted", alreadyApplied: false });
  const writing = await connection.event("messageCreated", from, (e) => e.message.author.kind === "bot");
  assert.equal(encodeMessageState(writing.message.state), "writing");
  await connection.event("messageAppended", from);
  connection.socket.close();
  await connection.closed;
});

await check("comes back to the state of a client that never dropped", async () => {
  connection = new Connection(own);
  assert.equal((await connection.hello()).clientId, clientId);
  // It never learned whether the post was applied, say: it sends it again.
  assert.deepEqual(await connection.ask(post("Olá 🌍, how are the tests?"), postId), {
    type: "commandAccepted",
    alreadyApplied: true,
  });
  const state = await connection.ask({ type: "readState" });
  const page = await connection.ask(newestPage);
  const held = page.messages.map(shown);
  // Follow the rest of the reply on top of the page.
  const at = connection.frames.length;
  const last = held.at(-1);
  if (last.state === "writing") {
    await connection.event("messageFinished");
    for (const f of connection.frames) {
      if (!("seq" in f) || BigInt(f.seq) <= BigInt(page.position)) continue;
      if (f.event.type === "messageAppended") {
        assert.equal(f.event.offset, [...last.text].length);
        last.text += f.event.text;
      }
      if (f.event.type === "messageFinished") {
        assert.equal(f.event.length, [...last.text].length);
        last.state = "complete";
      }
    }
  }
  assert.ok(at > 0 && BigInt(state.position) <= BigInt(page.position));
  const theirs = await steady.ask(newestPage);
  assert.deepEqual(held, theirs.messages.map(shown));
  assert.equal(held.length, 4);
});

await check("approves a request it read whole", async () => {
  const from = connection.frames.length;
  await connection.ask(post("ask me first"));
  const { request } = await connection.event("botRequestOpened", from);
  const read = await connection.ask({ type: "readRequest", requestId: request.requestId });
  assert.equal(read.request.detail.kind, "runCommand");
  const reply = await connection.ask({
    type: "answerBotRequest",
    requestId: request.requestId,
    reply: { answer: "approveOnce", approvalToken: read.approvalToken },
  });
  assert.deepEqual(reply, { type: "commandAccepted", alreadyApplied: false });
  await connection.event("messageFinished", from);
  const resolved = await steady.event("botRequestResolved");
  assert.equal(resolved.resolution.by, "client");
  assert.equal(resolved.resolution.clientId, clientId);
  const late = await steady.ask({
    type: "answerBotRequest",
    requestId: request.requestId,
    reply: { answer: "deny" },
  });
  assert.deepEqual(late, { type: "commandRejected", reason: "requestEnded" });
});

await check("reads back the request that ended, at its place", async () => {
  const ended = await connection.ask({ type: "readEndedRequests", channelId });
  assert.equal(ended.type, "endedRequestsRead");
  assert.equal(ended.hasOlder, false);
  const [{ request, resolution }] = ended.requests;
  assert.equal(request.kind, "runCommand");
  assert.equal(resolution.by, "client");
  const page = await connection.ask(newestPage);
  const after = page.messages.find((m) => m.messageId === request.place.after);
  assert.equal(after.text, "ask me first");
});

await check("hears why a message failed", async () => {
  const from = connection.frames.length;
  await connection.ask(post("fail"));
  const failed = await connection.event("messageFailed", from);
  assert.equal(failed.reason, "stopped");
  const page = await connection.ask(newestPage);
  assert.equal(page.messages.at(-1).failure, "stopped");
});

await check("asks whether the service is there", async () => {
  assert.deepEqual(await connection.ask({ type: "ping" }), { type: "commandAccepted", alreadyApplied: false });
});

await check("marks what it read", async () => {
  const page = await connection.ask(newestPage);
  const upTo = page.messages.at(-1).messageId;
  await connection.ask({ type: "markRead", channelId, upTo });
  const state = await steady.ask({ type: "readState" });
  assert.equal(state.channels.find((c) => c.channelId === channelId).readUpTo, upTo);
});

await check("is refused in words", async () => {
  const early = new Connection(await letIn("early"));
  await early.opened;
  assert.deepEqual(await early.ask({ type: "readState" }), { type: "commandRejected", reason: "helloFirst" });
  early.socket.close();
  assert.deepEqual(await connection.ask(post("something else"), postId), {
    type: "commandRejected",
    reason: "idReused",
  });
});

await check("learns why it was closed", async () => {
  connection.socket.send('{"commandId":"x"}');
  assert.deepEqual(await connection.closed, [1007, "undecodableFrame"]);
});

steady.socket.close();
await steady.closed;
console.log(JSON.stringify({ passed, frames: connection.frames.length + steady.frames.length }));
