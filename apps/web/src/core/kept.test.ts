// @vitest-environment node
// What two tabs of one browser keep of a new bot and a new channel, under one name each: two clients over one storage.
import { FolderPath, type Ability } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { MOCK_CODE, MockDoor } from "../../mock/door.ts";
import { BENTO, CORAL, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, THIS_CLIENT } from "../../mock/service.ts";
import { decodeKept } from "./bots.ts";
import { FoldClient, RECONNECT_MAX_MS } from "./client.ts";
import { Kept } from "./kept.ts";
import type { Transport } from "./transport.ts";

const ABILITIES: readonly Ability[] = ["makeBots", "existingFolders", "channels"];
const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
});

const memory = () => {
  let kept: string | null = null;
  return { read: () => kept, write: (text: string | null) => void (kept = text) };
};

/** Another computer: its service gave this browser an id of its own. */
const another = () => {
  const service = new MockService(scenario("away"), { schedule: () => {}, abilities: ABILITIES });
  const transport: Transport = { connect: (events, signal) => service.transport.connect({ ...events, frame: (text) => events.frame(text.replaceAll(THIS_CLIENT, "client-of-another")) }, signal) };
  return { service, transport };
};

/** A browser, whose tabs share what it keeps. Each tab has its own way to the service, which can be silent for one alone. */
function browser() {
  const newBot = memory();
  const newChannel = memory();
  const open = async (over: Partial<ConstructorParameters<typeof FoldClient>[1]> = {}, to?: ReturnType<typeof another>) => {
    const clock = new Clock();
    const service = to?.service ?? new MockService(scenario("away"), { schedule: () => {}, abilities: ABILITIES });
    /** Where the address leads, which can change. */
    const address = { transport: to?.transport ?? service.transport };
    const client = new FoldClient({ connect: (...args) => address.transport.connect(...args) }, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5, newBot, newChannel, ...over });
    running.add(client);
    client.start();
    await clock.settle();
    return { client, clock, service, address, state: client.getState };
  };
  return { newBot, newChannel, open, draft: () => decodeKept(newBot.read()).draft?.name ?? null, asked: () => decodeKept(newBot.read()).asked?.text ?? null };
}
type Tab = Awaited<ReturnType<ReturnType<typeof browser>["open"]>>;

const fill = ({ client }: Tab, name: string) => {
  client.openDraft();
  client.changeDraft((draft) => ({ ...draft, name, job: "Textos", folder: { kind: "use", path: FolderPath("Projetos/legendas"), git: false } }));
};
/** Asks for a bot, and hears nothing. */
const askBot = (tab: Tab, name: string) => {
  tab.service.goSilent(true);
  fill(tab, name);
  expect(tab.client.makeBot(null)).toBe(true);
};
const askChannel = (tab: Tab, name: string) => {
  tab.client.openChannel(null);
  tab.client.changeChannel((draft) => ({ ...draft, name, botIds: [BENTO, CORAL] }));
  expect(tab.client.saveChannel()).toBe(true);
};

describe("a new bot, in two tabs", () => {
  it("a tab that only opens the page, and leaves it, erases nothing of what the other filled in", async () => {
    const { open, draft } = browser();
    const [a, b] = [await open(), await open()];
    fill(a, "Nuno");
    b.client.openDraft();
    expect(draft()).toBe("Nuno");
    b.client.leaveDraft();
    b.client.openDraft();
    b.client.dropDraft();
    a.client.stop();
    expect((await open()).state().draft).toMatchObject({ name: "Nuno", job: "Textos" });
  });

  it("nor of the bot the other asked for, which is asked for again", async () => {
    const { open } = browser();
    const [a, b] = [await open(), await open()];
    askBot(a, "Nuno");
    b.client.openDraft();
    a.client.stop();
    const later = await open();
    expect(later.service.received("makeBot")).toMatchObject([{ name: "Nuno", folder: { path: "Projetos/legendas" } }]);
  });

  it("a bot that was asked for and has no answer stays kept, whatever the other tab fills in, asks for or hears", async () => {
    const { open, asked, draft } = browser();
    const [a, b] = [await open(), await open()];
    askBot(a, "Nuno");
    const first = asked();
    fill(b, "Lia");
    expect([asked(), b.state().draft?.name]).toEqual([first, "Lia"]);
    expect(b.client.losesDraft(), "it is in the memory of its tab alone").toBe(true);
    expect(b.client.makeBot(null)).toBe(true);
    expect(asked()).toBe(first);
    await b.clock.settle();
    expect([b.state().making?.status, asked(), draft()]).toEqual(["made", first, "Nuno"]);
  });

  it("of two drafts the last one typed is kept, and only its own tab erases it", async () => {
    const { open, draft } = browser();
    const [a, b] = [await open(), await open()];
    fill(a, "Nuno");
    fill(b, "Lia");
    expect([draft(), a.client.losesDraft(), b.client.losesDraft()]).toEqual(["Lia", true, false]);
    a.client.dropDraft();
    expect(draft()).toBe("Lia");
    b.client.dropDraft();
    expect(draft()).toBeNull();
    fill(a, "Nuno");
    expect(draft()).toBe("Nuno");
  });

  it("a tab that loads with a request erases it once it has the answer", async () => {
    const { open, newBot } = browser();
    askBot(await open(), "Nuno");
    expect((await open()).state().making?.status).toBe("made");
    expect(newBot.read()).toBeNull();
  });
});

describe("what another version of the app kept", () => {
  it("is not erased by a tab that only opens the page", async () => {
    const { open, newBot } = browser();
    const text = JSON.stringify({ version: 99, draft: { name: "Nuno" }, asked: null });
    newBot.write(text);
    (await open()).client.openDraft();
    expect(newBot.read()).toBe(text);
  });
});

describe("a new channel, in two tabs", () => {
  it("that was asked for and has no answer stays kept when the other tab's is made", async () => {
    const { open, newChannel } = browser();
    const [a, b] = [await open(), await open()];
    a.service.goSilent(true);
    askChannel(a, "abertura");
    const first = newChannel.read();
    expect(first).toContain("abertura");
    askChannel(b, "provas");
    expect(newChannel.read()).toBe(first);
    await b.clock.settle();
    expect(b.state().channelActs.get(null)?.status).toBe("done");
    expect(newChannel.read()).toBe(first);
    a.client.stop();
    expect((await open()).service.received("makeChannel")).toMatchObject([{ name: "abertura" }]);
    expect(newChannel.read()).toBeNull();
  });
});

describe("a browser that is full", () => {
  it("does not keep, for anyone to take, a request with no id that it could not write the id to", async () => {
    const all = browser();
    const tab = await all.open();
    askBot(tab, "Nuno");
    tab.client.stop();
    const { asked, ...rest } = JSON.parse(all.newBot.read() ?? "") as { asked: { text: string } };
    const old = JSON.stringify({ ...rest, asked: { text: asked.text } });
    all.newBot.write(old);
    const first = another();
    first.service.hold("makeBot");
    await all.open({ newBot: { read: all.newBot.read, write: (text) => (text !== null && text.length > old.length ? undefined : all.newBot.write(text)) } }, first);
    expect([first.service.received("makeBot").length, all.asked(), all.draft()]).toEqual([1, null, "Nuno"]);
  });
});

describe("a browser that is refused", () => {
  const entry = (door: MockDoor, link: string | null) => ({ door: door.browser(), key: "k".repeat(22), kept: true, name: "Navegador", link: link === null ? null : { code: link } });

  it("and pairs by a link sends nothing that another tab asked for after this one opened, and its draft stays", async () => {
    const { open, newChannel, asked, draft } = browser();
    const door = new MockDoor();
    const answer = door.holdNext("/session");
    const a = await open({ entry: entry(door, door.link(MOCK_CODE)) });
    const b = await open();
    askBot(b, "Nuno");
    askChannel(b, "abertura");
    expect([asked() !== null, newChannel.read() !== null]).toEqual([true, true]);
    answer();
    await a.clock.settle();
    expect(a.state().entry?.step).toBe("naming");
    expect([asked(), newChannel.read(), draft()]).toEqual([null, null, "Nuno"]);

    b.client.stop();
    expect(a.client.enter("Celular")).toBe(true);
    await a.clock.settle();
    expect(a.state().status).toBe("live");
    const later = await open();
    for (const { service } of [a, later]) expect([service.received("makeBot"), service.received("makeChannel")]).toEqual([[], []]);
    expect(later.state().draft).toMatchObject({ name: "Nuno", job: "Textos" });
  });

  it("lets go of its own request, and leaves the draft that another tab typed since", async () => {
    const { open, newBot, asked, draft } = browser();
    askBot(await open(), "Nuno");
    const door = new MockDoor();
    const answer = door.holdNext("/session");
    const a = await open({ entry: entry(door, door.link(MOCK_CODE)) });
    const b = await open(); // it loads with the same request, and hears the answer
    expect([b.state().making?.status, newBot.read()]).toEqual(["made", null]);
    b.client.leaveMade();
    askBot(b, "Lia");
    answer();
    await a.clock.settle();
    expect([asked(), draft()]).toEqual([null, "Lia"]);
  });

  it("lets go of its own request, and leaves the draft that another tab typed and did not ask for", async () => {
    const { open, draft } = browser();
    askBot(await open(), "Nuno");
    const door = new MockDoor();
    const answer = door.holdNext("/session");
    const a = await open({ entry: entry(door, door.link(MOCK_CODE)) });
    const b = await open();
    expect(b.state().making?.status).toBe("made");
    b.client.leaveMade();
    fill(b, "Lia");
    answer();
    await a.clock.settle();
    expect([draft(), a.client.losesDraft(), b.client.losesDraft()]).toEqual(["Lia", true, false]);
    a.client.changeDraft((own) => ({ ...own, job: "Outros textos" }));
    expect(draft(), "until the owner types here again").toBe("Nuno");
  });

  it("does not take for its own the draft of a request it dropped of another tab", async () => {
    const { open, asked, draft } = browser();
    const door = new MockDoor();
    const answer = door.holdNext("/session");
    const a = await open({ entry: entry(door, door.link(MOCK_CODE)) });
    askBot(await open(), "Lia");
    answer();
    await a.clock.settle();
    expect(a.client.enter("Celular")).toBe(true);
    await a.clock.settle();
    expect([a.state().status, asked(), draft()]).toEqual(["live", null, "Lia"]);
    a.client.openDraft();
    a.client.dropDraft();
    expect(draft()).toBe("Lia");
  });

  it("with no link keeps nothing of any tab", async () => {
    const { open, newBot, newChannel } = browser();
    const b = await open();
    askBot(b, "Nuno");
    askChannel(b, "abertura");
    await open({ entry: entry(new MockDoor(), null) });
    expect([newBot.read(), newChannel.read()]).toEqual([null, null]);
  });
});

describe("an address that leads to another computer, where this browser is in too", () => {
  const TYPED = "Só para o primeiro";
  const owners = ({ service }: { service: MockService }) => service.commands.map((c) => c.command.type).filter((type) => ["makeBot", "makeChannel", "postMessage", "markRead", "answerBotRequest"].includes(type));
  /** A tab that asked the first for a bot, a channel and a message, and heard nothing. */
  const waiting = async (open: ReturnType<typeof browser>["open"]) => {
    const tab = await open();
    askBot(tab, "Nuno");
    askChannel(tab, "abertura");
    tab.client.postMessage(channelOf(BENTO), TYPED);
    return tab;
  };

  it("gets nothing that a tab still open asked of the first, and the owner has it all back as not sent", async () => {
    const { open, newChannel, asked, draft } = browser();
    const tab = await waiting(open);
    const second = another();
    tab.address.transport = second.transport;
    tab.service.dropConnections();
    await tab.clock.advance(RECONNECT_MAX_MS);
    expect([tab.state().status, tab.state().clientId]).toEqual(["live", "client-of-another"]);
    expect(owners(second)).toEqual([]);
    expect(tab.state().outgoing).toMatchObject([{ text: TYPED, status: "failed" }]);
    expect([tab.state().making?.status, tab.state().channelActs.get(null)?.status]).toEqual(["failed", "failed"]);
    expect([tab.state().draft?.name, draft(), asked(), newChannel.read()]).toEqual(["Nuno", "Nuno", null, null]);
    const [textId] = tab.state().outgoing.map((o) => o.textId);
    if (textId === undefined) throw new Error("no text");
    tab.client.retry(textId);
    await tab.clock.settle();
    expect(owners(second), "nor by a press on the old one").toEqual([]);
    expect(tab.client.takeBack(textId)).toBe(TYPED);
  });

  it("ends a request there without writing over the draft that another tab typed since", async () => {
    const { open, draft } = browser();
    const a = await open();
    askBot(a, "Nuno");
    const b = await open();
    b.client.leaveMade();
    fill(b, "Lia");
    a.address.transport = another().transport;
    a.service.dropConnections();
    await a.clock.advance(RECONNECT_MAX_MS);
    expect([a.state().making?.status, a.state().draft?.name, draft()]).toEqual(["failed", "Nuno", "Lia"]);
  });

  it("gets no mark of what was read while nobody was there", async () => {
    const { open } = browser();
    const tab = await open();
    const unread = tab.state().channels.find((c) => c.unread > 0 && c.lastMessage !== null);
    if (unread?.lastMessage == null) throw new Error("nothing to read");
    const second = another();
    tab.address.transport = second.transport;
    tab.service.dropConnections();
    tab.client.markRead(unread.channelId, unread.lastMessage.messageId);
    await tab.clock.advance(RECONNECT_MAX_MS);
    expect([tab.state().status, owners(second)]).toEqual(["live", []]);
  });

  describe("and says who it is before it says what it has, while the screen still shows the first", () => {
    /** The second said its welcome, and its state is still on the way. The owner asks for everything on the screen of the first. */
    const between = async (open: ReturnType<typeof browser>["open"]) => {
      const tab = await open();
      const second = another();
      second.service.hold("readState");
      tab.address.transport = second.transport;
      tab.service.dropConnections();
      await tab.clock.advance(RECONNECT_MAX_MS);
      expect([tab.state().status, tab.state().clientId]).toEqual(["connecting", "client-of-another"]);
      fill(tab, "Nuno");
      expect(tab.client.makeBot(null)).toBe(true);
      askChannel(tab, "abertura");
      tab.client.postMessage(channelOf(BENTO), TYPED);
      const unread = tab.state().channels.find((c) => c.unread > 0);
      if (unread?.lastMessage == null) throw new Error("nothing to read");
      tab.client.markRead(unread.channelId, unread.lastMessage.messageId);
      return { tab, second };
    };
    const expectNotSent = (tab: Tab, second: ReturnType<typeof another>) => {
      expect([tab.state().status, owners(second)]).toEqual(["live", []]);
      expect(tab.state().outgoing).toMatchObject([{ text: TYPED, status: "failed" }]);
      expect([tab.state().making?.status, tab.state().channelActs.get(null)?.status, tab.state().draft?.name]).toEqual(["failed", "failed", "Nuno"]);
    };

    it("gets nothing of it once its state comes", async () => {
      const { open, asked, newChannel } = browser();
      const { tab, second } = await between(open);
      second.service.letGo();
      await tab.clock.settle();
      expectNotSent(tab, second);
      expect([asked(), newChannel.read()]).toEqual([null, null]);
    });

    it("nor when the connection ended before its state came", async () => {
      const { open } = browser();
      const { tab, second } = await between(open);
      second.service.dropConnections();
      second.service.letGo();
      await tab.clock.advance(RECONNECT_MAX_MS);
      expectNotSent(tab, second);
    });

    it("and the first, when the address comes back to it before that, gets all of it once", async () => {
      const { open, asked, newChannel } = browser();
      const { tab, second } = await between(open);
      tab.address.transport = tab.service.transport;
      second.service.dropConnections();
      await tab.clock.advance(RECONNECT_MAX_MS);
      expect([tab.state().status, tab.state().clientId, owners(second)]).toEqual(["live", THIS_CLIENT, []]);
      expect(owners(tab).sort()).toEqual(["makeBot", "makeChannel", "markRead", "postMessage"]);
      expect([tab.state().making?.status, tab.state().channelActs.get(null)?.status, asked(), newChannel.read()]).toEqual(["made", "done", null, null]);
    });

    it("nor from what was kept, by a page that loads there", async () => {
      const { open, asked, newChannel, draft } = browser();
      const { tab } = await between(open);
      tab.client.stop();
      expect([asked() !== null, newChannel.read() !== null]).toEqual([true, true]);
      const third = another();
      const later = await open({}, third);
      expect([later.state().status, owners(third)]).toEqual(["live", []]);
      expect([draft(), asked(), newChannel.read()]).toEqual(["Nuno", null, null]);
    });
  });

  it("gets all of it when it is the same computer again", async () => {
    const { open } = browser();
    const tab = await waiting(open);
    tab.service.goSilent(false);
    tab.service.dropConnections();
    await tab.clock.advance(RECONNECT_MAX_MS);
    expect(owners(tab).sort()).toEqual(["makeBot", "makeChannel", "postMessage"]);
  });

  it("gets nothing that was kept for the first, by a page that loads and holds no link", async () => {
    const { open, newChannel, asked, draft } = browser();
    (await waiting(open)).client.stop();
    expect([asked() !== null, newChannel.read() !== null]).toEqual([true, true]);
    const second = another();
    const later = await open({}, second);
    expect([later.state().status, owners(second)]).toEqual(["live", []]);
    expect([later.state().draft?.name, draft(), asked(), newChannel.read()]).toEqual(["Nuno", "Nuno", null, null]);
  });
});

describe("what is kept of a request", () => {
  interface Form {
    readonly version: number;
    readonly asked: { readonly text: string; readonly clientId?: string };
  }
  const kept = async () => {
    const all = browser();
    const tab = await all.open();
    askBot(tab, "Nuno");
    askChannel(tab, "abertura");
    tab.client.stop();
    return { ...all, bot: JSON.parse(all.newBot.read() ?? "") as Form, channel: JSON.parse(all.newChannel.read() ?? "") as Form };
  };

  it("has the form that the other apps read too, with the exact text and whom it was asked of", async () => {
    const { bot, channel } = await kept();
    expect(bot).toEqual({ version: 1, draft: expect.objectContaining({ name: "Nuno" }) as unknown, asked: { text: expect.stringContaining('"makeBot"') as unknown, clientId: THIS_CLIENT } });
    expect(channel).toEqual({ version: 1, asked: { text: expect.stringContaining('"makeChannel"') as unknown, clientId: THIS_CLIENT } });
  });

  it("goes again, once, when an older version of the app kept it, which did not say whom it asked", async () => {
    const { open, newBot, newChannel, bot, channel } = await kept();
    newBot.write(JSON.stringify({ ...bot, asked: { text: bot.asked.text } }));
    newChannel.write(channel.asked.text);
    const { service } = await open();
    expect([service.received("makeBot").length, service.received("makeChannel").length]).toEqual([1, 1]);
    expect([newBot.read(), newChannel.read()]).toEqual([null, null]);
  });

  it("of an older version goes to the first service that takes this browser in, and to no other after it", async () => {
    const { open, newBot, bot } = await kept();
    newBot.write(JSON.stringify({ ...bot, asked: { text: bot.asked.text } }));
    const first = another();
    first.service.hold("makeBot");
    const tab = await open({}, first);
    expect(first.service.received("makeBot")).toHaveLength(1);
    const second = new MockService(scenario("away"), { schedule: () => {}, abilities: ABILITIES });
    tab.address.transport = second.transport;
    first.service.dropConnections();
    await tab.clock.advance(RECONNECT_MAX_MS);
    expect([tab.state().clientId, second.received("makeBot")]).toEqual([THIS_CLIENT, []]);
  });
});

describe("what an older version of the app kept, which does not say whom it asked", () => {
  /** A browser with a bot and a channel kept in the old form. */
  const old = async () => {
    const all = browser();
    const tab = await all.open();
    askBot(tab, "Nuno");
    askChannel(tab, "abertura");
    tab.client.stop();
    const bot = JSON.parse(all.newBot.read() ?? "") as { asked: { text: string } };
    const channel = JSON.parse(all.newChannel.read() ?? "") as { asked: { text: string } };
    all.newBot.write(JSON.stringify({ ...bot, asked: { text: bot.asked.text } }));
    all.newChannel.write(channel.asked.text);
    return all;
  };
  const asks = ({ service }: { service: MockService }) => [service.received("makeBot").length, service.received("makeChannel").length];
  const silent = () => {
    const to = another();
    to.service.hold("makeBot");
    to.service.hold("makeChannel");
    return to;
  };
  /** A tab that has not reached any service yet. */
  const away = async (open: ReturnType<typeof browser>["open"]) => {
    const service = new MockService(scenario("away"), { schedule: () => {}, abilities: ABILITIES });
    service.refuseConnections(true);
    return open({}, { service, transport: service.transport });
  };

  it("is of the first service that takes it, also for a page that loads again at another", async () => {
    const { open, newBot, newChannel, draft } = await old();
    const first = silent();
    const tab = await open({}, first);
    expect(asks(first)).toEqual([1, 1]);
    for (const { read } of [newBot, newChannel]) expect(read()).toContain('"clientId":"client-of-another"');
    tab.client.stop();
    const later = await open();
    expect([later.state().status, asks(later), draft()]).toEqual(["live", [0, 0], "Nuno"]);
  });

  it("is not sent to a second service by another tab that had loaded it too", async () => {
    const { open, newBot, newChannel } = await old();
    const late = await away(open);
    expect(late.state().making?.status).toBe("sending");
    const first = silent();
    await open({}, first);
    late.service.refuseConnections(false);
    await late.clock.advance(RECONNECT_MAX_MS);
    expect([late.state().status, asks(first), asks(late)]).toEqual(["live", [1, 1], [0, 0]]);
    for (const { read } of [newBot, newChannel]) expect(read(), "the first still has to answer").toContain('"clientId":"client-of-another"');
  });

  it("nor once this browser dropped it", async () => {
    const { open } = await old();
    const late = await away(open);
    const door = new MockDoor();
    await open({ entry: { door: door.browser(), key: "k".repeat(22), kept: true, name: "Navegador", link: { code: door.link(MOCK_CODE) } } });
    late.service.refuseConnections(false);
    await late.clock.advance(RECONNECT_MAX_MS);
    expect([late.state().status, asks(late)]).toEqual(["live", [0, 0]]);
  });

  it("is erased by each tab that hears the answer, whoever wrote down whom it asked", async () => {
    const { open, newBot, newChannel } = await old();
    const first = silent();
    await open({}, first);
    const second = await open({}, another());
    expect([asks(second), newBot.read(), newChannel.read()]).toEqual([[1, 1], null, null]);
  });
});

describe("a message written before the first state is read", () => {
  it("goes to the service whose state comes first, and to no other after it", async () => {
    const { open } = browser();
    const first = another();
    first.service.refuseConnections(true);
    const tab = await open({}, first);
    tab.client.postMessage(channelOf(BENTO), "um");
    first.service.hold("postMessage");
    first.service.refuseConnections(false);
    await tab.clock.advance(RECONNECT_MAX_MS);
    expect([tab.state().outgoing[0]?.status, first.service.received("postMessage").length]).toEqual(["sending", 1]);
    const second = new MockService(scenario("away"), { schedule: () => {}, abilities: ABILITIES });
    tab.address.transport = second.transport;
    first.service.dropConnections();
    await tab.clock.advance(RECONNECT_MAX_MS);
    expect([tab.state().clientId, tab.state().outgoing[0]?.status, second.received("postMessage")]).toEqual([THIS_CLIENT, "failed", []]);
  });
});

describe("a text the tabs share", () => {
  const asks = (text: string) => text.startsWith("asked");

  it("that a full browser could not write over is still its tab's own, to erase", () => {
    const store = memory();
    let isFull = false;
    const kept = new Kept({ read: store.read, write: (text) => (isFull && text !== null ? undefined : store.write(text)) }, asks);
    kept.write("asked: one", true);
    isFull = true;
    kept.write("a longer draft", true);
    expect([store.read(), kept.isOwn]).toEqual(["asked: one", true]);
    kept.write(null, true);
    expect(store.read()).toBeNull();
  });

  it("is not written again, over what another tab wrote since, when nothing is new", () => {
    const store = memory();
    const [a, b] = [new Kept(store, asks), new Kept(store, asks)];
    a.write("one", true);
    b.write("two", true);
    a.write("one", true);
    expect(store.read()).toBe("two");
  });
});
