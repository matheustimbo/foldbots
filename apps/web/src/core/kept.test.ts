// What two tabs of one browser keep of a new bot and a new channel, under one name each: two clients over one storage.
import { FolderPath, type Ability } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { MOCK_CODE, MockDoor } from "../../mock/door.ts";
import { BENTO, CORAL, scenario } from "../../mock/scenario.ts";
import { MockService } from "../../mock/service.ts";
import { decodeKept } from "./bots.ts";
import { FoldClient } from "./client.ts";
import { Kept } from "./kept.ts";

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

/** A browser, whose tabs share what it keeps. Each tab has its own way to the service, which can be silent for one alone. */
function browser() {
  const newBot = memory();
  const newChannel = memory();
  const open = async (over: Partial<ConstructorParameters<typeof FoldClient>[1]> = {}) => {
    const clock = new Clock();
    const service = new MockService(scenario("away"), { schedule: () => {}, abilities: ABILITIES });
    const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5, newBot, newChannel, ...over });
    running.add(client);
    client.start();
    await clock.settle();
    return { client, clock, service, state: client.getState };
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

describe("a browser that is refused", () => {
  it("keeps no request of any tab, and with a link keeps the draft", async () => {
    const { open, newBot, newChannel, asked, draft } = browser();
    const door = new MockDoor();
    const a = await open();
    const entry = { door: door.browser(), key: "k".repeat(22), kept: true, name: "Navegador", link: { code: door.link(MOCK_CODE) } };
    const answer = door.holdNext("/session");
    const b = await open({ entry });
    askBot(a, "Nuno"); // after the other tab loaded
    askChannel(a, "abertura");
    expect(asked()).not.toBeNull();
    answer();
    await b.clock.settle();
    expect(b.state().entry?.step).toBe("naming");
    expect([asked(), newChannel.read(), draft()]).toEqual([null, null, "Nuno"]);

    fill(a, "Nuno");
    await open({ entry: { ...entry, door: door.browser(), link: null } });
    expect(newBot.read(), "without a link nothing stays").toBeNull();
  });
});

describe("a text the tabs share", () => {
  const asks = (text: string) => text.startsWith("asked");

  it("that a full browser could not write over is still its tab's own, to erase", () => {
    const store = memory();
    let isFull = false;
    const kept = new Kept({ read: store.read, write: (text) => (isFull && text !== null ? undefined : store.write(text)) }, asks);
    kept.write("asked: one");
    isFull = true;
    kept.write("a longer draft");
    expect([store.read(), kept.isOwn]).toEqual(["asked: one", true]);
    kept.write(null);
    expect(store.read()).toBeNull();
  });

  it("is not written again, over what another tab wrote since, when nothing is new", () => {
    const store = memory();
    const [a, b] = [new Kept(store, asks), new Kept(store, asks)];
    a.write("one");
    b.write("two");
    a.write("one");
    expect(store.read()).toBe("two");
  });
});
