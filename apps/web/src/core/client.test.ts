import {
  BotId,
  CommandId,
  MessageId,
  TaskId,
  Timestamp,
  decodeEventEnvelope,
  type EventEnvelope,
  type MessageAdded,
} from "@foldbots/client-contract";
import { describe, expect, it, vi } from "vitest";
import { BENTO, CORAL, PENDING, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, OWNER } from "../../mock/service.ts";
import { FoldClient, RESYNCS_PER_CONNECTION } from "./client.ts";
import type { Snapshot } from "./gaps.ts";
import { pendingAuthorizations, type ClientState } from "./state.ts";
import type { Connection, Transport, TransportHandlers } from "./transport.ts";

const ids = () => {
  let n = 0;
  return () => CommandId(`command-${++n}`);
};

/** Timers that run only when the test says so. */
const manualTimers = () => {
  const pending: (() => void)[] = [];
  const delays: number[] = [];
  return {
    setTimer: (run: () => void, ms: number) => {
      pending.push(run);
      delays.push(ms);
      return () => pending.splice(pending.indexOf(run), 1);
    },
    runAll: () => pending.splice(0).forEach((run) => run()),
    delays,
    get waiting() {
      return pending.length;
    },
  };
};

const live = (client: FoldClient) => vi.waitFor(() => expect(client.getState().status).toBe("live"));
const texts = (state: ClientState, channel = channelOf(BENTO)) => (state.messages.get(channel) ?? []).map((m) => m.message.text);

const added = (seq: bigint, id: string, text: string): EventEnvelope => ({
  seq,
  at: Timestamp("2026-12-21T10:00:00Z"),
  event: {
    type: "messageAdded",
    messageId: MessageId(id),
    channelId: channelOf(BENTO),
    author: { kind: "bot", botId: BENTO },
    text,
    attachments: [],
    editedAt: null,
    reactions: {},
  } satisfies MessageAdded,
});

function setup(name: "away" | "ordinary" = "away") {
  const service = new MockService(scenario(name), { schedule: () => {} });
  const timers = manualTimers();
  const client = new FoldClient(service.transport, { newCommandId: ids(), setTimer: timers.setTimer, random: () => 0.5 });
  client.start();
  return { service, client, timers };
}

describe("reconnect", () => {
  it("re-reads the state after a drop, then follows the stream", async () => {
    const { service, client, timers } = setup();
    await live(client);
    service.dropConnections();
    expect(client.getState().status).toBe("offline");

    // While the client is away, the service moves on. The client never sees this event.
    service.emit(added(0n, "message-missed", "Mensagem perdida durante a queda").event);
    expect(texts(client.getState())).not.toContain("Mensagem perdida durante a queda");

    timers.runAll();
    await live(client);
    expect(texts(client.getState())).toContain("Mensagem perdida durante a queda");

    service.emit(added(0n, "message-after", "Depois da volta").event);
    await vi.waitFor(() => expect(texts(client.getState()).at(-1)).toBe("Depois da volta"));
    expect(client.getState().seq).toBe(service.seq);
  });

  it("holds events that arrive during the state read and applies only those newer than it", async () => {
    let handlers: TransportHandlers | undefined;
    let answerRead: ((s: Snapshot) => void) | undefined;
    const transport: Transport = {
      connect: (h) => {
        handlers = h;
        const connection: Connection = {
          readState: () => new Promise((resolve) => (answerRead = resolve)),
          send: () => Promise.resolve({ accepted: true }),
          close: () => {},
        };
        return Promise.resolve(connection);
      },
    };
    const client = new FoldClient(transport);
    client.start();
    await vi.waitFor(() => expect(answerRead).toBeDefined());

    handlers?.event(added(104n, "message-old", "já está na leitura"));
    handlers?.event(added(106n, "message-new", "chegou durante a leitura"));
    const seed = scenario("away");
    answerRead?.({ ...seed, owner: OWNER, seq: 105n, messages: [] });

    await live(client);
    expect(texts(client.getState())).toEqual(["chegou durante a leitura"]);
    expect(client.getState().seq).toBe(106n);
  });

  it("keeps retrying while the service refuses, and keeps the same waiting commands", async () => {
    const { service, client, timers } = setup();
    await live(client);
    service.refuseConnections(true);
    service.dropConnections();
    const commandId = client.postMessage(channelOf(CORAL), "Oi, Coral");
    timers.runAll();
    await vi.waitFor(() => expect(client.getState().status).toBe("offline"));
    expect(service.receivedCount(commandId)).toBe(0);

    service.refuseConnections(false);
    timers.runAll();
    await live(client);
    await vi.waitFor(() => expect(client.getState().outgoing).toEqual([]));
    expect(service.appliedCount(commandId)).toBe(1);
    expect(texts(client.getState(), channelOf(CORAL))).toContain("Oi, Coral");
  });
});

describe("commands", () => {
  it("sends a command again with the same id after a lost acknowledgement, and the service applies it once", async () => {
    const { service, client, timers } = setup();
    await live(client);
    service.loseNextAck();
    const commandId = client.postMessage(channelOf(BENTO), "Pode enviar");
    await vi.waitFor(() => expect(client.getState().status).toBe("offline"));
    expect(service.appliedCount(commandId)).toBe(1);
    expect(client.getState().outgoing).toHaveLength(1);

    timers.runAll();
    await live(client);
    await vi.waitFor(() => expect(client.getState().outgoing).toEqual([]));
    expect(service.receivedCount(commandId)).toBe(2);
    expect(service.appliedCount(commandId)).toBe(1);
    expect(texts(client.getState()).filter((t) => t === "Pode enviar")).toHaveLength(1);
  });

  it("answers an authorization once, however many times the owner taps", async () => {
    const { service, client } = setup();
    await live(client);
    const first = client.answer(PENDING, "approve");
    const second = client.answer(PENDING, "approve");
    const third = client.answer(PENDING, "deny");
    expect(second).toBe(first);
    expect(third).toBe(first);
    // The service still holds it as pending: the answer shows as sending, the request stays counted.
    expect(pendingAuthorizations(client.getState())).toHaveLength(1);
    expect(client.getState().answers.get(PENDING)?.status).toBe("sending");
    await vi.waitFor(() => expect(client.getState().answers.get(PENDING)?.status).toBe("accepted"));
    expect(client.getState().answers.get(PENDING)?.decision).toBe("approve");
    expect(service.receivedCount(first)).toBe(1);
  });

  it("forgets an accepted answer once a state read shows the authorization resolved", async () => {
    const { service, client, timers } = setup();
    await live(client);
    client.answer(PENDING, "deny");
    await vi.waitFor(() => expect(client.getState().answers.get(PENDING)?.status).toBe("accepted"));
    service.dropConnections();
    timers.runAll();
    await live(client);
    expect(client.getState().answers.size).toBe(0);
    expect(client.getState().authorizations).toEqual([]);
  });

  it("takes a refused command out of the outbox, shows it failed, and stays connected", async () => {
    const { service, client, timers } = setup();
    await live(client);
    service.refuseNext("invalid");
    const commandId = client.postMessage(channelOf(CORAL), "Texto que o serviço recusa");
    await vi.waitFor(() => expect(client.getState().outgoing).toEqual([expect.objectContaining({ commandId, status: "failed", refusal: "invalid" })]));
    expect(client.getState().status).toBe("live");
    expect(timers.waiting).toBe(0);

    // A later reconnect does not send it again.
    service.dropConnections();
    timers.runAll();
    await live(client);
    expect(service.receivedCount(commandId)).toBe(1);
    expect(service.appliedCount(commandId)).toBe(0);
    // Not retryable: retry does nothing. Dismiss drops it.
    client.retry(commandId);
    expect(client.getState().outgoing).toHaveLength(1);
    client.dismiss(commandId);
    expect(client.getState().outgoing).toEqual([]);
  });

  it("tries a busy refusal again as a new command", async () => {
    const { service, client } = setup();
    await live(client);
    service.refuseNext("busy");
    const first = client.answer(PENDING, "approve");
    await vi.waitFor(() => expect(client.getState().answers.get(PENDING)).toMatchObject({ status: "failed", refusal: "busy" }));
    client.retry(first);
    const answer = client.getState().answers.get(PENDING);
    expect(answer?.commandId).not.toBe(first);
    await vi.waitFor(() => expect(client.getState().answers.get(PENDING)?.status).toBe("accepted"));
    expect(service.appliedCount(first)).toBe(0);
    expect(answer && service.appliedCount(answer.commandId)).toBe(1);
  });

  it("removes a request the service refuses to answer because it is already resolved", async () => {
    const { service, client } = setup();
    await live(client);
    service.refuseNext("alreadyResolved");
    client.answer(PENDING, "approve");
    await vi.waitFor(() => expect(client.getState().authorizations).toEqual([]));
    expect(client.getState().answers.size).toBe(0);
  });
});

describe("reconnect delays", () => {
  it("waits between half and all of each delay", async () => {
    const values = [0, 0.999];
    const service = new MockService(scenario("away"), { schedule: () => {} });
    const timers = manualTimers();
    const client = new FoldClient(service.transport, { setTimer: timers.setTimer, retryDelays: [1000], random: () => values.shift() ?? 0 });
    client.start();
    await live(client);
    service.refuseConnections(true);
    service.dropConnections();
    timers.runAll();
    await vi.waitFor(() => expect(timers.delays).toHaveLength(2));
    expect(timers.delays[0]).toBe(500);
    expect(timers.delays[1]).toBeCloseTo(999.5);
    client.stop();
  });
});

describe("events", () => {
  it("ignores a repeated event and a late one", async () => {
    const { service, client } = setup();
    await live(client);
    const base = service.seq;
    service.deliver(added(base + 10n, "message-a", "primeira"));
    service.deliver(added(base + 10n, "message-a", "primeira"));
    service.deliver(added(base + 8n, "message-late", "atrasada"));
    service.deliver({ seq: base + 12n, at: Timestamp("2026-12-21T10:00:01Z"), event: { type: "messageDelta", messageId: MessageId("message-a"), delta: " e mais" } });
    service.deliver({ seq: base + 12n, at: Timestamp("2026-12-21T10:00:01Z"), event: { type: "messageDelta", messageId: MessageId("message-a"), delta: " e mais" } });
    await vi.waitFor(() => expect(client.getState().seq).toBe(base + 12n));
    const shown = texts(client.getState());
    expect(shown.filter((t) => t.startsWith("primeira"))).toEqual(["primeira e mais"]);
    expect(shown).not.toContain("atrasada");
  });

  it("applies a message once when it arrives again under a newer seq", async () => {
    const { service, client } = setup();
    await live(client);
    const base = service.seq;
    service.deliver(added(base + 2n, "message-twice", "uma vez"));
    service.deliver(added(base + 4n, "message-twice", "uma vez"));
    await vi.waitFor(() => expect(client.getState().seq).toBe(base + 4n));
    expect(texts(client.getState()).filter((t) => t === "uma vez")).toHaveLength(1);
  });

  it("holds a pending authorization once when it arrives again under a newer seq", async () => {
    const { service, client } = setup();
    await live(client);
    const base = service.seq;
    const pending = (seq: bigint): EventEnvelope => ({
      seq,
      at: Timestamp("2026-12-21T10:00:00Z"),
      event: { type: "authorizationPending", authorizationId: PENDING, taskId: TaskId("task-heic"), botId: BENTO, summary: "Posso enviar a correção de HEIC?" },
    });
    service.deliver(pending(base + 2n));
    service.deliver(pending(base + 4n));
    await vi.waitFor(() => expect(client.getState().seq).toBe(base + 4n));
    expect(pendingAuthorizations(client.getState())).toHaveLength(1);
  });

  it("orders a state read's messages by seq, never by time", async () => {
    const seed = scenario("away");
    const late = { ...added(3n, "message-later-seq", "segunda"), at: Timestamp("2026-12-21T09:00:00Z") };
    const early = { ...added(2n, "message-earlier-seq", "primeira"), at: Timestamp("2026-12-21T11:00:00Z") };
    const snapshot: Snapshot = {
      ...seed,
      owner: OWNER,
      messages: [late, early].map(({ seq, at, event }) => ({ seq, at, message: event as MessageAdded })),
    };
    const transport: Transport = {
      connect: () => Promise.resolve({ readState: () => Promise.resolve(snapshot), send: () => Promise.resolve({ accepted: true }), close: () => {} }),
    };
    const client = new FoldClient(transport);
    client.start();
    await live(client);
    expect(texts(client.getState())).toEqual(["primeira", "segunda"]);
    client.stop();
  });

  it("reads the state again when an event refers to a message it never saw", async () => {
    const { service, client } = setup();
    await live(client);
    const reads = service.reads;
    // The event that adds the message is lost on the way; its delta arrives.
    const lost = service.lose(added(0n, "message-lost", "Começo").event);
    service.emit({ type: "messageDelta", messageId: (lost.event as MessageAdded).messageId, delta: " e fim" });
    await vi.waitFor(() => expect(texts(client.getState())).toContain("Começo e fim"));
    expect(service.reads).toBe(reads + 1);
    expect(client.getState().status).toBe("live");
    expect(client.getState().seq).toBe(service.seq);
  });

  it("reads the state again when a message arrives in a channel it does not hold", async () => {
    const { service, client } = setup();
    await live(client);
    const reads = service.reads;
    service.deliver({ ...added(service.seq + 2n, "message-elsewhere", "noutro canal"), event: { ...added(0n, "message-elsewhere", "noutro canal").event, channelId: channelOf(BotId("bot-new")) } as MessageAdded });
    await vi.waitFor(() => expect(service.reads).toBe(reads + 1));
  });

  it("bounds the state reads of a service that keeps sending what the state cannot hold", async () => {
    let reads = 0;
    let handlers: TransportHandlers | undefined;
    const seed = scenario("away");
    const timers = manualTimers();
    const ghost = (seq: bigint): EventEnvelope => ({ seq, at: Timestamp("2026-12-21T10:00:00Z"), event: { type: "messageDelta", messageId: MessageId("message-ghost"), delta: "?" } });
    const transport: Transport = {
      connect: (h) => {
        handlers = h;
        return Promise.resolve({
          readState: () => {
            reads++;
            const seq = BigInt(200 + reads * 10);
            // Right after each read, the broken service sends a delta for a message it never added.
            queueMicrotask(() => queueMicrotask(() => handlers?.event(ghost(seq + 1n))));
            return Promise.resolve({ ...seed, owner: OWNER, seq });
          },
          send: () => Promise.resolve({ accepted: true }),
          close: () => {},
        });
      },
    };
    const client = new FoldClient(transport, { setTimer: timers.setTimer, random: () => 0.5 });
    client.start();
    await vi.waitFor(() => expect(client.getState().status).toBe("offline"));
    expect(reads).toBe(1 + RESYNCS_PER_CONNECTION);
    expect(timers.waiting).toBe(1);

    timers.runAll();
    await vi.waitFor(() => expect(reads).toBe(2 * (1 + RESYNCS_PER_CONNECTION)));
    await vi.waitFor(() => expect(client.getState().status).toBe("offline"));
    // The backoff does not reset for a service that broke the last connection this way.
    expect(timers.delays).toEqual([375, 750]);
    client.stop();
  });

  it("streams a reply into one message, piece by piece", async () => {
    const service = new MockService(scenario("away"), { schedule: (run) => queueMicrotask(run) });
    const client = new FoldClient(service.transport, { newCommandId: ids() });
    client.start();
    await live(client);
    client.postMessage(channelOf(CORAL), "Quais rótulos?");
    await vi.waitFor(() =>
      expect(texts(client.getState(), channelOf(CORAL)).at(-1)).toBe(
        "Combinado. Vou usar os rótulos bug, triagem e android nas próximas issues.",
      ),
    );
    expect(texts(client.getState(), channelOf(CORAL)).slice(-2, -1)).toEqual(["Quais rótulos?"]);
    client.stop();
  });

  it("keeps the stream position on an event kind it does not know", async () => {
    const { service, client } = setup();
    await live(client);
    const unknown = decodeEventEnvelope(JSON.stringify({ seq: String(service.seq + 5n), at: "2026-12-21T10:00:00Z", event: { type: "botWaved", botId: "bot-bento" } }));
    service.deliver(unknown);
    await vi.waitFor(() => expect(client.getState().seq).toBe(service.seq + 5n));
  });
});
