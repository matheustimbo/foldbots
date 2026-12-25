// @vitest-environment node
// Editing, pausing and removing a bot, as the client does them with the mock service.
import { type BotId, FolderPath, type Ability, type Bot } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { CORAL, DUNA, IRIS, KIKO, MUSGO, TOME, VEGA, channelOf, scenario } from "../../mock/scenario.ts";
import { BOT_ABILITIES, MockService, WAITING_MAX, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { FoldClient, RECONNECT_FIRST_MS } from "./client.ts";
import { LOST_ANSWER_MS, SILENT_MS, changesOf, editedOf, hasEditPage, isAtWork, isChanged, isWithoutFolder, mayEdit, mayMove, mayPause, mayRemove, removedIn, silentSince, waitsIn, wrongInEdit } from "./edit-bot.ts";
import { botById, type ClientState } from "./model.ts";

const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
});

/** The busy space, with Íris free. */
const BUSY = scenario("busy");
const seedOf = (over: Partial<Bot> = {}): MockSeed => ({ ...BUSY, bots: BUSY.bots.map((b) => (b.botId === IRIS ? { ...b, activity: "idle", ...over } : b)) });

async function setup({ seed = {}, options = {} }: { seed?: Partial<MockSeed>; options?: MockOptions } = {}) {
  const clock = new Clock();
  const service = new MockService({ ...seedOf(), ...seed }, { schedule: () => {}, abilities: BOT_ABILITIES, ...options });
  const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5 });
  running.add(client);
  client.start();
  await clock.settle();
  const state = () => client.getState();
  const bot = (id: BotId) => botById(state(), id) as Bot;
  /** The page of the bot is open, and how it works was read. */
  const edit = async (id: BotId) => {
    client.openEdit(id);
    await clock.settle();
  };
  return { service, clock, client, state, bot, edit };
}
const place = (path: string, kind: "make" | "use" = "use") => ({ folder: { kind, path: FolderPath(path), git: false } }) as const;
const wrongs = (state: ClientState) => (state.edit === null ? null : wrongInEdit(state, state.edit));
const changed = (state: ClientState) => (state.edit === null ? {} : changesOf(state, state.edit));

describe("a bot the owner changes", () => {
  it("sends only what changed, in one command, and is as the service says", async () => {
    const { client, clock, service, state, bot, edit } = await setup();
    await edit(IRIS);
    expect(state().settings.get(IRIS)).toMatchObject({ settings: { folder: "Documentos/Textos das salas", acts: "directly" }, stale: false });
    client.changeEdit(() => ({ job: "Revisão final ", strength: "fastest", name: "Íris" }));
    expect(client.saveEdit()).toBe(true);
    expect(client.saveEdit()).toBe(false); // one at a time
    await clock.settle();
    expect(service.received("editBot")).toEqual([{ type: "editBot", botId: IRIS, job: "Revisão final", strength: "fastest" }]);
    expect(state().savings.get(IRIS)?.status).toBe("saved");
    expect(state().edit).toBeNull();
    expect(bot(IRIS).job).toBe("Revisão final");
    await edit(IRIS);
    expect(state().settings.get(IRIS)?.settings?.strength).toBe("fastest");
  });

  it("is read again each time its page opens, for no event says what another device changed in how it works", async () => {
    const { client, service, state, edit } = await setup();
    await edit(IRIS);
    client.leaveEdit();
    expect(service.received("readBotSettings")).toHaveLength(1);
    await edit(IRIS);
    expect(service.received("readBotSettings")).toHaveLength(2);
    expect(state().settings.get(IRIS)?.stale).toBe(false);
  });

  it("is not at work while it waits for the limit of the account to pass", () => {
    expect(isAtWork({ activity: "rateLimited" })).toBe(false);
    expect(waitsIn({ activity: "rateLimited" } as Bot, { strength: "fastest" })).toBeNull();
    expect(isAtWork({ activity: "asking" })).toBe(true);
  });

  it("is not changed by what was put back as it was, nor by a space at the end of its name", async () => {
    const { client, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ name: "Íris Maria", acts: "asksFirst" }));
    expect(Object.keys(changed(state()))).toEqual(["name", "acts"]);
    client.changeEdit(() => ({ name: "Íris ", acts: "directly" }));
    expect(isChanged(changed(state()))).toBe(false);
    expect(state().edit?.changes.name).toBe("Íris "); // the field keeps it: more may follow
    expect(client.saveEdit()).toBe(false);
  });

  it("follows another device in what the owner did not touch", async () => {
    const { client, service, clock, state, bot, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ job: "Final" }));
    client.changeEdit(() => ({ name: "Íris M" }));
    client.changeEdit(() => ({ name: "Íris" }));
    service.emit({ type: "botChanged", bot: { ...bot(IRIS), name: "Iara" } });
    await clock.settle();
    const now = state().edit;
    expect(now && editedOf(state(), now)).toMatchObject({ name: "Iara", job: "Final" });
    expect(Object.keys(changed(state()))).toEqual(["job"]);
  });

  it("keeps folder, strength and how it acts until it stops, and changes the rest at once", async () => {
    const { client, clock, service, state, bot, edit } = await setup();
    await edit(VEGA);
    expect(isAtWork(bot(VEGA))).toBe(true);
    client.changeEdit(() => ({ name: "Vera", publishes: "asksAlways" }));
    expect(waitsIn(bot(VEGA), changed(state()))).toBeNull();
    client.saveEdit();
    await clock.settle();
    expect(bot(VEGA).name).toBe("Vera");
    await edit(VEGA);
    for (const [change, part] of [[place("Projetos/outra", "make"), "folder"], [{ strength: "fastest" }, "strength"], [{ acts: "asksFirst" }, "acts"]] as const) {
      client.dropEdit();
      client.changeEdit(() => change);
      expect(waitsIn(bot(VEGA), changed(state()))).toBe(part);
      expect(client.saveEdit()).toBe(false);
    }
    expect(service.received("editBot")).toHaveLength(1);
    client.setPaused(VEGA, true);
    await clock.settle();
    expect(waitsIn(bot(VEGA), changed(state()))).toBeNull();
  });

  it("is kept as it was filled in when the service refuses, with the word it said", async () => {
    const { client, clock, service, state, bot, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => place("Documentos/Textos novos", "make"));
    service.loseComputer(true);
    client.saveEdit();
    await clock.settle();
    expect(state().savings.get(IRIS)).toMatchObject({ status: "failed", refusal: "computerUnreachable" });
    expect(state().edit?.changes.folder?.path).toBe("Documentos/Textos novos");
    expect(state().settings.get(IRIS)?.settings?.folder).toBe("Documentos/Textos das salas");
    service.loseComputer(false);
    client.saveEdit();
    await clock.settle();
    expect(state().savings.get(IRIS)?.status).toBe("saved");
    // It began to work between the owner's look and the service's.
    await edit(IRIS);
    client.changeEdit(() => ({ strength: "fastest" }));
    service.refuseNext("botWorking", "editBot");
    client.saveEdit();
    await clock.settle();
    expect(state().savings.get(IRIS)).toMatchObject({ status: "failed", refusal: "botWorking" });
    expect(bot(IRIS).name).toBe("Íris");
  });

  it("that has no folder works again in another, or once its own is back", async () => {
    const { client, clock, service, bot, edit } = await setup();
    service.loseFolder(IRIS);
    await edit(IRIS);
    expect(isWithoutFolder(bot(IRIS))).toBe(true);
    client.changeEdit(() => place("Documentos/Textos novos", "make"));
    client.saveEdit();
    await clock.settle();
    expect(isWithoutFolder(bot(IRIS))).toBe(false);
    service.loseFolder(IRIS);
    await clock.settle();
    expect(isWithoutFolder(bot(IRIS))).toBe(true);
    service.loseFolder(IRIS, false);
    await clock.settle();
    expect(isWithoutFolder(bot(IRIS))).toBe(false);
  });

  it("is stopped by a name that is taken, and not by its own", async () => {
    const { client, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ name: "bento" }));
    expect(wrongs(state())).toMatchObject([{ field: "name", why: "taken", by: "bot", name: "Bento" }]);
    client.changeEdit(() => ({ name: "ÍRIS" }));
    expect(wrongs(state())).toEqual([]);
    client.changeEdit(() => ({ name: " ", job: "" }));
    expect(wrongs(state())?.map((w) => w.why)).toEqual(["missing", "missing"]);
    expect(client.saveEdit()).toBe(false);
  });

  it.each([
    ["saved", true],
    ["not saved", false],
  ])("whose answer was lost is not sent again: the next reads say it was %s", async (_, isApplied) => {
    const { client, clock, service, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ strength: "fastest" }));
    if (isApplied) service.loseNextReply("editBot");
    else service.hold("editBot");
    client.saveEdit();
    await clock.settle();
    if (!isApplied) service.dropConnections();
    await clock.settle();
    expect(state().status).toBe("offline");
    expect(state().savings.get(IRIS)?.status).toBe("unsure");
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().savings.get(IRIS)?.status).toBe(isApplied ? "saved" : "unsure");
    await clock.advance(LOST_ANSWER_MS);
    expect(state().savings.get(IRIS)).toMatchObject(isApplied ? { status: "saved" } : { status: "failed", refusal: "noAnswer" });
    expect(state().edit === null).toBe(isApplied);
    expect(service.received("editBot")).toHaveLength(1);
  });

  it("being saved keeps no other bot from being changed and saved", async () => {
    const { client, clock, service, state, bot, edit } = await setup();
    await edit(IRIS);
    service.hold("editBot");
    client.changeEdit(() => ({ job: "Final" }));
    client.saveEdit();
    client.leaveEdit();
    await edit(KIKO);
    client.changeEdit(() => ({ ...place("Projetos/outra", "make"), job: "Capas" }));
    client.keepPart("folder");
    expect(changed(state())).toEqual({ job: "Capas" });
    client.dropEdit();
    expect(changed(state())).toEqual({});
    client.changeEdit(() => ({ job: "Capas" }));
    expect(client.saveEdit()).toBe(true);
    client.leaveEdit();
    // The page of one that is being saved shows what was asked for, and holds it.
    await edit(IRIS);
    expect(changed(state())).toEqual({ job: "Final" });
    client.changeEdit(() => ({ job: "Outra" }));
    client.dropEdit();
    expect(changed(state())).toEqual({ job: "Final" });
    expect(client.saveEdit()).toBe(false);
    service.letGo();
    await clock.settle();
    expect([bot(IRIS).job, bot(KIKO).job]).toEqual(["Final", "Capas"]);
    expect([...state().savings.values()].map((s) => s.status)).toEqual(["saved", "saved"]);
  });

  it("takes the rest at once when a folder was chosen before it began to work, and the folder once it stops", async () => {
    const { client, clock, service, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ ...place("Projetos/outra", "make"), strength: "fastest", acts: "asksFirst", name: "Iara", publishes: "asksAlways" }));
    service.emit({ type: "botActivityChanged", botId: IRIS, activity: "working" });
    await clock.settle();
    expect(client.saveEdit()).toBe(true);
    await clock.settle();
    expect(service.received("editBot")).toEqual([{ type: "editBot", botId: IRIS, name: "Iara", publishes: "asksAlways" }]);
    expect(state().savings.get(IRIS)?.status).toBe("saved");
    client.heardSaving(IRIS);
    expect(Object.keys(changed(state())).sort()).toEqual(["acts", "folder", "strength"]);
    client.keepPart("acts");
    service.emit({ type: "botActivityChanged", botId: IRIS, activity: "idle" });
    await clock.settle();
    expect(client.saveEdit()).toBe(true);
    await clock.settle();
    expect(service.received("editBot").at(-1)).toEqual({ type: "editBot", botId: IRIS, strength: "fastest", folder: { kind: "make", path: "Projetos/outra" } });
    expect(state().edit).toBeNull();
  });

  it.each([
    ["the folder", place("Documentos/Textos novos", "make")],
    ["the name", { name: "Iara" }],
  ] as const)("whose answer was lost, with the computer still at it, is found saved when the change arrives: %s", async (_, change) => {
    const { client, clock, service, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => change);
    service.hold("editBot");
    client.saveEdit();
    await clock.settle();
    service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS + 10_000);
    expect(state().status).toBe("live");
    expect(state().savings.get(IRIS)?.status).toBe("unsure");
    expect(client.saveEdit()).toBe(false);
    client.leaveEdit();
    service.letGo();
    await clock.advance(LOST_ANSWER_MS);
    expect(state().savings.get(IRIS)?.status).toBe("saved");
    expect(service.received("editBot")).toHaveLength(1);
  });

  it("whose answer was lost is not said to have changed or not when the service no longer tells how it works", async () => {
    const { client, clock, service, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ strength: "fastest" }));
    service.hold("editBot");
    client.saveEdit();
    await clock.settle();
    service.offer([]);
    service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().savings.get(IRIS)?.status).toBe("unsure");
    await clock.advance(LOST_ANSWER_MS);
    expect(state().savings.get(IRIS)).toMatchObject({ status: "failed", refusal: "neverKnown" });
  });

  it("loses what was not saved when the owner leaves, and says so", async () => {
    const { client, state, edit } = await setup();
    await edit(IRIS);
    expect(client.leaveEdit()).toBe(false);
    await edit(IRIS);
    client.changeEdit(() => ({ name: "Iara" }));
    expect(client.leaveEdit()).toBe(true);
    expect(state().edit).toBeNull();
  });

  it("is gone from the page when another device removes it", async () => {
    const { client, clock, service, state, edit } = await setup();
    await edit(IRIS);
    client.changeEdit(() => ({ name: "Iara" }));
    service.removeBot(IRIS);
    await clock.settle();
    expect(state().edit).toBeNull();
    expect(client.saveEdit()).toBe(false);
  });
});

describe("a pause", () => {
  it("holds what is written until it ends", async () => {
    const { client, clock, service, state, bot } = await setup();
    client.setPaused(CORAL, true);
    client.setPaused(CORAL, true);
    await clock.settle();
    expect(service.received("pauseBot")).toHaveLength(1);
    expect(bot(CORAL).paused).toBe(true);
    expect(state().pauses.get(CORAL)?.status).toBe("done");
    client.heardPause(CORAL);
    expect(state().pauses.size).toBe(0);
    client.postMessage(channelOf(CORAL), "Depois, a capa.");
    await clock.settle();
    expect(state().outgoing.every((o) => o.status !== "failed")).toBe(true);
    client.setPaused(CORAL, false);
    await clock.settle();
    expect(bot(CORAL).paused).not.toBe(true);
  });

  it("ends what the bot asked", async () => {
    const { client, clock, state } = await setup();
    expect(state().requests.some((r) => r.botId === VEGA)).toBe(true);
    client.setPaused(VEGA, true);
    await clock.settle();
    expect(state().requests.some((r) => r.botId === VEGA)).toBe(false);
  });

  it("without a connection fails at once, and is not sent later", async () => {
    const { client, clock, service, state } = await setup();
    service.dropConnections();
    client.setPaused(CORAL, true);
    expect(state().pauses.get(CORAL)).toMatchObject({ status: "failed", refusal: "noAnswer" });
    await clock.advance(RECONNECT_FIRST_MS);
    expect(service.received("pauseBot")).toHaveLength(0);
  });

  it.each([true, false])("whose answer was lost is told by the next state (applied: %s)", async (isApplied) => {
    const { client, clock, service, state } = await setup();
    if (isApplied) service.loseNextReply("pauseBot");
    else service.hold("pauseBot");
    client.setPaused(CORAL, true);
    await clock.settle();
    if (!isApplied) service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().pauses.get(CORAL)?.status).toBe(isApplied ? "done" : "unsure");
    await clock.advance(LOST_ANSWER_MS);
    expect(state().pauses.get(CORAL)?.status).toBe(isApplied ? "done" : "failed");
    expect(service.received("pauseBot")).toHaveLength(1);
  });

  it("with the most messages waiting gives the text back, and takes it as a new one once the bot is back", async () => {
    const { client, clock, service, state } = await setup();
    const DM = channelOf(DUNA);
    service.setPaused(DUNA, true);
    service.fillQueue(DUNA, WAITING_MAX - 1);
    client.postMessage(DM, "A última que cabe.");
    await clock.settle();
    expect(state().waitingFull.has(DM)).toBe(false);
    client.postMessage(DM, "E as legendas?");
    await clock.settle();
    const failed = state().outgoing.filter((o) => o.status === "failed");
    expect(failed).toMatchObject([{ refusal: "waitingFull", text: "E as legendas?" }]);
    expect(state().waitingFull.has(DM)).toBe(true);
    expect(failed.map((o) => client.takeBack(o.textId))).toEqual(["E as legendas?"]);
    expect(state().outgoing.some((o) => o.status === "failed")).toBe(false);
    client.setPaused(DUNA, false);
    await clock.settle();
    expect(state().waitingFull.has(DM)).toBe(false);
    client.postMessage(DM, "E as legendas?");
    await clock.settle();
    expect(state().outgoing.some((o) => o.status === "failed")).toBe(false);
  });
});

describe("a computer that is back", () => {
  it("has room again for what a bot is sent, also once it is away anew", async () => {
    const { client, clock, service, state } = await setup();
    const DM = channelOf(DUNA);
    service.loseComputer(true);
    service.fillQueue(DUNA, WAITING_MAX);
    client.postMessage(DM, "E as legendas?");
    await clock.settle();
    expect(state().waitingFull.has(DM)).toBe(true);
    service.loseComputer(false);
    await clock.settle();
    expect(state().waitingFull.size).toBe(0);
  });
});

describe("a bot that was removed", () => {
  it("leaves its conversation to be read, its name to be used again, and no place taken", async () => {
    const { client, clock, state, bot } = await setup();
    const DM = channelOf(IRIS);
    client.show(DM);
    await clock.settle();
    const before = state().bots.length;
    client.removeBot(IRIS);
    client.removeBot(IRIS);
    await clock.settle();
    expect(bot(IRIS)).toBeUndefined();
    expect(state().bots).toHaveLength(before - 1);
    expect(state().botRemovals.get(IRIS)?.status).toBe("accepted");
    expect(removedIn(state(), DM)).toMatchObject({ name: "Íris" });
    expect(state().channels.some((c) => c.channelId === DM)).toBe(false);
    client.heardRemoval(IRIS);
    expect(state().botRemovals.size).toBe(0);
    client.openEdit(CORAL);
    client.changeEdit(() => ({ name: "Íris" }));
    expect(wrongs(state())).toEqual([]);
  });

  it("stops what it was doing, and leaves its channels", async () => {
    const { client, clock, state, service } = await setup();
    const DM = channelOf(VEGA);
    client.show(DM);
    await clock.settle();
    const inChannels = () => state().channels.filter((c) => c.name !== null && c.botIds.includes(VEGA)).length;
    expect(state().requests.filter((r) => r.botId === VEGA)).toHaveLength(1);
    expect(inChannels()).toBeGreaterThan(0);
    service.write(DM, VEGA, "Uma frase que fica pela metade");
    service.removeBot(VEGA);
    await clock.settle();
    expect(state().requests.filter((r) => r.botId === VEGA)).toEqual([]);
    expect(inChannels()).toBe(0);
    expect(state().histories.get(DM)?.messages.at(-1)).toMatchObject({ state: "failed", failure: "stopped", text: "" });
  });

  it("is read again after its conversation was opened anew", async () => {
    const { client, clock, state, service } = await setup();
    service.removeBot(IRIS);
    await clock.settle();
    client.show(channelOf(IRIS));
    await clock.settle();
    expect(state().histories.get(channelOf(IRIS))?.messages.length).toBeGreaterThan(0);
  });

  it("is still here when the computer did not answer", async () => {
    const { client, clock, service, state, bot } = await setup();
    service.loseComputer(true);
    await clock.settle();
    client.removeBot(IRIS);
    await clock.settle();
    expect(state().botRemovals.get(IRIS)).toEqual({ status: "failed", refusal: "computerUnreachable" });
    expect(bot(IRIS).name).toBe("Íris");
    client.heardRemoval(IRIS);
    expect(state().botRemovals.size).toBe(0);
  });

  it("whose answer was lost is not said to stay while the computer may be at it, and is not removed again", async () => {
    const { client, clock, service, state } = await setup();
    service.hold("removeBot");
    client.removeBot(IRIS);
    await clock.settle();
    service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS + 10_000);
    expect(state().status).toBe("live");
    expect(state().botRemovals.get(IRIS)?.status).toBe("unsure");
    service.letGo();
    await clock.settle();
    expect(botById(state(), IRIS)).toBeUndefined();
    expect(state().botRemovals.has(IRIS)).toBe(true); // until the page said that it left
    expect(service.received("removeBot")).toHaveLength(1);
  });

  it("whose answer was lost stays, once the time of the service is over", async () => {
    const { client, clock, service, state } = await setup();
    service.hold("removeBot");
    client.removeBot(IRIS);
    await clock.settle();
    service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS + LOST_ANSWER_MS);
    expect(state().botRemovals.get(IRIS)).toEqual({ status: "failed", refusal: "noAnswer" });
    expect(service.received("removeBot")).toHaveLength(1);
  });

  it("without a connection stays, and no removal is sent later", async () => {
    const { client, clock, service, state } = await setup();
    service.dropConnections();
    client.removeBot(IRIS);
    expect(state().botRemovals.get(IRIS)).toMatchObject({ status: "failed" });
    await clock.advance(RECONNECT_FIRST_MS);
    expect(service.received("removeBot")).toHaveLength(0);
  });

  it("is listed with the ones before it, page by page", async () => {
    const { client, clock, service, state } = await setup();
    for (const id of [IRIS, CORAL, KIKO, MUSGO, TOME]) service.removeBot(id);
    service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS);
    const named = () => (state().removedBots ?? []).map((b) => b.botId);
    expect(named()).toEqual([MUSGO, TOME]);
    expect(state().olderRemoved).toBe(true);
    client.readOlderRemoved();
    client.readOlderRemoved();
    await clock.settle();
    expect(named()).toEqual([CORAL, KIKO, MUSGO, TOME]);
    client.readOlderRemoved();
    await clock.settle();
    expect(named()).toEqual([IRIS, CORAL, KIKO, MUSGO, TOME]);
    expect(state().olderRemoved).toBe(false);
    client.readOlderRemoved();
    await clock.settle();
    expect(service.received("readRemovedBots")).toHaveLength(2);
  });
});

describe("what a service has", () => {
  const may = (state: ClientState, bot: Bot) => ({ page: hasEditPage(state, bot), edit: mayEdit(state, bot), move: mayMove(state, bot), pause: mayPause(state), remove: mayRemove(state, bot) });
  const nothing = { page: false, edit: false, move: false, pause: false, remove: false };
  const abilities = (...of: Ability[]) => ({ options: { abilities: of } });

  it.each([
    ["none of it", abilities(), nothing],
    ["version 4", { options: { version: 4 } }, nothing],
    ["pauses alone", abilities("pauseBots"), { ...nothing, pause: true }],
    ["removals alone", abilities("removeBots"), { ...nothing, page: true, remove: true }],
    ["edits with no change of folder", abilities("makeBots", "editBots"), { ...nothing, page: true, edit: true }],
    ["all of it", {}, { page: true, edit: true, move: true, pause: true, remove: true }],
  ] as const)("with %s, only that is offered", async (_, how, expected) => {
    const { client, clock, service, state, bot } = await setup(how);
    expect(may(state(), bot(IRIS))).toEqual(expected);
    client.openEdit(IRIS);
    client.setPaused(IRIS, true);
    client.removeBot(IRIS);
    client.readOlderRemoved();
    await clock.settle();
    expect(state().edit !== null || expected.remove).toBe(expected.page);
    const sent = (["readBotSettings", "pauseBot", "removeBot", "readRemovedBots"] as const).filter((type) => service.received(type).length > 0);
    expect(sent.includes("pauseBot")).toBe(expected.pause);
    expect(sent.includes("removeBot")).toBe(expected.remove);
    expect(sent).not.toContain("readRemovedBots");
  });

  it("does not have for a bot written in a file, which can still be paused", async () => {
    const { state } = await setup({ seed: seedOf({ madeInFile: true }) });
    expect(may(state(), botById(state(), IRIS) as Bot)).toEqual({ ...nothing, pause: true });
  });
});

describe("a bot that has not answered", () => {
  const DM = channelOf(CORAL);
  const post = async (how: Parameters<typeof setup>[0] = {}) => {
    const all = await setup(how);
    all.client.postMessage(DM, "Escreva um convite para um almoço");
    await all.clock.settle();
    return { ...all, since: () => silentSince(all.state(), all.bot(CORAL), DM) };
  };

  it("is silent since the owner's message, until any sign of it", async () => {
    const { since, service, clock, state } = await post();
    expect(since()).toBe(Date.parse(state().channels.find((c) => c.channelId === DM)?.lastMessage?.sentAt ?? ""));
    expect(SILENT_MS).toBe(120_000);
    service.emit({ type: "botActivityChanged", botId: CORAL, activity: "thinking" });
    await clock.settle();
    expect(since()).toBeNull();
    service.emit({ type: "botActivityChanged", botId: CORAL, activity: "idle" });
    await clock.settle();
    expect(since()).toBeNull(); // it read the message, and had nothing to say
  });

  it("is not when the app already says why it cannot answer", async () => {
    const { since, service, clock, state } = await post();
    service.loseComputer(true);
    await clock.settle();
    expect(since()).toBeNull();
    service.loseComputer(false);
    await clock.settle();
    expect(since()).not.toBeNull();
    service.dropConnections();
    expect(state().status).toBe("offline");
    expect(since()).toBeNull();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(since()).not.toBeNull();
    service.setPaused(CORAL, true);
    await clock.settle();
    expect(since()).toBeNull();
  });

  it("is not said of against a service that makes no bots", async () => {
    expect((await post({ options: { abilities: [] } })).since()).toBeNull();
  });
});
