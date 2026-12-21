import {
  CommandId,
  MessageId,
  Timestamp,
  decodeEventEnvelope,
  type EventEnvelope,
  type MessageAdded,
} from "@foldbots/client-contract";
import { describe, expect, it, vi } from "vitest";
import { BENTO, CORAL, PENDING, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService } from "../../mock/service.ts";
import { FoldClient } from "./client.ts";
import type { Snapshot } from "./gaps.ts";
import { waitingAuthorizations, type ClientState } from "./state.ts";
import type { Connection, Transport, TransportHandlers } from "./transport.ts";

const ids = () => {
  let n = 0;
  return () => CommandId(`command-${++n}`);
};

/** Timers that run only when the test says so. */
const manualTimers = () => {
  const pending: (() => void)[] = [];
  return {
    setTimer: (run: () => void) => {
      pending.push(run);
      return () => pending.splice(pending.indexOf(run), 1);
    },
    runAll: () => pending.splice(0).forEach((run) => run()),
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
  const client = new FoldClient(service.transport, { newCommandId: ids(), setTimer: timers.setTimer });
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
          send: async () => {},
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
    answerRead?.({ ...seed, seq: 105n, messages: [] });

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
    expect(waitingAuthorizations(client.getState())).toEqual([]);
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
    const unknown = decodeEventEnvelope({ seq: String(service.seq + 5n), at: "2026-12-21T10:00:00Z", event: { type: "botWaved", botId: "bot-bento" } });
    service.deliver(unknown);
    await vi.waitFor(() => expect(client.getState().seq).toBe(service.seq + 5n));
  });
});
