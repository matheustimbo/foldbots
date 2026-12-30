// @vitest-environment node
// The client against the mock service: both speak text frames, so every command and event here
// crosses the contract's codec.
import { ApprovalToken, BotRequestId, FRAME_BYTES_MAX, GIVE_UP_AFTER_MAX_MS, GIVE_UP_AFTER_MS, PING_AFTER_MS, ClientId, CommandId, CommandLine, MessageId, Timestamp, decodeServiceFrame, encodeCommandEnvelope, type Command, type Device, type DeviceLinkId, type Event } from "@foldbots/client-contract";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { devicesOf } from "../../mock/devices.ts";
import { ACCESS, BENTO, CORAL, LABELS, NEW_KIND, PENDING, channelOf, request, scenario, type ScenarioName } from "../../mock/scenario.ts";
import { ENDED_PAGE, LINK_LASTS_MS, MockService, PAGE, THIS_CLIENT, type MockOptions } from "../../mock/service.ts";
import {
  ANSWER_GUARD_MS,
  BUSY_TRIES,
  CONNECT_TIMEOUT_MS,
  FoldClient,
  RECONNECT_FIRST_MS,
  RECONNECT_MAX_MS,
  REQUEST_READS,
  REPLY_TIMEOUT_MS,
  REREADS,
  REREAD_REFILL_MS,
  STABLE_MS,
  splitText,
} from "./client.ts";
import type { RemovedDevice } from "./devices.ts";
import { TEXT_MAX, codePoints, endedLines, newcomers, outgoingTexts, shownHistory } from "./model.ts";
import type { Transport } from "./transport.ts";

const DM = channelOf(BENTO);
const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
});

/** Every text the client sends, by connection. */
function listen(transport: Transport) {
  const sent: string[][] = [];
  const spied: Transport = {
    connect: async (handlers, signal) => {
      const connection = await transport.connect(handlers, signal);
      const texts: string[] = [];
      sent.push(texts);
      return {
        send: (text) => {
          texts.push(text);
          connection.send(text);
        },
        close: () => connection.close(),
      };
    },
  };
  return { transport: spied, sent };
}

/**
 * A network as slow as a frame says: each takes `ms(type)` to arrive, one after the other, and the
 * page hears of none before all of it is there, as in a browser.
 */
function slowly(transport: Transport, clock: Clock, ms: (reply: string | undefined) => number): Transport {
  return {
    connect: (handlers, signal) => {
      const waiting: string[] = [];
      const next = () => {
        const [text] = waiting;
        if (text === undefined) return;
        const { reply } = JSON.parse(text) as { reply?: { type: string } };
        clock.setTimer(() => {
          handlers.frame(text);
          waiting.shift();
          next();
        }, ms(reply?.type));
      };
      const frame = (text: string) => {
        waiting.push(text);
        if (waiting.length === 1) next();
      };
      return transport.connect({ ...handlers, frame }, signal);
    },
  };
}

interface SetupOptions {
  random?: () => number;
  version?: MockOptions["version"];
  /** How long a frame takes to arrive. */
  takes?: (reply: string | undefined) => number;
}

async function setup(name: ScenarioName = "away", { random = () => 1 - Number.EPSILON, version = 3, takes }: SetupOptions = {}) {
  const service = new MockService(scenario(name), { schedule: () => {}, version });
  const clock = new Clock();
  const wire = listen(takes === undefined ? service.transport : slowly(service.transport, clock, takes));
  const client = new FoldClient(wire.transport, { setTimer: clock.setTimer, now: clock.now, random });
  running.add(client);
  client.start();
  await clock.settle();
  const state = () => client.getState();
  const texts = (channel = DM) => shownHistory(state(), channel)?.messages.map((m) => m.text);
  return { service, clock, client, state, texts, sent: wire.sent };
}

const kinds = (texts: readonly string[] | undefined) => (texts ?? []).map((text) => (JSON.parse(text) as { command: { type: string } }).command.type);

describe("a connection", () => {
  it("says hello with the version, reads the state, and only then sends the rest", async () => {
    const { client, sent, state, clock } = await setup();
    expect(sent.map(kinds)).toEqual([["hello", "readState"]]);
    expect(JSON.parse(sent[0]?.[0] ?? "")).toMatchObject({ command: { type: "hello", contractVersion: 10 } });
    expect(state()).toMatchObject({ status: "live", clientId: THIS_CLIENT, position: 1000n, space: { name: "Lume" } });
    client.show(DM);
    await clock.settle();
    expect(kinds(sent[0])).toEqual(["hello", "readState", "readMessages", "readEndedRequests"]);
  });

  it("makes ids the service takes, a new one for each command", async () => {
    const { service, client, clock } = await setup();
    client.show(DM);
    client.postMessage(DM, "oi");
    await clock.settle();
    const ids = service.commands.map((c) => c.commandId);
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ids) expect(id.length).toBeGreaterThanOrEqual(22);
  });

  it("stops for good when the service no longer serves its version", async () => {
    const service = new MockService(scenario("away"));
    service.refuseNext("unsupportedVersion", "hello");
    const clock = new Clock();
    const client = new FoldClient(service.transport, { setTimer: clock.setTimer });
    client.start();
    await clock.settle();
    expect(client.getState().status).toBe("outdated");
    await clock.advance(10 * RECONNECT_MAX_MS);
    expect(client.getState().status).toBe("outdated");
    expect(service.received("hello")).toHaveLength(1);
  });

  it("reads the state and the pages on screen again after a drop, keeping what it showed meanwhile", async () => {
    const { service, client, clock, state, texts, sent } = await setup();
    client.show(DM);
    await clock.settle();
    const before = texts();
    service.dropConnections();
    expect(state().status).toBe("offline");
    service.post(DM, { kind: "bot", botId: BENTO }, "Durante a queda");
    expect(texts()).toEqual(before);
    await clock.advance(500);
    expect(state().status).toBe("live");
    expect(kinds(sent[1])).toEqual(["hello", "readState", "readMessages", "readEndedRequests"]);
    expect(texts()).toEqual([...(before ?? []), "Durante a queda"]);
  });

  it("waits longer after each failure, never past the most, and starts over only after a stable while", async () => {
    const { service, clock, state } = await setup();
    const reconnects = () => clock.waits.filter((ms) => ms !== CONNECT_TIMEOUT_MS && ms !== REPLY_TIMEOUT_MS && ms !== STABLE_MS).map(Math.round);
    service.refuseConnections(true);
    service.dropConnections();
    await clock.advance(200_000);
    expect(reconnects().slice(0, 9)).toEqual([500, 1000, 2000, 4000, 8000, 16_000, RECONNECT_MAX_MS, RECONNECT_MAX_MS, RECONNECT_MAX_MS]);
    service.refuseConnections(false);
    while (state().status !== "live") await clock.advance(1000);
    service.dropConnections(); // it lasted less than the stable while
    expect(Math.round(clock.waits.at(-1) ?? 0)).toBe(RECONNECT_MAX_MS);
    await clock.advance(RECONNECT_MAX_MS + STABLE_MS);
    service.dropConnections();
    expect(Math.round(clock.waits.at(-1) ?? 0)).toBe(500);
  });

  it("waits between half and all of each delay", async () => {
    const { service, clock } = await setup("away", { random: () => 0 });
    service.dropConnections();
    expect(clock.waits.at(-1)).toBe(250);
  });

  it("gives up on a transport that never connects, and on a command never answered", async () => {
    const clock = new Clock();
    let connects = 0;
    const deaf: Transport = {
      connect: () => {
        connects++;
        return connects === 1 ? new Promise(() => {}) : Promise.resolve({ send: () => {}, close: () => {} });
      },
    };
    const client = new FoldClient(deaf, { setTimer: clock.setTimer, random: () => 0 });
    running.add(client);
    client.start();
    await clock.advance(CONNECT_TIMEOUT_MS);
    expect(client.getState().status).toBe("offline");
    await clock.advance(250);
    expect(connects).toBe(2);
    await clock.advance(PING_AFTER_MS + GIVE_UP_AFTER_MS - 1);
    expect(client.getState().status).toBe("connecting");
    await clock.advance(1);
    expect(client.getState().status).toBe("offline");
  });

  it("starts over from a state read after a frame it cannot decode", async () => {
    const { service, clock, state, sent } = await setup();
    service.sendText('{"seq":"1001","at":"2026-12-21T10:00:00Z","event":{"type":"botChanged"}}');
    await clock.settle();
    expect(state().status).toBe("offline");
    await clock.advance(500);
    expect(state().status).toBe("live");
    expect(sent.map(kinds)).toEqual([["hello", "readState"], ["hello", "readState"]]);
  });

  it("sends nothing more after stop, and leaves no timer", async () => {
    const { service, client, clock } = await setup();
    client.postMessage(DM, "oi");
    client.stop();
    await clock.settle();
    expect(service.received("postMessage")).toEqual([]);
    expect(clock.pending).toBe(0);
  });
});

describe("a service that goes quiet", () => {
  const pings = (service: MockService) => service.received("ping").length;

  it("is asked whether it is there after a quiet while, and kept as long as anything arrives", async () => {
    const { service, clock, state } = await setup();
    await clock.advance(PING_AFTER_MS - 1);
    expect(pings(service)).toBe(0);
    service.emit({ type: "botActivityChanged", botId: BENTO, activity: "idle" });
    await clock.advance(PING_AFTER_MS - 1);
    expect(pings(service)).toBe(0);
    await clock.advance(1);
    expect(pings(service)).toBe(1);
    await clock.advance(10 * PING_AFTER_MS);
    expect(pings(service)).toBe(11);
    expect(state()).toMatchObject({ status: "live", pending: new Map() });
    expect(service.received("hello")).toHaveLength(1);
  });

  it("is given up within the two waits together, with no command waiting", async () => {
    const { service, clock, state } = await setup();
    service.goSilent(true);
    await clock.advance(PING_AFTER_MS + GIVE_UP_AFTER_MS - 1);
    expect(state().status).toBe("live");
    await clock.advance(1);
    expect(state().status).toBe("offline");
    service.goSilent(false);
    await clock.advance(500);
    expect(state().status).toBe("live");
  });

  it("gets one ping at a time, and any frame counts as its answer", async () => {
    const { service, clock, state, sent } = await setup();
    const asked = () => kinds(sent[0]).filter((kind) => kind === "ping").length;
    // The ping is lost, and what the service says later is not. Each time it says something, the
    // client has been quiet for long enough to ask again.
    const heard = service.commands.length;
    service.goSilent(true);
    await clock.advance(PING_AFTER_MS);
    service.goSilent(false);
    for (let i = 0; i < 2; i++) {
      service.emit({ type: "botActivityChanged", botId: BENTO, activity: "idle" });
      await clock.advance(PING_AFTER_MS + 1000);
    }
    expect(service.commands).toHaveLength(heard);
    expect(asked()).toBe(1);
    expect(state().status).toBe("live");
  });

  it("is there when it is busy", async () => {
    const busy = await setup();
    busy.service.refuseNext("busy", "ping");
    await busy.clock.advance(2 * PING_AFTER_MS - 1);
    expect(pings(busy.service)).toBe(1); // it was answered: it does not go again
    await busy.clock.advance(PING_AFTER_MS);
    expect(busy.state().status).toBe("live");
    expect(busy.service.received("hello")).toHaveLength(1);
  });

  it("is not asked when it is older than the ping, and its silence says nothing", async () => {
    const { service, client, clock, state } = await setup("away", { version: 2 });
    await clock.advance(100 * PING_AFTER_MS);
    expect(pings(service)).toBe(0);
    expect(state()).toMatchObject({ status: "live", pending: new Map() });
    expect(service.received("hello")).toHaveLength(1);
    // A command it does not answer still tells.
    service.goSilent(true);
    client.postMessage(DM, "oi");
    await clock.advance(REPLY_TIMEOUT_MS);
    expect(state().status).toBe("offline");
  });
});

describe("a slow network", () => {
  const page = (ms: number) => (reply: string | undefined) => (reply === "messagesRead" ? ms : 0);

  it("brings in the end a page that takes longer than the first wait", async () => {
    const { service, client, clock, texts, state } = await setup("away", { takes: page(45_000) });
    client.show(DM);
    await clock.advance(5 * 60_000);
    expect(texts()?.length).toBeGreaterThan(0);
    expect(state().status).toBe("live");
    // Cut at the first wait and at the second one, and not at the third.
    expect(service.received("hello").length).toBeLessThanOrEqual(3);
  });

  it("brings in the end a page of the largest size at 10 kB a second", async () => {
    const { service, client, clock, texts, state } = await setup("away", { takes: page(FRAME_BYTES_MAX / 10) });
    client.show(DM);
    await clock.advance(10 * 60_000);
    expect(texts()?.length).toBeGreaterThan(0);
    expect(state().status).toBe("live");
    // Each connection waited twice as long as the one before it, and the fifth long enough.
    expect(service.received("hello").length).toBeLessThanOrEqual(5);
  });

  it("asks less and less often for a page it cannot bring", async () => {
    const { service, client, clock } = await setup("away", { takes: page(10 * 60_000) });
    client.show(DM);
    await clock.advance(20 * 60_000);
    const growing = [500, 1000, 2000, 4000, 8000, 16_000];
    expect(clock.waits.map(Math.round).filter((ms) => growing.includes(ms))).toEqual(growing);
    // Neither the silence nor a command without an answer is borne for longer than this.
    expect(Math.max(...clock.waits.filter((ms) => ms !== 10 * 60_000))).toBeLessThanOrEqual(PING_AFTER_MS + GIVE_UP_AFTER_MAX_MS);
    // Each connection waits the longest there is, and then the longest between two.
    expect(service.received("hello").length).toBeLessThan((20 * 60_000) / (PING_AFTER_MS + GIVE_UP_AFTER_MAX_MS) + 4);
  });

  it("keeps waiting for the answers behind one that is on its way", async () => {
    const { service, client, clock, state } = await setup("requests", { takes: (reply) => (reply === "requestRead" ? 20_000 : 0) });
    await clock.advance(0);
    const ids = state().requests.slice(0, 4).map((r) => r.requestId);
    expect(ids).toHaveLength(4);
    ids.forEach((id) => client.showRequest(id));
    await clock.advance(90_000);
    expect(ids.filter((id) => state().details.has(id))).toEqual(ids);
    expect(service.received("hello")).toHaveLength(1);
  });

  it("is quick again once a ping is answered in time: a silence is noticed as at first, and the first wait follows", async () => {
    let slow = 45_000;
    const { service, client, clock, state, texts } = await setup("away", { takes: (reply) => page(slow)(reply) });
    client.show(DM);
    await clock.advance(5 * 60_000);
    expect(texts()?.length).toBeGreaterThan(0);
    slow = 0;
    await clock.advance(3 * PING_AFTER_MS);
    service.emit({ type: "botActivityChanged", botId: BENTO, activity: "idle" });
    await clock.settle();
    service.goSilent(true);
    await clock.advance(PING_AFTER_MS + GIVE_UP_AFTER_MS - 1);
    expect(state().status).toBe("live");
    await clock.advance(1);
    expect(state().status).toBe("offline");
    service.goSilent(false);
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().status).toBe("live");
  });
});

describe("a service that turns the client away", () => {
  it("keeps the reason while it tries again, less and less often, until it gets in", async () => {
    const reason = "tooManyConnections";
    const { service, clock, state } = await setup();
    service.turnAway(reason);
    service.dropConnections();
    expect(state().closed).toBeNull();
    await clock.advance(500);
    expect(state()).toMatchObject({ status: "offline", closed: reason });
    await clock.advance(1000);
    expect(state().closed).toBe(reason);
    expect(clock.waits.at(-1)).toBeGreaterThan(1999);
    service.turnAway(null);
    await clock.advance(RECONNECT_MAX_MS);
    expect(state()).toMatchObject({ status: "live", closed: null });
  });

  it("forgets the reason once a connection breaks with none, and takes one it does not know as a lost connection", async () => {
    const { service, clock, state } = await setup();
    service.turnAway("tooManyConnections");
    service.dropConnections();
    await clock.advance(500);
    service.refuseConnections(true);
    await clock.advance(1000);
    expect(state()).toMatchObject({ status: "offline", closed: null });
    service.refuseConnections(false);
    for (const reason of [{ raw: "maintenance" }, null]) {
      service.turnAway(reason);
      await clock.advance(RECONNECT_MAX_MS);
    }
    expect(state().status).toBe("live");
    service.dropConnections("x".repeat(65)); // no reason of the contract is this long
    expect(state()).toMatchObject({ status: "offline", closed: null });
  });
});

describe("the requests that ended", () => {
  const ask = (id: string, minutesAgo: number) => request(id, CORAL, Timestamp(new Date(Date.now() - minutesAgo * 60_000).toISOString()), { kind: "runCommand", command: CommandLine("ls"), directory: null, destination: [] });
  const lines = (state: () => ReturnType<FoldClient["getState"]>) => [...endedLines(state(), channelOf(CORAL)).values()].flat().map((e) => e.request.requestId);

  it("are read with the messages on screen, as far back as those go, and again after a reconnect", async () => {
    const { service, client, clock, state } = await setup("requests");
    const coral = channelOf(CORAL);
    const ids = Array.from({ length: ENDED_PAGE + 3 }, (_, i) => `request-old-${i}`);
    // The newest page of messages goes back 41 hours: all but the first belong to it.
    ids.forEach((id, i) => {
      service.ask(ask(id, i === 0 ? 2990 : 100 - i));
      service.resolve(BotRequestId(id), { by: "expired" });
    });
    await clock.settle();
    client.show(coral);
    await clock.settle();
    expect(service.received("readEndedRequests")).toEqual([
      { type: "readEndedRequests", channelId: coral },
      { type: "readEndedRequests", channelId: coral, before: ids[3] },
    ]);
    expect(lines(state).slice(-ids.length + 1)).toEqual(ids.slice(1));
    service.dropConnections();
    await clock.advance(500);
    expect(service.received("readEndedRequests")).toHaveLength(4);
    expect(lines(state).slice(-ids.length + 1)).toEqual(ids.slice(1));
  });

  it("are asked for once when the service refuses, and never of an older service", async () => {
    const { service, client, clock, state } = await setup();
    service.refuseNext("notFound", "readEndedRequests");
    client.show(DM);
    await clock.advance(60_000);
    expect(service.received("readEndedRequests")).toHaveLength(1);
    expect(state().status).toBe("live");
    const old = await setup("away", { version: 2 });
    old.client.show(DM);
    await old.clock.advance(60_000);
    expect(old.service.received("readEndedRequests")).toEqual([]);
    expect(old.texts()?.length).toBeGreaterThan(0);
  });
});

describe("commands", () => {
  it("sends the same envelope again after a lost answer, and the service applies it once", async () => {
    const { service, client, clock, state, texts, sent } = await setup();
    client.show(DM);
    service.loseNextReply();
    const [commandId = CommandId("")] = client.postMessage(DM, "Pode enviar");
    await clock.settle();
    expect(state().status).toBe("offline");
    expect(service.applied(commandId)).toBe(true);
    await clock.advance(500);
    expect(service.receivedCount(commandId)).toBe(2);
    const posts = sent.flat().filter((text) => text.includes("postMessage"));
    expect(posts).toHaveLength(2);
    expect(posts[0]).toBe(posts[1]);
    expect(state().outgoing).toEqual([]);
    expect(texts()?.filter((text) => text === "Pode enviar")).toHaveLength(1);
  });

  it("keeps what the owner writes offline, and sends it in order", async () => {
    const { service, client, clock, state } = await setup();
    service.dropConnections();
    for (const text of ["um", "dois", "três"]) client.postMessage(DM, text);
    expect(state().outgoing.map((o) => o.status)).toEqual(["sending", "sending", "sending"]);
    await clock.advance(500);
    expect(service.texts(DM).slice(-3)).toEqual(["um", "dois", "três"]);
    expect(state().outgoing).toEqual([]);
  });

  it("asks a busy service again with the same envelope, without letting the next message pass", async () => {
    const { service, client, clock, sent } = await setup();
    service.refuseNext("busy");
    const [first = CommandId("")] = client.postMessage(DM, "um");
    client.postMessage(DM, "dois");
    await clock.settle();
    expect(service.received("postMessage").map((c) => c.text)).toEqual(["um"]);
    await clock.advance(1000);
    expect(service.receivedCount(first)).toBe(2);
    expect(service.texts(DM).slice(-2)).toEqual(["um", "dois"]);
    const [one, two] = sent.flat().filter((text) => text.includes('"um"'));
    expect(one).toBe(two);
  });

  it("shows a message not sent when the service stays busy, and sends it again when asked", async () => {
    const { service, client, clock, state } = await setup();
    for (let i = 0; i < BUSY_TRIES; i++) service.refuseNext("busy");
    const [commandId = CommandId("")] = client.postMessage(DM, "um");
    await clock.advance(60_000);
    expect(service.receivedCount(commandId)).toBe(BUSY_TRIES);
    expect(state().outgoing).toMatchObject([{ commandId, status: "failed", refusal: "busy" }]);
    client.retry(commandId);
    await clock.settle();
    expect(service.receivedCount(commandId)).toBe(BUSY_TRIES + 1);
    expect(service.texts(DM).at(-1)).toBe("um");
    expect(state().outgoing).toEqual([]);
  });

  describe("a text of several parts", () => {
    const PARTS = ["a", "b", "c"].map((c) => c.repeat(TEXT_MAX));
    const posted = (service: MockService) => service.texts(DM).filter((text) => text.length === TEXT_MAX);

    it("sends no part before the ones ahead of it were accepted, also after one stops and is sent again", async () => {
      const { service, client, clock, state } = await setup();
      for (let i = 0; i < BUSY_TRIES; i++) service.refuseNext("busy");
      const ids = client.postMessage(DM, PARTS.join(""));
      expect(ids).toHaveLength(3);
      await clock.advance(60_000);
      expect(posted(service)).toEqual([]);
      expect(state().outgoing.map((o) => o.status)).toEqual(["failed", "failed", "failed"]);
      // What the owner writes meanwhile is another text: it does not wait.
      client.postMessage(DM, "outra");
      await clock.settle();
      expect(service.texts(DM).at(-1)).toBe("outra");
      client.retry(ids[0] ?? CommandId(""));
      await clock.settle();
      expect(posted(service)).toEqual(PARTS);
      expect(state().outgoing).toEqual([]);
      for (const id of ids) expect(service.applied(id)).toBe(true);
    });

    it("has one state on screen, holding what was not accepted yet", async () => {
      const { service, client, clock, state } = await setup();
      const whole = () => outgoingTexts(state(), DM);
      const ids = client.postMessage(DM, PARTS.join(""));
      expect(whole()).toMatchObject([{ id: ids[0], text: PARTS.join(""), status: "sending" }]);
      service.refuseNext("invalid"); // the first part
      await clock.settle();
      expect(whole()).toMatchObject([{ id: ids[0], text: PARTS.join(""), status: "failed", refusal: "invalid" }]);
      expect(service.received("postMessage")).toHaveLength(1);
      client.dismiss(ids[0] ?? CommandId(""));
      expect(whole()).toEqual([]);
      await clock.advance(60_000);
      service.dropConnections();
      await clock.advance(500);
      expect(posted(service)).toEqual([]);
    });
  });

  it("never sends a rejected command again, not even when asked or after a reconnect", async () => {
    const { service, client, clock, state } = await setup();
    service.refuseNext("invalid");
    const [commandId = CommandId("")] = client.postMessage(DM, "recusada");
    await clock.settle();
    expect(state().outgoing).toMatchObject([{ status: "failed", refusal: "invalid" }]);
    client.retry(commandId);
    service.dropConnections();
    await clock.advance(500);
    expect(service.receivedCount(commandId)).toBe(1);
    client.dismiss(commandId);
    expect(state().outgoing).toEqual([]);
  });

  it("never sends again the bytes the service closed the connection over", async () => {
    const { service, client, clock, state, sent } = await setup();
    service.loseNextReply(); // no answer arrives: the close is what the client hears
    const [commandId = CommandId("")] = client.postMessage(DM, "o serviço não leu");
    service.dropConnections("undecodableFrame");
    await clock.advance(500);
    expect(state().status).toBe("live");
    expect(state().outgoing).toMatchObject([{ commandId, status: "failed", refusal: "undecodable" }]);
    client.retry(commandId);
    await clock.advance(RECONNECT_MAX_MS);
    const all = sent.flat();
    expect(new Set(all).size).toBe(all.length);
  });

  it("does not send a frame the service could not decode", async () => {
    const { service, client, clock, state } = await setup("requests");
    client.showRequest(ACCESS);
    await clock.settle();
    client.answer(ACCESS, { answer: "denyWithNote", note: "x".repeat(4001) });
    await clock.settle();
    expect(state().answers.get(ACCESS)).toMatchObject({ status: "failed", refusal: "invalid" });
    expect(service.received("answerBotRequest")).toEqual([]);
    expect(state().status).toBe("live");
  });

  it("splits a text past the contract's bound into messages that hold all of it", async () => {
    const { service, client, clock } = await setup();
    const text = `${"palavra ".repeat(2500)}\n${"👩\u200D💻".repeat(6000)}`;
    expect(client.postMessage(DM, text)).toHaveLength(3);
    await clock.settle();
    const posted = service.received("postMessage").map((c) => c.text);
    expect(posted.join("")).toBe(text);
    for (const piece of posted) expect(codePoints(piece)).toBeLessThanOrEqual(TEXT_MAX);
    expect(posted[0]?.endsWith("palavra ")).toBe(true);
  });

  it("splits at a line break when a piece has one near its end", () => {
    const [first] = splitText(`${"a ".repeat(6000)}\n${"b ".repeat(6000)}`);
    expect(first).toBe(`${"a ".repeat(6000)}\n`);
    expect(splitText("curto")).toEqual(["curto"]);
  });

  it("splits between whole characters, never inside a letter with its marks or a composed emoji", () => {
    const parts = [...new Intl.Segmenter().segment("e\u0301👩\u200D💻🇧🇷👍🏽")].map((s) => s.segment);
    for (const character of parts) {
      for (let before = TEXT_MAX - codePoints(character); before <= TEXT_MAX; before++) {
        const text = `${"a".repeat(before)}${character}fim`;
        const pieces = splitText(text);
        expect(pieces.join("")).toBe(text);
        expect(pieces).toHaveLength(2);
        expect(pieces.filter((piece) => piece.includes(character))).toHaveLength(1);
        for (const piece of pieces) expect(codePoints(piece)).toBeLessThanOrEqual(TEXT_MAX);
      }
    }
    // One character longer than a message has to be cut, and still loses nothing.
    const endless = `a${"\u0301".repeat(2 * TEXT_MAX)}`;
    expect(splitText(endless).join("")).toBe(endless);
    for (const piece of splitText(endless)) expect(codePoints(piece)).toBeLessThanOrEqual(TEXT_MAX);
  });

  it("dismisses the away notice once", async () => {
    const { service, client, clock, state } = await setup();
    client.dismissAway();
    client.dismissAway();
    await clock.settle();
    client.dismissAway();
    await clock.settle();
    expect(service.received("dismissAway")).toHaveLength(1);
    expect(state().away?.dismissed).toBe(true);
  });
});

describe("requests", () => {
  it("reads a request only while it is on screen", async () => {
    const { service, client, clock, state } = await setup();
    expect(service.received("readRequest")).toEqual([]);
    client.showRequest(PENDING);
    client.showRequest(PENDING);
    await clock.settle();
    expect(service.received("readRequest")).toHaveLength(1);
    expect(state().details.get(PENDING)?.request.detail.kind).toBe("runCommand");
  });

  it("does not approve what this client has not read, and approves with the token of its read", async () => {
    const { service, client, clock, state } = await setup();
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(false);
    client.showRequest(PENDING);
    await clock.settle();
    const token = state().details.get(PENDING)?.approvalToken;
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(true);
    // The first answer wins, however many times the owner taps.
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(false);
    expect(client.answer(PENDING, { answer: "deny" })).toBe(false);
    await clock.settle();
    expect(service.received("answerBotRequest")).toEqual([{ type: "answerBotRequest", requestId: PENDING, reply: { answer: "approveOnce", approvalToken: token } }]);
    expect(state().requests).toEqual([]);
    expect(state().ended).toMatchObject([{ resolution: { by: "client", clientId: THIS_CLIENT, answer: "approveOnce" } }]);
  });

  it("does not approve with a read from before the state was read again, but still refuses", async () => {
    const { service, client, clock, state } = await setup();
    client.showRequest(PENDING);
    await clock.settle();
    expect(state().details.has(PENDING)).toBe(true);
    service.refuseNext("invalid", "readRequest");
    service.dropConnections();
    await clock.advance(500);
    expect(state().status).toBe("live");
    expect(state().fadedDetails.has(PENDING)).toBe(true);
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(false);
    expect(client.answer(PENDING, { answer: "deny" })).toBe(true);
    await clock.settle();
    expect(service.received("answerBotRequest").map((c) => c.reply)).toEqual([{ answer: "deny" }]);
  });

  it("does not approve while disconnected, and approves later only with a read of the new connection", async () => {
    const { service, client, clock, state } = await setup();
    client.showRequest(PENDING);
    await clock.settle();
    const old = state().details.get(PENDING)?.approvalToken;
    service.dropConnections();
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(false);
    expect(state().fadedDetails.has(PENDING)).toBe(true); // still on screen
    await clock.advance(500);
    expect(service.received("answerBotRequest")).toEqual([]);
    const token = state().details.get(PENDING)?.approvalToken;
    expect(token).not.toBe(old);
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(true);
    await clock.settle();
    expect(service.received("answerBotRequest").map((c) => c.reply)).toEqual([{ answer: "approveOnce", approvalToken: token }]);
  });

  it("keeps a refusal made while disconnected, which changes nothing when the request ended meanwhile", async () => {
    const refuse = async (meanwhile: (service: MockService) => void) => {
      const { service, client, clock, state } = await setup();
      client.showRequest(PENDING);
      await clock.settle();
      service.dropConnections();
      expect(client.answer(PENDING, { answer: "deny" })).toBe(true);
      meanwhile(service);
      await clock.advance(500);
      return { service, state };
    };
    const kept = await refuse(() => {});
    expect(kept.state().ended).toMatchObject([{ resolution: { by: "client", clientId: THIS_CLIENT, answer: "deny" } }]);
    const late = await refuse((service) => service.resolve(PENDING, { by: "client", clientId: ClientId("client-of-the-phone"), answer: "approveOnce" }));
    // The service refused it: the request ended once, and this client does not claim the refusal did it.
    expect(late.service.received("answerBotRequest")).toHaveLength(1);
    expect(late.state().ended).toMatchObject([{ resolution: null }]);
  });

  it("ignores an approval of another request right after an answer, and again right after the answered one leaves", async () => {
    const { service, client, clock, state } = await setup("requests");
    for (const id of [PENDING, ACCESS]) client.showRequest(id);
    await clock.settle();
    // The service takes its time: the answered request leaves later than the first click.
    service.refuseNext("busy", "answerBotRequest");
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(true);
    expect(client.answer(ACCESS, { answer: "approveOnce" })).toBe(false);
    await clock.advance(ANSWER_GUARD_MS);
    expect(state().requests.some((r) => r.requestId === PENDING)).toBe(false);
    expect(client.answer(ACCESS, { answer: "approveOnce" })).toBe(false);
    await clock.advance(ANSWER_GUARD_MS - 1);
    expect(client.answer(ACCESS, { answer: "approveForSession" })).toBe(false);
    await clock.advance(1);
    expect(client.answer(ACCESS, { answer: "approveOnce" })).toBe(true);
  });

  it("ignores a refusal of another request right after an answer too, and takes it a moment later", async () => {
    const { service, client, clock } = await setup("requests");
    for (const id of [PENDING, ACCESS, LABELS]) client.showRequest(id);
    await clock.settle();
    expect(client.answer(PENDING, { answer: "deny" })).toBe(true);
    expect(client.answer(ACCESS, { answer: "deny" })).toBe(false);
    expect(client.answer(ACCESS, { answer: "denyWithNote", note: "Não" })).toBe(false);
    expect(client.answer(ACCESS, { answer: "cancelTask" })).toBe(false);
    expect(client.answer(LABELS, { answer: "dismiss" })).toBe(false);
    await clock.advance(ANSWER_GUARD_MS);
    expect(client.answer(ACCESS, { answer: "deny" })).toBe(true);
    await clock.settle();
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([PENDING, ACCESS]);
  });

  it("ignores an answer to another request that was pressed inside that time, though it hears of it after", async () => {
    const { client, clock } = await setup("requests");
    for (const id of [PENDING, ACCESS]) client.showRequest(id);
    await clock.settle();
    expect(client.answer(PENDING, { answer: "deny" })).toBe(true);
    await clock.settle(); // it left, and the time counts from here too
    const from = clock.now();
    await clock.advance(ANSWER_GUARD_MS + 30);
    expect(client.answer(ACCESS, { answer: "approveOnce" }, from + ANSWER_GUARD_MS - 12)).toBe(false);
    expect(client.answer(ACCESS, { answer: "approveOnce" }, from + ANSWER_GUARD_MS)).toBe(true);
  });

  it("with an answer that does not say when it was pressed, waits for the time and for its timer", async () => {
    let ahead = 0;
    const service = new MockService(scenario("requests"), { schedule: () => {} });
    const clock = new Clock();
    const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: () => clock.now() + ahead });
    running.add(client);
    client.start();
    for (const id of [PENDING, ACCESS]) client.showRequest(id);
    await clock.settle();
    expect(client.answer(PENDING, { answer: "deny" })).toBe(true);
    await clock.settle();
    ahead = ANSWER_GUARD_MS + 100; // a busy page: the time is over, and its timer did not run yet
    expect(client.answer(ACCESS, { answer: "deny" })).toBe(false);
    ahead = -100; // and a timer that ran a little early
    await clock.advance(ANSWER_GUARD_MS);
    expect(client.answer(ACCESS, { answer: "deny" })).toBe(false);
    ahead = 0;
    expect(client.answer(ACCESS, { answer: "deny" })).toBe(true);
  });

  it("reads at most a few whole requests at a time, and the others as those arrive", async () => {
    const seed = scenario("away");
    const requests = Array.from({ length: 11 }, (_, i) => request(`request-${i}`, BENTO, Timestamp("2026-12-21T10:00:00Z"), { kind: "runCommand", command: CommandLine("ls"), directory: null, destination: [] }));
    const service = new MockService({ ...seed, requests }, { schedule: () => {} });
    const waiting: string[] = [];
    let deliver: (text: string) => void = () => {};
    const slow: Transport = {
      connect: (handlers, signal) => {
        deliver = (text) => handlers.frame(text);
        return service.transport.connect({ ...handlers, frame: (text) => (text.includes('"requestRead"') ? void waiting.push(text) : handlers.frame(text)) }, signal);
      },
    };
    const clock = new Clock();
    const client = new FoldClient(slow, { setTimer: clock.setTimer });
    running.add(client);
    client.start();
    await clock.settle();
    for (const { requestId } of requests) client.showRequest(requestId);
    await clock.settle();
    expect(REQUEST_READS).toBe(4);
    expect(service.received("readRequest")).toHaveLength(4);
    while (waiting.length > 0) {
      deliver(waiting.shift() ?? "");
      await clock.settle();
      expect(waiting.length).toBeLessThanOrEqual(4);
    }
    expect(client.getState().details.size).toBe(11);
  });

  it("refuses with no token", async () => {
    const { service, client, clock } = await setup();
    client.showRequest(PENDING);
    await clock.settle();
    client.answer(PENDING, { answer: "denyWithNote", note: "Agora não" });
    await clock.settle();
    expect(service.received("answerBotRequest")[0]?.reply).toEqual({ answer: "denyWithNote", note: "Agora não" });
  });

  it("offers only what the request offers, and never an approval of a kind it does not know", async () => {
    const { service, client, clock } = await setup("requests");
    for (const id of [NEW_KIND, PENDING, LABELS]) client.showRequest(id);
    await clock.settle();
    expect(client.answer(NEW_KIND, { answer: "approveOnce" })).toBe(false);
    expect(client.answer(PENDING, { answer: "dismiss" })).toBe(false);
    expect(client.answer(PENDING, { answer: "reply", replies: [] })).toBe(false);
    expect(client.answer(LABELS, { answer: "approveOnce" })).toBe(false);
    expect(client.answer(BotRequestId("request-of-nobody"), { answer: "deny" })).toBe(false);
    expect(client.answer(NEW_KIND, { answer: "deny" })).toBe(true);
    await clock.settle();
    expect(service.received("answerBotRequest")).toHaveLength(1);
  });

  it("reads the request again when the service cannot tie the approval to a read", async () => {
    const { service, client, clock, state } = await setup();
    client.showRequest(PENDING);
    await clock.settle();
    service.refuseNext("notShown");
    client.answer(PENDING, { answer: "approveOnce" });
    await clock.settle();
    expect(state().answers.get(PENDING)).toMatchObject({ status: "failed", refusal: "notShown" });
    expect(service.received("readRequest")).toHaveLength(2);
    expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(true);
    await clock.settle();
    expect(state().requests).toEqual([]);
  });

  it("says how a request ended when the answer's own answer was lost with the connection", async () => {
    const { service, client, clock, state } = await setup();
    client.showRequest(PENDING);
    await clock.settle();
    // The connection drops before the event and the reply: the state read only says it is gone.
    client.answer(PENDING, { answer: "approveOnce" });
    service.loseNextReply();
    service.resolve(PENDING, { by: "withdrawn" });
    service.dropConnections();
    await clock.advance(500);
    expect(state().ended).toMatchObject([{ resolution: null }]);
    expect(state().answers.size).toBe(0);
  });

  it("keeps the reason a request could not be read, and reads it again only when asked", async () => {
    const { service, client, clock, state } = await setup();
    service.refuseNext("invalid", "readRequest");
    client.showRequest(PENDING);
    await clock.advance(60_000);
    expect(state().requestRefusals.get(PENDING)).toBe("invalid");
    expect(service.received("readRequest")).toHaveLength(1);
    client.readRequest(PENDING);
    await clock.settle();
    expect(state().details.has(PENDING)).toBe(true);
  });
});

describe("history", () => {
  it("reads older pages one at a time, until there are none", async () => {
    const { service, client, clock, state, texts } = await setup("requests");
    const coral = channelOf(CORAL);
    client.show(coral);
    await clock.settle();
    expect(texts(coral)).toHaveLength(PAGE);
    client.readOlder(coral);
    client.readOlder(coral);
    await clock.settle();
    expect(service.received("readMessages")).toHaveLength(2);
    client.readOlder(coral);
    await clock.settle();
    expect(texts(coral)).toEqual(service.texts(coral));
    expect(state().histories.get(coral)?.hasOlder).toBe(false);
    client.readOlder(coral);
    await clock.settle();
    expect(service.received("readMessages")).toHaveLength(3);
  });

  it("brings back after a reconnect everything that was on screen", async () => {
    const { service, client, clock, state, texts } = await setup("requests");
    const coral = channelOf(CORAL);
    client.show(coral);
    await clock.settle();
    client.readOlder(coral);
    await clock.settle();
    const before = texts(coral);
    service.dropConnections();
    await clock.advance(500);
    expect(texts(coral)).toEqual(before);
    expect(state().faded.size).toBe(0);
  });

  it("does not ask again on its own for a page the service refused", async () => {
    const { service, client, clock, state } = await setup();
    service.refuseNext("notFound", "readMessages");
    client.show(DM);
    await clock.advance(60_000);
    expect(state().pageRefusals.get(DM)).toBe("notFound");
    expect(service.received("readMessages")).toHaveLength(1);
    client.readOlder(DM);
    await clock.settle();
    expect(state().histories.has(DM)).toBe(true);
  });

  it("marks read up to a message once, also while the service still counts unread messages", async () => {
    const { service, client, clock, state } = await setup();
    client.show(DM);
    await clock.settle();
    const [first] = shownHistory(state(), DM)?.messages ?? [];
    if (first === undefined) throw new Error("no message");
    client.markRead(DM, first.messageId);
    await clock.settle();
    service.emit({ type: "unreadChanged", channelId: DM, unread: 2, readUpTo: null });
    await clock.settle();
    client.markRead(DM, first.messageId);
    await clock.settle();
    expect(service.received("markRead")).toHaveLength(1);
  });

  it("marks read what the owner saw, one command at a time, and only the newest", async () => {
    const { service, client, clock, state } = await setup();
    client.show(DM);
    await clock.settle();
    const [a, b, c] = shownHistory(state(), DM)?.messages.map((m) => m.messageId) ?? [];
    if (a === undefined || b === undefined || c === undefined) throw new Error("three messages");
    client.markRead(DM, a);
    client.markRead(DM, b);
    client.markRead(DM, c);
    client.markRead(DM, c);
    await clock.settle();
    expect(service.received("markRead").map((m) => m.upTo)).toEqual([a, c]);
    expect(state().channels[0]).toMatchObject({ unread: 0, readUpTo: c });
    client.markRead(DM, b); // nothing is unread
    await clock.settle();
    expect(service.received("markRead")).toHaveLength(2);
  });
});

describe("lost events", () => {
  const ghost: Event = { type: "botActivityChanged", botId: "bot-ghost" as typeof BENTO, activity: "idle" };

  it("reads the newest page again when a piece of a message is missing", async () => {
    const { service, client, clock, state, texts } = await setup();
    client.show(DM);
    await clock.settle();
    const at = Timestamp("2026-12-21T10:00:00Z");
    const message = { messageId: MessageId("m-stream"), channelId: DM };
    service.emit({ type: "messageCreated", message: { ...message, author: { kind: "bot", botId: BENTO }, sentAt: at, text: "", attachments: [], state: "writing" } });
    service.lose({ type: "messageAppended", ...message, offset: 0, text: "Um " });
    service.emit({ type: "messageAppended", ...message, offset: 3, text: "dois" });
    await clock.settle();
    expect(texts()?.at(-1)).toBe("Um dois");
    expect(service.received("readMessages")).toHaveLength(2);
    expect(service.received("readState")).toHaveLength(1);
    service.emit({ type: "messageFinished", ...message, length: 7 });
    await clock.settle();
    expect(shownHistory(state(), DM)?.messages.at(-1)?.state).toBe("complete");
  });

  it("bounds the reads however many events name what it does not hold", async () => {
    const { service, clock, state } = await setup();
    for (let i = 0; i < 40; i++) {
      service.emit(ghost);
      await clock.settle();
    }
    expect(service.received("readState")).toHaveLength(1 + REREADS);
    expect(state().status).toBe("live");
    expect(state().owed.state).toBe(true);
    await clock.advance(REREAD_REFILL_MS);
    expect(service.received("readState")).toHaveLength(2 + REREADS);
    expect(state().owed.state).toBe(false);
  });
});

describe("publishing", () => {
  it("tells the screen once of events that arrive together, and at once of what the owner does", async () => {
    const { service, client, clock } = await setup();
    await clock.advance(1000);
    const heard = vi.fn();
    client.subscribe(heard);
    for (let i = 0; i < 100; i++) service.emit({ type: "botActivityChanged", botId: BENTO, activity: i % 2 ? "idle" : "working" });
    await clock.settle();
    expect(heard).not.toHaveBeenCalled();
    await clock.advance(50);
    expect(heard).toHaveBeenCalledTimes(1);
    client.postMessage(DM, "oi");
    expect(heard.mock.calls.length).toBeGreaterThan(1);
  });
});

describe("the mock service", () => {
  it("closes over a frame it cannot decode, and rejects what a service must", async () => {
    const service = new MockService(scenario("away"), { schedule: () => {} });
    const frames: { reply?: { type: string; reason?: string } }[] = [];
    let closed: string | null = null;
    const open = () => service.transport.connect({ frame: (text) => frames.push(JSON.parse(text) as (typeof frames)[number]), closed: (reason) => (closed = reason) }, new AbortController().signal);
    const connection = await open();
    let n = 0;
    const send = async (command: Command, id = `0123456789abcdef-${String(n++).padStart(6, "0")}`) => {
      connection.send(JSON.stringify(encodeCommandEnvelope({ commandId: CommandId(id), command })));
      await new Promise((resolve) => setTimeout(resolve));
      return frames.at(-1)?.reply;
    };
    expect(await send({ type: "readState" })).toEqual({ type: "commandRejected", reason: "helloFirst" });
    expect(await send({ type: "hello", contractVersion: 2 }, "short")).toEqual({ type: "commandRejected", reason: "invalid" });
    expect(await send({ type: "hello", contractVersion: 2 })).toMatchObject({ type: "welcome" });
    const approve = (token: string): Command => ({ type: "answerBotRequest", requestId: PENDING, reply: { answer: "approveOnce", approvalToken: ApprovalToken(token) } });
    expect(await send(approve("a-token-from-somewhere-else"))).toEqual({ type: "commandRejected", reason: "notShown" });
    expect(await send({ type: "answerBotRequest", requestId: PENDING, reply: { answer: "dismiss" } })).toEqual({ type: "commandRejected", reason: "notOffered" });
    service.resolve(PENDING, { by: "expired" });
    expect(await send({ type: "answerBotRequest", requestId: PENDING, reply: { answer: "deny" } })).toEqual({ type: "commandRejected", reason: "requestEnded" });
    connection.send("{");
    await new Promise((resolve) => setTimeout(resolve));
    expect(closed).toBe("undecodableFrame");
  });

  it("ends the open link when the device that made it leaves, and forgets every link when it starts again", async () => {
    const service = new MockService({ ...scenario("away"), devices: devicesOf("four", "cel") }, { schedule: () => {} });
    const heard: unknown[] = [];
    const greet = async () => {
      const connection = await service.transport.connect({ frame: (text) => heard.push(decodeServiceFrame(text)), closed: () => heard.push("closed") }, new AbortController().signal);
      const send = async (command: Command, n: number) => {
        connection.send(JSON.stringify(encodeCommandEnvelope({ commandId: CommandId(`0123456789abcdef-${String(n).padStart(6, "0")}`), command })));
        await new Promise((resolve) => setTimeout(resolve));
      };
      await send({ type: "hello", contractVersion: 5 }, heard.length);
      heard.length = 0;
      return send;
    };
    const send = await greet();
    const [pc, kitchen] = [ClientId("client-pc"), ClientId("client-kitchen")];
    service.linkElsewhere(pc);
    service.removeDevice(kitchen);
    await new Promise((resolve) => setTimeout(resolve));
    expect(heard, "another device takes no link with it").toMatchObject([{ event: { type: "devicesChanged" } }]);
    service.removeDevice(pc);
    await new Promise((resolve) => setTimeout(resolve));
    expect(heard.slice(1)).toMatchObject([{ event: { type: "devicesChanged" } }, { event: { type: "deviceLinkEnded", ending: { how: "cancelled" } } }]);

    await send({ type: "makeDeviceLink" }, 90);
    const { reply } = heard.at(-1) as { reply: { linkId: DeviceLinkId } };
    service.restart();
    await new Promise((resolve) => setTimeout(resolve));
    expect(heard.slice(-1), "it had no time to say how the link ended").toEqual(["closed"]);
    const again = await greet();
    await again({ type: "readState" }, 91);
    expect(heard.at(-1)).not.toHaveProperty("reply.openLinkId");
    await again({ type: "endDeviceLink", linkId: reply.linkId }, 92);
    expect(heard.at(-1)).toMatchObject({ reply: { type: "commandRejected", reason: "notFound" } });
  });
});

describe("the owner's devices", () => {
  const A = ClientId("client-a");
  const B = ClientId("client-b");
  const devices: readonly Device[] = [
    [THIS_CLIENT, "Este"],
    [A, "Celular antigo"],
    [B, "Tablet", A],
  ].map(([clientId, name, addedBy]) => ({
    clientId: clientId as ClientId,
    name: String(name),
    addedAt: Timestamp("2026-12-01T10:00:00Z"),
    lastSeenAt: Timestamp("2026-12-01T10:00:00Z"),
    way: "network",
    noticed: clientId !== B,
    ...(addedBy === undefined ? {} : { addedBy: addedBy as ClientId }),
  }));

  async function open({ version = 4, kept = [] }: { version?: 3 | 4; kept?: readonly RemovedDevice[] } = {}) {
    const clock = new Clock();
    const service = new MockService({ ...scenario("away"), devices }, { schedule: (run, ms) => void clock.setTimer(run, ms), now: () => new Date(Date.parse("2026-12-23T12:00:00Z") + clock.now()), version });
    const kinds: RemovedDevice[][] = [];
    const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 1 - Number.EPSILON, removed: { read: () => kept, write: (removed) => void kinds.push([...removed]) } });
    running.add(client);
    client.start();
    await clock.settle();
    const kindsSent = () => service.commands.map(({ command }) => command.type).filter((type) => /device/i.test(type));
    const code = () => (client.getState().link?.step === "open" ? "held" : JSON.stringify(client.getState(), (_, v: unknown) => (typeof v === "bigint" ? String(v) : v instanceof Map || v instanceof Set ? [...v] : v)).includes("LinkOf") ? "leaked" : "gone");
    return { clock, service, client, state: client.getState, kinds, sent: kindsSent, code };
  }

  it("are asked for nothing of a service older than them", async () => {
    const { client, state, sent } = await open({ version: 3 });
    client.removeDevice(A);
    client.noticeDevice(B);
    client.askForLink();
    client.endLink();
    expect([state().devices, state().link, sent()]).toEqual([null, null, []]);
  });

  it("are removed once, and what was noted is kept until the owner looked", async () => {
    const { client, state, sent, kinds, clock } = await open();
    client.removeDevice(A);
    client.removeDevice(A);
    expect(kinds).toEqual([[{ clientId: A, name: "Celular antigo", letIn: [B], looked: false }]]); // before the service hears of it
    await clock.settle();
    expect([sent(), state().devices?.map((d) => d.clientId), state().removals.size, state().removed.length]).toEqual([["removeDevice"], [THIS_CLIENT, B], 0, 1]);
    client.keepRest();
    const looked = [{ clientId: A, name: "Celular antigo", letIn: [B], looked: true }];
    expect([state().removed, kinds.at(-1)], "it goes on saying who let B in").toEqual([looked, looked]);
    client.removeDevice(B);
    await clock.settle();
    expect([state().removed, kinds.at(-1)]).toEqual([[], []]);
  });

  it("on their way out keep their note when the owner keeps who others let in", async () => {
    const { client, state, clock } = await open();
    client.removeDevice(A);
    client.keepRest();
    expect(state().removed).toMatchObject([{ clientId: A, letIn: [B], looked: false }]);
    await clock.settle();
    expect(state().removed).toMatchObject([{ clientId: A, letIn: [B], looked: false }]);
  });

  it("noted by another tab of the browser are noted here, and are not written back", () => {
    let kept: readonly RemovedDevice[] = [];
    let changed = () => {};
    const write = vi.fn<(removed: readonly RemovedDevice[]) => void>();
    const service = new MockService({ ...scenario("away"), devices }, { schedule: () => {} });
    const client = new FoldClient(service.transport, { removed: { read: () => kept, write, watch: (told) => void (changed = told) } });
    running.add(client);
    const heard = vi.fn();
    client.subscribe(heard);
    kept = [{ clientId: ClientId("client-gone"), name: "Computador", letIn: [B], looked: true }];
    changed();
    expect([client.getState().removed, heard.mock.calls.length, write.mock.calls.length]).toEqual([kept, 1, 0]);
  });

  it("noted before the page was loaded again are still to look at", async () => {
    const gone = { clientId: ClientId("client-gone"), name: "Computador", letIn: [B], looked: false };
    const { state } = await open({ kept: [gone] });
    expect(state().removed).toEqual([gone]);
    expect((await open({ kept: [{ ...gone, clientId: A }] })).state().removed).toEqual([]);
  });

  it("are not removed without a connection, and not later either", async () => {
    const { client, state, service, sent, clock } = await open();
    service.refuseConnections(true);
    service.dropConnections();
    client.removeDevice(A);
    expect(state().removals.get(A)).toEqual({ status: "failed", refusal: "noAnswer" });
    service.refuseConnections(false);
    await clock.advance(RECONNECT_MAX_MS);
    expect([state().status, sent(), state().devices?.length]).toEqual(["live", [], 3]);
    client.forgetRemoval(A);
    expect(state().removals.size).toBe(0);
  });

  it("whose removal got no answer are told by the next list", async () => {
    const { client, state, service, sent, clock } = await open();
    service.goSilent(true);
    client.removeDevice(A);
    await clock.settle();
    service.goSilent(false);
    service.dropConnections();
    expect(state().removals.get(A)).toEqual({ status: "unsure" });
    await clock.advance(RECONNECT_FIRST_MS);
    expect([state().removals.get(A), sent()]).toEqual([{ status: "failed", refusal: "noAnswer" }, []]);
  });

  it("are shut out by their own removal", async () => {
    const { client, state, clock } = await open();
    client.removeDevice(THIS_CLIENT);
    await clock.settle();
    expect(state()).toMatchObject({ entry: { step: "refused", why: "deviceRemoved" }, devices: null });
  });

  it("are noticed once", async () => {
    const { client, state, sent, clock } = await open();
    client.noticeDevice(B);
    client.noticeDevice(B);
    client.noticeDevice(A);
    await clock.settle();
    expect([sent(), newcomers(state())]).toEqual([["noticeDevice"], []]);
  });

  describe("come in by a link", () => {
    it("made once, open until its time is over, and used by one", async () => {
      const { client, state, sent, service, clock, code } = await open();
      client.askForLink();
      client.askForLink();
      await clock.settle();
      client.askForLink();
      expect([sent(), state().link, code()]).toEqual([["makeDeviceLink"], expect.objectContaining({ step: "open", endsAt: clock.now() + LINK_LASTS_MS }), "held"]);
      const id = service.letIn("Celular novo");
      await clock.advance(100);
      expect([state().link, code(), newcomers(state()).map((d) => d.clientId)]).toMatchObject([{ step: "ended", ending: { how: "used", clientId: id, again: false } }, "gone", [B, id]]);
    });

    it("whose code is gone at its time, whether or not the service says so", async () => {
      const { client, state, service, clock, code } = await open();
      client.askForLink();
      await clock.settle();
      service.goSilent(true);
      await clock.advance(LINK_LASTS_MS);
      expect(code()).toBe("gone");
      expect(state().link).toMatchObject({ step: "ended" });
    });

    it("whose code is gone when the owner ends it, and when the client stops", async () => {
      const { client, state, sent, clock, code } = await open();
      client.askForLink();
      await clock.settle();
      client.leaveLink(); // they come back to it
      expect(code()).toBe("held");
      client.endLink();
      client.endLink();
      expect(code()).toBe("held");
      await clock.advance(100);
      expect([sent(), state().link, code()]).toMatchObject([["makeDeviceLink", "endDeviceLink"], { step: "ended", ending: { how: "cancelledHere" } }, "gone"]);
      client.leaveLink();
      client.askForLink();
      await clock.settle();
      client.stop();
      expect([state().link, code()]).toEqual([null, "gone"]);
    });

    it("that is not cancelled without a connection, and not later either", async () => {
      const { client, state, service, sent, clock } = await open();
      client.askForLink();
      await clock.settle();
      service.refuseConnections(true);
      service.dropConnections();
      client.endLink();
      expect(state().link).toMatchObject({ step: "open", cancel: "noAnswer" });
      service.refuseConnections(false);
      await clock.advance(RECONNECT_MAX_MS);
      expect([state().status, sent(), state().link]).toMatchObject(["live", ["makeDeviceLink"], { step: "open", cancel: "noAnswer" }]);
      client.leaveLink();
      expect(state().link, "it is over for who comes back to it").toMatchObject({ step: "open", cancel: null });
    });

    it("that a service busy to the end does not cancel stands, and its time runs on", async () => {
      const { client, state, service, sent, clock } = await open();
      client.askForLink();
      await clock.settle();
      for (let i = 0; i < BUSY_TRIES; i++) service.refuseNext("busy", "endDeviceLink");
      client.endLink();
      await clock.advance(60_000);
      expect([sent().filter((type) => type === "endDeviceLink").length, state().link]).toMatchObject([BUSY_TRIES, { step: "open", cancel: "busy" }]);
      await clock.advance(LINK_LASTS_MS);
      expect(state().link).toMatchObject({ step: "ended" });
    });

    it("that is ended when it comes to an owner who left", async () => {
      const { client, state, sent, clock } = await open();
      client.askForLink();
      client.leaveLink();
      await clock.settle();
      expect([sent(), state().link]).toEqual([["makeDeviceLink", "endDeviceLink"], null]);
    });

    it("asked again while the service is busy, and only while the owner waits", async () => {
      const { client, state, sent, service, clock } = await open();
      service.refuseNext("busy", "makeDeviceLink");
      client.askForLink();
      await clock.advance(1000);
      expect([sent(), state().link?.step]).toEqual([["makeDeviceLink", "makeDeviceLink"], "open"]);
      service.letIn("Outro");
      service.refuseNext("busy", "makeDeviceLink");
      await clock.advance(100);
      client.askForLink();
      client.leaveLink();
      await clock.advance(10_000);
      expect([sent().length, state().link, state().pending.size]).toEqual([3, null, 0]);
    });

    it("that the service or the network does not give", async () => {
      const { client, state, service, clock } = await open();
      service.refuseNext("tooManyDevices", "makeDeviceLink");
      client.askForLink();
      await clock.settle();
      expect(state().link).toEqual({ step: "failed", refusal: "tooManyDevices" });
      service.refuseConnections(true);
      service.dropConnections();
      client.askForLink();
      expect(state().link).toEqual({ step: "failed", refusal: "noAnswer" });
    });
  });
});
