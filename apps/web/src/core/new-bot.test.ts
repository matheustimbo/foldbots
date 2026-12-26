// @vitest-environment node
// Making a bot, choosing its folder, and the notices of folders, as the client does them with the mock service.
import { BotId, ChannelId, ClientId, FolderName, FolderNoticeId, FolderPath, Timestamp, type Ability, type Bot, type Channel, type FolderProblem } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { BENTO, scenario } from "../../mock/scenario.ts";
import { MockService, THIS_CLIENT, type MockOptions, type MockSeed, type SeedNotice } from "../../mock/service.ts";
import { FoldClient, RECONNECT_FIRST_MS } from "./client.ts";
import { newcomers } from "./model.ts";
import { folderNotices, noticeQueue, ofAnother } from "./notices.ts";

const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
});

/** The browser's own memory, which a page that loads again finds. */
const memory = () => {
  let kept: string | null = null;
  return { read: () => kept, write: (text: string | null) => void (kept = text) };
};

async function setup({ seed = {}, options = {}, kept = memory() }: { seed?: Partial<MockSeed>; options?: MockOptions; kept?: ReturnType<typeof memory> } = {}) {
  const clock = new Clock();
  const service = new MockService({ ...scenario("away"), ...seed }, { schedule: () => {}, ...options });
  const load = async () => {
    const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5, newBot: kept });
    running.add(client);
    client.start();
    await clock.settle();
    return client;
  };
  const client = await load();
  return { service, clock, client, load, kept, state: () => client.getState() };
}

const EMPTY: Partial<MockSeed> = { bots: [], channels: [], messages: [], requests: [], away: null, hadBots: false };
const fill = (client: FoldClient, name = "Nuno") => {
  client.openDraft();
  client.changeDraft((draft) => ({ ...draft, name, job: "Textos" }));
};

describe("a bot the owner makes", () => {
  it("comes with its conversation and the folder it got", async () => {
    const { client, clock, service, state, kept } = await setup({ seed: EMPTY });
    fill(client);
    expect(state().draft?.page).toBe("guided");
    expect(client.makeBot("Escreve.")).toBe(true);
    expect(client.makeBot("Escreve.")).toBe(false); // one at a time
    expect(kept.read()).toContain("Nuno");
    await clock.settle();
    const { making } = state();
    expect(making).toMatchObject({ status: "made", folder: "FoldBots/textos" });
    expect(state().bots.map((b) => [b.name, b.job, b.role])).toEqual([["Nuno", "Textos", "Escreve."]]);
    expect(making?.status === "made" && state().channels.some((c) => c.channelId === making.channelId)).toBe(true);
    expect(service.received("makeBot")).toHaveLength(1);
    expect(kept.read()).toBeNull();
    client.leaveMade();
    client.openDraft();
    expect(state().draft?.page).toBe("quick");
  });

  it("is asked for again under the same id when the answer was lost, and opens the conversation that was made", async () => {
    const { client, clock, service, state } = await setup();
    fill(client);
    service.loseNextReply("makeBot");
    client.makeBot(null);
    await clock.settle();
    expect(state()).toMatchObject({ status: "offline", making: { status: "sending" } });
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().making).toMatchObject({ status: "made" });
    const asked = service.commands.filter((c) => c.command.type === "makeBot");
    expect(asked).toHaveLength(2);
    expect(new Set(asked.map((c) => c.commandId)).size).toBe(1);
    expect(state().bots.filter((b) => b.name === "Nuno")).toHaveLength(1);
  });

  it("is asked for again, the same, by a page that was loaded again meanwhile", async () => {
    const { client, clock, service, load, kept } = await setup();
    fill(client);
    service.hold("makeBot");
    client.makeBot("Escreve.");
    await clock.settle();
    client.stop();
    service.letGo();
    const again = await load();
    expect(again.getState().making).toMatchObject({ status: "made" });
    const [first, second] = service.commands.filter((c) => c.command.type === "makeBot");
    expect(second).toEqual(first);
    expect(again.getState().bots.filter((b) => b.name === "Nuno")).toHaveLength(1);
    expect(kept.read()).toBeNull();
  });

  it.each([
    ["nameTaken", { botId: BENTO }],
    ["computerFull", {}],
    ["computerUnreachable", {}],
    ["folderRefused", { folderProblem: "takenByBot" as FolderProblem, botId: BENTO }],
  ] as const)("is not made when the service says %s, and what was filled in stays", async (reason, why) => {
    const { client, clock, service, state, kept } = await setup();
    fill(client);
    service.refuseNext(reason, "makeBot", why);
    client.makeBot(null);
    await clock.settle();
    expect(state().making).toMatchObject({ status: "failed", refusal: reason, ...why });
    expect(state().draft?.name).toBe("Nuno");
    expect(kept.read()).toContain("Nuno");
    // The next try is another command.
    expect(client.makeBot(null)).toBe(true);
    await clock.settle();
    expect(new Set(service.commands.filter((c) => c.command.type === "makeBot").map((c) => c.commandId)).size).toBe(2);
    expect(state().making).toMatchObject({ status: "made" });
  });

  it("stays filled in for a page that is loaded again, and is gone when the owner begins again", async () => {
    const { client, load, kept } = await setup({ seed: EMPTY });
    client.openDraft();
    expect(kept.read()).toBeNull(); // nothing of the owner's yet
    expect(client.leaveDraft()).toBe(false);
    fill(client);
    expect(client.leaveDraft()).toBe(true);
    const again = await load();
    expect(again.getState().draft).toMatchObject({ page: "guided", name: "Nuno", job: "Textos" });
    again.dropDraft();
    expect(kept.read()).toBeNull();
  });

  it("starts to work like the bot made last, unless the owner chose first", async () => {
    const { client, clock, service, state } = await setup();
    fill(client);
    client.changeDraft((draft) => ({ ...draft, strength: "fastest", publishes: "asksAlways" }));
    client.makeBot(null);
    await clock.settle();
    client.leaveMade();
    client.openDraft();
    await clock.settle();
    expect(state().draft).toMatchObject({ strength: "fastest", publishes: "asksAlways", folder: { kind: "fresh" }, touched: false, follows: null });
    client.dropDraft();
    client.openDraft();
    client.changeDraft((draft) => ({ ...draft, publishes: "asksAlways" }));
    await clock.settle();
    expect(state().draft).toMatchObject({ strength: "strongest", publishes: "asksAlways" });
    expect(service.received("readBotSettings").length).toBeGreaterThan(0);
  });

  it("goes with what was filled in when the device is shut out", async () => {
    const { client, clock, service, state, kept } = await setup();
    fill(client);
    service.dropConnections("deviceRemoved");
    await clock.settle();
    expect(state().draft).toBeNull();
    expect(kept.read()).toBeNull();
  });
});

describe("a bot that is there is never told as not made", () => {
  /** The bot of the draft, as the state names it. */
  const madeOf = ({ name, job, look }: { name: string; job: string; look: Bot["look"] }): Bot => ({ ...(scenario("away").bots[0] as Bot), botId: BotId("bot-nuno"), name, job, look });
  const asked = async () => {
    const kept = memory();
    const first = await setup({ kept });
    fill(first.client);
    first.service.hold("makeBot");
    first.client.makeBot(null);
    await first.clock.settle();
    first.client.stop();
    const draft = first.state().draft;
    if (draft === null) throw new Error("no draft");
    const seed = { bots: [madeOf(draft)], channels: [{ ...(scenario("away").channels.find((c) => c.botIds.length === 1) as Channel), channelId: ChannelId("channel-nuno"), botIds: [BotId("bot-nuno")] }], messages: [], requests: [], away: null };
    return { kept, seed };
  };

  it("by a service that went back to version 4, which cannot be asked", async () => {
    const { kept, seed } = await asked();
    const { service, state } = await setup({ kept, seed, options: { version: 4 } });
    expect(service.received("makeBot")).toEqual([]);
    expect(state()).toMatchObject({ draft: null, making: { status: "made", botId: "bot-nuno", channelId: "channel-nuno", folder: null } });
    expect(kept.read()).toBeNull();
  });

  it("by one that forgot the command, and finds the name taken by that very bot", async () => {
    const { kept, seed } = await asked();
    const { service, state } = await setup({ kept, seed });
    expect(service.received("makeBot")).toHaveLength(1);
    expect(state().making).toMatchObject({ status: "made", botId: "bot-nuno" });
  });

  it("but another bot of that name is not it", async () => {
    const { kept, seed } = await asked();
    const { state } = await setup({ kept, seed: { ...seed, bots: seed.bots.map((b) => ({ ...b, job: "Contas" })) } });
    expect(state().making).toMatchObject({ status: "failed", refusal: "nameTaken" });
  });
});

describe("a service that offers less", () => {
  const V5 = ["readFolders", "makeBot", "readBotSettings", "noticeBots", "readFolderNotices", "readRemovedBotNotices", "readRemovedBots"];
  const use = async (options: MockOptions) => {
    const made = await setup({ options });
    const { client, clock } = made;
    fill(client);
    client.makeBot(null);
    client.showFolder("");
    client.showNotices(BENTO);
    await clock.settle();
    return made;
  };

  it.each<[string, MockOptions]>([
    ["of version 4", { version: 4 }],
    ["of version 5 that lists nothing", { abilities: [] }],
  ])("%s: no command of version 5 leaves, and the rest works", async (_, options) => {
    const { client, clock, service, state } = await use(options);
    expect(state()).toMatchObject({ status: "live", draft: null, making: null });
    expect(service.commands.map((c) => c.command.type).filter((type) => V5.includes(type))).toEqual([]);
    client.postMessage(ChannelId(`channel-${BENTO}`), "oi");
    await clock.settle();
    expect(service.received("postMessage")).toHaveLength(1);
  });

  it("came to offer less while the answer was lost: the command does not go, and the page says so", async () => {
    const kept = memory();
    const first = await setup({ kept });
    fill(first.client);
    first.service.hold("makeBot");
    first.client.makeBot(null);
    await first.clock.settle();
    first.client.stop();
    const { service, state } = await setup({ kept, options: { version: 4 } });
    expect(service.received("makeBot")).toEqual([]);
    expect(state().making).toMatchObject({ status: "failed", refusal: "notOffered" });
    expect(state().status).toBe("live");
  });

  it("came to offer less while the answer was lost, and gives the kept answer: the bot was made", async () => {
    const { client, clock, service, state } = await setup();
    fill(client);
    service.loseNextReply("makeBot");
    client.makeBot(null);
    await clock.settle();
    service.offer([]);
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().bots.filter((b) => b.name === "Nuno")).toHaveLength(1);
    expect(state().making).toMatchObject({ status: "made" });
    const asked = service.commands.filter((c) => c.command.type === "makeBot");
    expect(asked).toHaveLength(2);
    expect(new Set(asked.map((c) => c.commandId)).size).toBe(1);
  });

  it("came to offer less before it was asked: it is the service that says no", async () => {
    const { client, clock, service, state } = await setup();
    fill(client);
    service.dropConnections();
    client.makeBot(null);
    service.offer([]);
    await clock.advance(RECONNECT_FIRST_MS);
    expect(service.received("makeBot")).toHaveLength(1);
    expect(state().making).toMatchObject({ status: "failed", refusal: "notOffered" });
  });

  it("knows an ability of a later version for none of its own", async () => {
    const { state } = await setup({ options: { abilities: ["makeBots", { raw: "x-later" }] as Ability[] } });
    expect([...state().abilities]).toEqual(["makeBots"]);
  });
});

describe("the folders", () => {
  it("are read a page after another, and again when the page opens again", async () => {
    const { client, clock, service, state } = await setup({ seed: { moreFolders: Array.from({ length: 200 }, (_, i) => `Projetos/obra ${String(i).padStart(3, "0")}`) } });
    const release = client.showFolder(FolderPath("Projetos"));
    await clock.settle();
    const list = state().folders.get(FolderPath("Projetos"));
    expect(list).toMatchObject({ more: false, refused: null });
    expect(new Set(list?.folders.map((f) => f.name)).size).toBe(209);
    expect(service.received("readFolders").map((c) => c.after === undefined)).toEqual([true, false, false]);
    release();
    client.forgetFolders();
    expect(state().folders.size).toBe(0);
    client.showFolder("");
    await clock.settle();
    expect(state().folders.get("")?.folders.map((f) => f.name).slice(0, 2)).toEqual(["FoldBots", "Documentos"]);
  });

  it("of a list that was forgotten are not taken for the list, when a page of it comes late", async () => {
    const { client, clock, service, state } = await setup({ seed: { moreFolders: Array.from({ length: 200 }, (_, i) => `Projetos/obra ${String(i).padStart(3, "0")}`) } });
    const Projetos = FolderPath("Projetos");
    client.showFolder(Projetos);
    // The first page is there, and the second one on its way.
    for (let i = 0; i < 50 && state().folders.get(Projetos) === undefined; i++) await Promise.resolve();
    expect(state().folders.get(Projetos)).toMatchObject({ more: true });
    client.forgetFolders();
    await clock.settle();
    const list = state().folders.get(Projetos);
    expect(list).toMatchObject({ more: false, refused: null });
    expect(new Set(list?.folders.map((f) => f.name)).size).toBe(209);
    expect(service.received("readFolders").filter((c) => c.after === undefined)).toHaveLength(2);
  });

  it("of a list that was forgotten say nothing of the new one, when a page of it is refused late", async () => {
    const { client, clock, service, state } = await setup({ seed: { moreFolders: Array.from({ length: 200 }, (_, i) => `Projetos/obra ${String(i).padStart(3, "0")}`) } });
    const Projetos = FolderPath("Projetos");
    client.showFolder(Projetos);
    for (let i = 0; i < 50 && state().folders.get(Projetos) === undefined; i++) await Promise.resolve();
    service.refuseNext("computerUnreachable", "readFolders");
    client.forgetFolders();
    await clock.settle();
    expect(state().folders.get(Projetos)).toMatchObject({ more: false, refused: null });
  });

  it("say why one was not read, once, until they are asked for again", async () => {
    const { client, clock, service, state } = await setup();
    service.loseComputer(true);
    client.showFolder("");
    await clock.settle();
    expect(state().folders.get("")?.refused).toEqual({ refusal: "computerUnreachable" });
    expect(state().computerAway).toBe(true);
    expect(service.received("readFolders")).toHaveLength(1);
    service.loseComputer(false);
    client.forgetFolders();
    await clock.settle();
    expect(state().folders.get("")?.refused).toBeNull();
  });
});

const notice = (id: string, folder: string, at: string, clientId: string = "client-blue"): SeedNotice => ({
  noticeId: FolderNoticeId(id),
  clientId: ClientId(clientId),
  deviceName: "Telefone azul",
  folderName: FolderName(folder),
  at: Timestamp(at),
});
const bot = (id: string): Bot => ({ ...(scenario("away").bots[0] as Bot), botId: BotId(id), name: id });
const removed = (id: string) => ({ botId: BotId(id), name: id, look: bot(id).look, spaceId: "space-lume", channelId: ChannelId(`channel-${id}`), removedAt: Timestamp("2026-12-20T10:00:00Z"), lastMessage: null }) as NonNullable<MockSeed["removedBots"]>[number];

describe("a refusal on the page of the first bot", () => {
  it.each([
    ["nameTaken", "name"],
    ["folderRefused", "folder"],
    ["computerFull", "rest"],
  ] as const)("%s opens the question it is about: %s", async (reason, at) => {
    const { client, clock, service, state } = await setup({ seed: EMPTY });
    fill(client);
    client.changeDraft((draft) => ({ ...draft, answered: ["look", "name", "job", "folder"], at: "rest" }));
    service.refuseNext(reason, "makeBot");
    client.makeBot(null);
    await clock.settle();
    expect(state()).toMatchObject({ making: { status: "failed", refusal: reason }, draft: { at, answered: ["look", "name", "job", "folder"] } });
  });
});

describe("the notices of folders", () => {
  it("come one for each bot, the oldest first, and those that wait when they are looked at", async () => {
    const { client, clock, state } = await setup({
      seed: { notices: { [BENTO]: [notice("n1", "festa", "2026-12-21T14:20:00Z"), notice("n3", "fotos", "2026-12-21T16:00:00Z")], "bot-coral": [notice("n2", "contas", "2026-12-21T14:00:00Z")] } },
    });
    expect(folderNotices(state()).map((n) => [n.notice.noticeId, n.notice.waiting, n.behind])).toEqual([
      ["n2", 0, null],
      ["n1", 1, null],
    ]);
    client.showNotices(BENTO);
    await clock.settle();
    expect(folderNotices(state())[1]?.behind?.map((n) => n.folderName)).toEqual(["fotos"]);
  });

  it("are dismissed by the bot and the notice that was shown, all of one device at once", async () => {
    const { client, clock, service, state } = await setup({ seed: { notices: { [BENTO]: [notice("n1", "festa", "2026-12-21T14:20:00Z"), notice("n3", "fotos", "2026-12-21T16:00:00Z")], "bot-coral": [notice("n2", "contas", "2026-12-21T14:00:00Z")] } } });
    const [first] = noticeQueue(state(), []);
    if (first?.kind !== "folder") throw new Error("no notice");
    client.noticeBots(first.held);
    expect(noticeQueue(state(), [])).toEqual([]); // on its way
    await clock.settle();
    expect(service.received("noticeBots")).toEqual([{ type: "noticeBots", notices: [{ botId: "bot-coral", noticeId: "n2" }, { botId: BENTO, noticeId: "n1" }] }]);
    expect(folderNotices(state()).map((n) => n.notice.noticeId)).toEqual(["n3"]); // the one that waited is shown now
  });

  it("this device left are not its own to dismiss: it shows one only while others wait behind it", async () => {
    const { state } = await setup({ seed: { notices: { [BENTO]: [notice("n1", "festa", "2026-12-21T14:20:00Z", THIS_CLIENT), notice("n2", "fotos", "2026-12-21T16:00:00Z")], "bot-coral": [notice("n3", "contas", "2026-12-21T14:00:00Z", THIS_CLIENT)] } } });
    expect(noticeQueue(state(), []).map((n) => n.kind === "folder" && [n.own, n.held.map((h) => h.notice.noticeId)])).toEqual([[true, ["n1"]]]);
  });

  it("this device left lead to what another did after them, once they are read", async () => {
    const { client, clock, state } = await setup({
      seed: { notices: { [BENTO]: [notice("n1", "festa", "2026-12-21T14:20:00Z", THIS_CLIENT), notice("n2", "fotos", "2026-12-21T15:00:00Z", THIS_CLIENT), notice("n3", "recibos", "2026-12-21T16:00:00Z")] } },
    });
    expect(ofAnother(folderNotices(state()), state().clientId)).toEqual([]);
    client.showNotices(BENTO);
    await clock.settle();
    expect(ofAnother(folderNotices(state()), state().clientId).map((h) => h.notice.noticeId)).toEqual(["n3"]);
  });

  it("never hold back a device that came in, which can be the owner's only alarm", async () => {
    const { service, clock, state } = await setup({ seed: { notices: { [BENTO]: [notice("n1", "festa", "2020-01-01T10:00:00Z")] } } });
    service.letIn("Celular novo", null);
    await clock.settle();
    expect(noticeQueue(state(), newcomers(state())).map((n) => n.kind)).toEqual(["device", "folder"]);
  });

  it("this device cannot dismiss stand behind all that it can", async () => {
    const { service, clock, state } = await setup({
      seed: { notices: { [BENTO]: [notice("n1", "festa", "2020-01-01T10:00:00Z", THIS_CLIENT), notice("n2", "fotos", "2020-01-02T10:00:00Z")], "bot-coral": [notice("n3", "contas", "2020-01-03T10:00:00Z")] } },
    });
    service.letIn("Celular novo", null);
    await clock.settle();
    expect(noticeQueue(state(), newcomers(state())).map((n) => (n.kind === "folder" ? n.held.map((h) => h.notice.noticeId) : n.kind))).toEqual(["device", ["n3"], ["n1"]]);
  });

  it("of removed bots come too, page after page, for bots removed long ago", async () => {
    const ids = ["a", "b", "c", "d", "e", "f", "g"];
    const { service, state } = await setup({ seed: { removedBots: ids.map(removed), notices: Object.fromEntries(ids.map((id, i) => [id, [notice(`n-${id}`, id, `2026-12-0${i + 1}T10:00:00Z`)]])) } });
    expect(folderNotices(state()).map((n) => [n.bot.botId, n.removed])).toEqual(ids.map((id) => [id, true]));
    expect(service.received("readRemovedBotNotices")).toHaveLength(2);
  });

  it("stay when the bot is removed, and go when they are dismissed there", async () => {
    const { client, clock, service, state } = await setup({ seed: { notices: { [BENTO]: [notice("n1", "festa", "2026-12-21T14:20:00Z")] } } });
    service.removeBot(BENTO);
    await clock.settle();
    const [held] = folderNotices(state());
    expect(held).toMatchObject({ removed: true, notice: { noticeId: "n1" } });
    expect(state().channels.some((c) => c.botIds.includes(BENTO))).toBe(false);
    if (held !== undefined) client.noticeBots([held]);
    await clock.settle();
    expect(folderNotices(state())).toEqual([]);
  });
});
