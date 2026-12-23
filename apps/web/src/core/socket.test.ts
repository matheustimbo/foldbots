// @vitest-environment node
// The real client over real sockets, on 127.0.0.1: the recorded sequences played by a server, then
// the mock service behind a server that misbehaves on purpose.
import { CommandId, FRAME_BYTES_MAX, GIVE_UP_AFTER_MS, decodeCommandEnvelope, type CommandEnvelope } from "@foldbots/client-contract";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { BENTO, PENDING, channelOf, scenario } from "../../mock/scenario.ts";
import { noteLink, noteMade, recorded, sequences } from "../../mock/sequences.ts";
import { MockService } from "../../mock/service.ts";
import { serveSilence, serveSockets, type ConnectionHandlers, type ServerConnection, type SocketServer } from "../../mock/socket-server.mjs";
import { freshFolderName } from "./bots.ts";
import { BUSY_FIRST_MS, CONNECT_TIMEOUT_MS, FoldClient, RECONNECT_FIRST_MS, REPLY_TIMEOUT_MS } from "./client.ts";
import { shownHistory } from "./model.ts";
import type { HeldNotice } from "./notices.ts";
import { webSocketTransport } from "./socket.ts";
import type { Connection, Transport } from "./transport.ts";

const DM = channelOf(BENTO);
const KEY = "k".repeat(22);
/** The client's waits run this much faster. Its timeouts keep their length: a slow machine is not a lost connection. */
const SPEED = 50;
const POLICY = 1008;

const open: { stop(): unknown }[] = [];
afterEach(async () => {
  for (const each of open.splice(0).reverse()) await each.stop();
});

async function serve(onConnection: (connection: ServerConnection) => ConnectionHandlers): Promise<SocketServer> {
  const server = await serveSockets(onConnection);
  open.push({ stop: () => server.close() });
  return server;
}

const patient = new Set([CONNECT_TIMEOUT_MS, REPLY_TIMEOUT_MS, GIVE_UP_AFTER_MS]);
const hurried = (run: () => void, ms: number) => {
  const timer = setTimeout(run, patient.has(ms) ? ms : ms / SPEED);
  return () => clearTimeout(timer);
};

function start(address: string, setTimer = hurried) {
  let frames = 0;
  const socket = webSocketTransport(address, KEY);
  const counted: Transport = {
    connect: (handlers, signal) =>
      socket.connect(
        {
          ...handlers,
          frame: (text) => {
            handlers.frame(text);
            frames++;
          },
        },
        signal,
      ),
  };
  const client = new FoldClient(counted, { setTimer });
  open.push(client);
  client.start();
  return { client, frames: () => frames };
}

const until = <T>(check: () => T) => vi.waitFor(check, { timeout: 4000, interval: 5 });

describe("the recorded sequences over a socket", () => {
  /**
   * Commands of the sequences this client cannot make: it checks them itself before sending. It removes no device that already
   * left. No page of it removes a bot, changes one, or shows the bots removed before those of the state. It asks for nothing of an
   * update that the state already says no to: a look within a minute, an offer that is gone, a notice of its own.
   */
  const neverMade = new Set([
    "answer-1 approve_with_token",
    "answer-3 approve_with_token",
    "unknown-1 lost_piece",
    "remove-2 device_chain",
    "remove-1 bot_removed_while_read",
    "removed-1 bot_removed_while_read",
    "edit-1 notice_seen_late",
    "removed-1 notices_of_removed_bots",
    "look-2 update_changes_while_away",
    "look-1 update_at_the_computer",
    "start-1 update_at_the_computer",
    "leave-2 update_fails_and_nothing_changed",
    "leave-3 update_fails_and_nothing_changed",
    "leave-4 update_fails_and_nothing_changed",
    "start-1 update_goes_back",
    "leave-1 update_offer_gone",
    "look-1 update_two_devices",
    "dismiss-2 update_two_devices",
    "dismiss-3 update_two_devices",
  ]);

  it.each(Object.entries(sequences))("%s: the client sends each command of it, and ends in its recorded state", async (path, { steps, expected }) => {
    const name = path.split("/").at(-1)?.replace(".json", "") ?? "";
    const connections: ServerConnection[] = [];
    const arrived: CommandEnvelope[] = [];
    /** A sequence about something else leaves out the reads this client also makes. They get no answer. */
    const planned = new Set(steps.flatMap(({ step, envelope }) => (step === "send" ? [decodeCommandEnvelope(JSON.stringify(envelope)).command.type] : [])));
    const server = await serve((connection) => {
      connections.push(connection);
      return {
        text: (text) => {
          const envelope = decodeCommandEnvelope(text);
          if (planned.has(envelope.command.type)) arrived.push(envelope);
        },
      };
    });
    // Time passes only where the sequence says so, and for the client to connect again.
    const clock = new Clock();
    const { client, frames } = start(server.address, clock.setTimer);
    const liveness = { pings: 0, givenUp: 0 };
    /** The client's own id for each id of the sequence. Null for a command it cannot make. */
    const ids = new Map<string, CommandId | null>();
    let connected = 0;
    let taken = 0;
    let told = 0;
    const links: Record<string, string> = {};
    const made: Record<string, string> = {};

    for (const { step, envelope, ms = 0 } of steps) {
      if (step === "holds") continue; // for the contract's own replay
      if (step === "silence") {
        const { status } = client.getState();
        await clock.advance(ms);
        if (status === "live" && client.getState().status === "offline") liveness.givenUp++;
      } else if (step === "connect") {
        if (connected > 0) {
          await until(() => expect(client.getState().status).toBe("offline"));
          // Each connection that broke soon doubles the wait before the next.
          await clock.advance(RECONNECT_FIRST_MS * 2 ** (connected - 1));
        }
        connected++;
        await until(() => expect(connections).toHaveLength(connected));
      } else if (step === "disconnect") connections.at(-1)?.drop();
      else if (step === "send") {
        const { commandId, command } = decodeCommandEnvelope(JSON.stringify(envelope));
        if (neverMade.has(`${commandId.split("-", 2).join("-")} ${name}`)) {
          ids.set(commandId, null);
          continue;
        }
        const resent = ids.get(commandId);
        if (resent === undefined) act(client, command);
        else await clock.advance(BUSY_FIRST_MS); // the wait after a busy answer
        await until(() => expect(arrived.length).toBeGreaterThan(taken));
        const made = arrived[taken++];
        // The client names the folder of a new bot itself, after what it does.
        expect(made?.command).toEqual(command.type === "makeBot" ? { ...command, folder: { kind: "fresh", name: freshFolderName(command.job) } } : command);
        if (command.type === "ping") liveness.pings++;
        if (resent !== undefined) expect(made?.commandId).toBe(resent);
        ids.set(commandId, made?.commandId ?? null);
      } else {
        const frame = envelope as { commandId?: string; reply?: { type: string } };
        const id = frame.commandId === undefined ? undefined : ids.get(frame.commandId);
        if (id === null) continue;
        // The recorded client asks for older pages of a history whose page said there are none.
        // This one believes the page, so here the page says there are.
        const reply = frame.reply?.type === "messagesRead" ? { ...frame.reply, hasOlder: true } : frame.reply;
        connections.at(-1)?.send(JSON.stringify(id === undefined ? frame : { ...frame, commandId: id, reply }));
        told++;
        await until(() => expect(frames()).toBe(told));
      }
      noteLink(links, client.getState());
      noteMade(made, client.getState());
    }
    // What the server saw is checked above; what the client ignored shows in its state.
    const { commands, ignored } = expected;
    const theirs: Record<string, string | undefined> = Object.fromEntries([...ids].flatMap(([id, own]) => (own !== null && own in made ? [[id, made[own]]] : [])));
    const ended = recorded(client.getState());
    // The page of older removed bots, which this client does not ask for, goes before the ones it holds.
    const wholeList = { removedBots: expected.removedBots };
    const readOlder = [...ids].some(([id, own]) => own === null && id.startsWith("removed-"));
    if (readOlder) expect((expected.removedBots as unknown[]).slice(-(ended.removedBots?.length ?? 0))).toEqual(ended.removedBots);
    expect({ ...ended, liveness, commands, ignored, links, made: theirs, ...(readOlder ? wholeList : {}) }).toEqual(expected);
  });

  /** What the owner or the screen does for the client to make `command`. Hello, the state and what is already shown need nothing. */
  function act(client: FoldClient, command: CommandEnvelope["command"]) {
    switch (command.type) {
      case "readMessages":
        if (command.before === undefined) client.show(command.channelId);
        else client.readOlder(command.channelId);
        return;
      case "readRequest":
        client.showRequest(command.requestId);
        return;
      case "answerBotRequest":
        if (command.reply.answer === "approveOnce") client.answer(command.requestId, { answer: "approveOnce" });
        return;
      case "markRead":
        client.markRead(command.channelId, command.upTo);
        return;
      case "dismissAway":
        client.dismissAway();
        return;
      case "removeDevice":
        client.removeDevice(command.clientId);
        return;
      case "noticeDevice":
        client.noticeDevice(command.clientId);
        return;
      case "makeDeviceLink":
        client.askForLink();
        return;
      case "endDeviceLink":
        client.endLink();
        return;
      case "postMessage":
        client.postMessage(command.channelId, command.text);
        return;
      case "makeBot": {
        const { name, job, look, acts, publishes, strength } = command;
        client.openDraft();
        client.changeDraft((draft) => ({ ...draft, name, job, look, acts, publishes, strength }));
        client.makeBot(null);
        return;
      }
      case "noticeBots":
        client.noticeBots(command.notices.map(({ botId, noticeId }) => ({ bot: { botId }, notice: { noticeId } }) as unknown as HeldNotice));
        return;
      case "readFolderNotices":
        client.showNotices(command.botId);
        return;
      case "lookForUpdate":
        client.lookForUpdate();
        return;
      case "startUpdate":
        client.startUpdate(command.offerId);
        return;
      case "leaveUpdate":
        client.leaveUpdate(command.runId);
        return;
      case "dismissUpdateNotice":
        client.dismissUpdateNotice(command.noticeId);
        return;
      default:
    }
  }
});

describe("a service that misbehaves", () => {
  /**
   * The mock service behind a server. `say` sends each of its frames, counted per connection, and
   * may send it otherwise. `hear` may keep a frame of the client from the service.
   */
  async function setup({
    say = (connection, text) => connection.send(text),
    hear = () => true,
  }: { say?: (connection: ServerConnection, text: string, n: number, connected: number) => void; hear?: (connection: ServerConnection, text: string) => boolean } = {}) {
    const service = new MockService(scenario("away"), { schedule: () => {} });
    const connections: ServerConnection[] = [];
    const heard: string[] = [];
    const server = await serve((connection) => {
      connections.push(connection);
      const connected = connections.length;
      let n = 0;
      const inner: Promise<Connection> = service.transport.connect(
        {
          frame: (text) => say(connection, text, ++n, connected),
          closed: (reason) => connection.close(POLICY, reason),
        },
        new AbortController().signal,
      );
      return {
        text: (text) => {
          heard.push(text);
          if (hear(connection, text)) void inner.then((c) => c.send(text));
        },
        closed: () => void inner.then((c) => c.close()),
      };
    });
    const { client } = start(server.address);
    client.show(DM);
    const texts = () => shownHistory(client.getState(), DM)?.messages.map((m) => m.text);
    const converged = () =>
      until(() => {
        expect(client.getState().status).toBe("live");
        expect(client.getState().owed).toMatchObject({ state: false, pages: new Set() });
        expect(texts()).toEqual(service.texts(DM));
      });
    return { service, client, connections, heard, texts, converged };
  }
  /** Writes a message in pieces, with nothing between them but the wire. */
  function write(service: MockService, pieces: readonly string[]) {
    const { messageId } = service.post(DM, { kind: "bot", botId: BENTO }, "", { state: "writing" });
    let offset = 0;
    for (const text of pieces) {
      service.emit({ type: "messageAppended", messageId, channelId: DM, offset, text });
      offset += text.length;
    }
    service.emit({ type: "messageFinished", messageId, channelId: DM, length: offset });
  }
  const isEvent = (text: string) => "seq" in (JSON.parse(text) as object);
  const PIECES = Array.from({ length: 12 }, (_, i) => `pedaço ${i} `);

  it("control: a good one carries a conversation and an approval", async () => {
    const { service, client, connections, converged } = await setup();
    await converged();
    write(service, PIECES);
    const [commandId] = client.postMessage(DM, "Olá, 👩\u200D💻");
    client.showRequest(PENDING);
    await until(() => expect(client.answer(PENDING, { answer: "approveOnce" })).toBe(true));
    await until(() => expect(client.getState().requests).toEqual([]));
    await converged();
    expect(service.applied(commandId ?? CommandId(""))).toBe(true);
    expect(service.texts(DM).slice(-2)).toEqual([PIECES.join(""), "Olá, 👩\u200D💻"]);
    expect(connections).toHaveLength(1);
  });

  it("cuts a frame into fragments and pings between them: nothing changes", async () => {
    const { service, connections, converged } = await setup({
      say: (connection, text) => {
        connection.ping();
        connection.sendInPieces(text, 100);
      },
    });
    await converged();
    write(service, PIECES);
    await converged();
    expect(connections).toHaveLength(1);
  });

  it("repeats every frame: nothing shows twice", async () => {
    const { service, client, connections, converged } = await setup({
      say: (connection, text) => {
        connection.send(text);
        connection.send(text);
      },
    });
    await converged();
    write(service, PIECES);
    client.postMessage(DM, "uma vez");
    await converged();
    expect(service.texts(DM).filter((text) => text === "uma vez")).toHaveLength(1);
    expect(connections).toHaveLength(1);
  });

  it("loses events: the client reads again what they were about", async () => {
    let lost = 0;
    const { service, connections, heard, converged } = await setup({
      say: (connection, text) => {
        if (isEvent(text) && text.includes('"messageAppended"') && ++lost % 4 === 0) return;
        connection.send(text);
      },
    });
    await converged();
    const before = heard.length;
    write(service, PIECES);
    await converged();
    expect(lost).toBe(PIECES.length);
    expect(heard.slice(before).filter((text) => text.includes('"readMessages"')).length).toBeGreaterThan(0);
    expect(connections).toHaveLength(1);
  });

  it("swaps neighbours: the text still comes out whole", async () => {
    let kept: string | null = null;
    const { service, converged } = await setup({
      say: (connection, text) => {
        if (kept !== null) {
          connection.send(text);
          connection.send(kept);
          kept = null;
        } else if (text.includes('"messageAppended"')) kept = text;
        else connection.send(text);
      },
    });
    await converged();
    write(service, PIECES);
    await converged();
  });

  const garbage: [string, (connection: ServerConnection) => void][] = [
    ["text that is not JSON", (c) => c.send("<html>502</html>")],
    ["JSON that is not a frame", (c) => c.send('{"seq":"1e9","event":null}')],
    ["a frame past the contract's size", (c) => c.send(`{"pad":"${"a".repeat(FRAME_BYTES_MAX)}"}`)],
    ["a binary message", (c) => c.sendBinary(new Uint8Array([1, 2, 3]))],
    ["text that is not UTF-8", (c) => c.sendRaw(new Uint8Array([0x81, 2, 0xc3, 0x28]))],
    ["bytes that are not a WebSocket frame", (c) => c.sendRaw(new Uint8Array([0xff, 0xff, 0xff, 0xff]))],
    ["half a frame, then nothing: the connection is cut", (c) => {
      c.sendRaw(new Uint8Array([0x81, 100, 0x7b]));
      c.drop();
    }],
  ];
  it.each(garbage)("sends %s: the client starts over and misses nothing", async (_, spoil) => {
    const { service, connections, converged } = await setup();
    await converged();
    const [first] = connections;
    if (first === undefined) throw new Error("no connection");
    spoil(first);
    service.post(DM, { kind: "bot", botId: BENTO }, "Depois do lixo");
    await until(() => expect(connections).toHaveLength(2));
    await converged();
    expect(service.texts(DM).at(-1)).toBe("Depois do lixo");
  });

  it("cuts the connection every few frames: each message arrives once, in order", async () => {
    // Longer each time, as a bad network that gets better.
    const { service, client, connections, converged } = await setup({
      say: (connection, text, n, connected) => {
        if (n > 1 + connected) connection.drop();
        else connection.send(text);
      },
    });
    const sent = ["um", "dois", "três"];
    for (const text of sent) client.postMessage(DM, text);
    await until(() => expect(service.texts(DM).slice(-3)).toEqual(sent));
    await until(() => expect(client.getState().outgoing).toEqual([]));
    await converged();
    expect(connections.length).toBeGreaterThan(2);
  });

  it("cannot decode a message: it says why it closes, and those bytes never go again", async () => {
    const { service, client, connections, heard, converged } = await setup({
      hear: (connection, text) => {
        if (!text.includes("ilegível")) return true;
        connection.close(1007, "undecodableFrame");
        return false;
      },
    });
    await converged();
    client.postMessage(DM, "ilegível");
    client.postMessage(channelOf(BENTO), "a próxima");
    await until(() => expect(connections).toHaveLength(2));
    await until(() => expect(service.texts(DM).at(-1)).toBe("a próxima"));
    expect(heard.filter((text) => text.includes("ilegível"))).toHaveLength(1);
    await until(() => expect(client.getState().outgoing).toMatchObject([{ text: "ilegível", status: "failed", refusal: "undecodable" }]));
  });
});

describe("a server that takes the connection and never answers", () => {
  it("holds one socket at most however often the client tries, and none once it stopped", async () => {
    const server = await serveSilence();
    open.push({ stop: () => server.close() });
    const client = new FoldClient(webSocketTransport(server.address, KEY), {
      setTimer: (run, ms) => {
        const timer = setTimeout(run, ms === CONNECT_TIMEOUT_MS ? 50 : 10);
        return () => clearTimeout(timer);
      },
    });
    open.push(client);
    client.start();
    await until(() => expect(server.accepted()).toBeGreaterThanOrEqual(5));
    await until(() => expect(server.open()).toBeLessThanOrEqual(1));
    await until(() => expect(server.open()).toBe(1)); // stopped in the middle of a handshake
    client.stop();
    await until(() => expect(server.open()).toBe(0));
  });
});

describe("the transport", () => {
  it("says who the client is on every connection: the service takes none without", async () => {
    const keys: string[] = [];
    const server = await serve((connection) => {
      keys.push(connection.key);
      return { text: () => {} };
    });
    const transport = webSocketTransport(server.address, KEY);
    for (let i = 0; i < 2; i++) (await transport.connect({ frame: () => {}, closed: () => {} }, new AbortController().signal)).close();
    expect(keys).toEqual([KEY, KEY]);
    await expect(webSocketTransport(server.address, "short").connect({ frame: () => {}, closed: () => {} }, new AbortController().signal)).rejects.toThrow();
  });

  it("rejects when nothing listens, and tells of it once", async () => {
    const server = await serveSockets(() => ({ text: () => {} }));
    await server.close();
    const closed = vi.fn();
    await expect(webSocketTransport(server.address, KEY).connect({ frame: () => {}, closed }, new AbortController().signal)).rejects.toThrow();
    expect(closed).toHaveBeenCalledTimes(1);
  });

  it("does not tell of an end the client asked for, and sends nothing after it", async () => {
    const heard: string[] = [];
    const gone = vi.fn();
    const server = await serve(() => ({ text: (text) => void heard.push(text), closed: gone }));
    const closed = vi.fn();
    const connection = await webSocketTransport(server.address, KEY).connect({ frame: () => {}, closed }, new AbortController().signal);
    connection.send("a");
    connection.close();
    connection.send("b");
    await until(() => expect(gone).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(heard).toEqual(["a"]);
    expect(closed).not.toHaveBeenCalled();
  });
});
