// @vitest-environment node
// Making, changing and removing a channel, as the client does it with the mock service.
import { BotId, ChannelId, type Ability, type Channel, type Command } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { BENTO, CORAL, IRIS, JADE, MUSGO, OTO, PIPA, RELEASE, SOL, TOME, VEGA, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, SPACE, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { CHANNEL_BOTS_MAX, botsFor, channelDraft, channelNamed, isChanged, isFull, missingIn, toggled } from "./channels.ts";
import { FoldClient, RECONNECT_FIRST_MS } from "./client.ts";

const ABILITIES: readonly Ability[] = ["makeBots", "existingFolders", "channels"];
const SITE = ChannelId("channel-site");
const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
});

const memory = () => {
  let kept: string | null = null;
  return { read: () => kept, write: (text: string | null) => void (kept = text) };
};

async function setup({ seed = {}, options = {} }: { seed?: Partial<MockSeed>; options?: MockOptions } = {}) {
  const clock = new Clock();
  const service = new MockService({ ...scenario("busy"), ...seed }, { schedule: () => {}, abilities: ABILITIES, ...options });
  const kept = memory();
  const load = async () => {
    for (const client of running) client.stop();
    const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5, newChannel: kept });
    running.add(client);
    client.start();
    await clock.settle();
    return client;
  };
  const client = await load();
  return { service, clock, client, load, kept, state: () => client.getState() };
}

const fill = (client: FoldClient, name = "abertura", botIds: readonly BotId[] = [PIPA, IRIS]) => {
  client.openChannel(null);
  client.changeChannel((draft) => ({ ...draft, name, botIds }));
};
const of = (client: FoldClient, channelId: ChannelId) => client.getState().channels.find((c) => c.channelId === channelId);
/** Under how many ids the commands of a kind came. */
const idsOf = (service: MockService, type: Command["type"]) => new Set(service.commands.filter((c) => c.command.type === type).map((c) => c.commandId));
const madeOf = (client: FoldClient) => client.getState().channels.filter((c) => c.name === "abertura");

describe("what is filled in", () => {
  const site: Channel = { channelId: SITE, name: "site", botIds: [VEGA, OTO], unread: 0, readUpTo: null, lastMessage: null };

  it("misses a name and two bots at first, and then what is still not there", () => {
    const empty = channelDraft(null);
    expect(missingIn(empty)).toEqual({ name: true, bots: 2 });
    expect(missingIn({ ...empty, name: " \u00a0 " })).toEqual({ name: true, bots: 2 });
    expect(missingIn({ ...empty, name: "abertura", botIds: [PIPA] })).toEqual({ name: false, bots: 1 });
    expect(missingIn({ ...empty, name: "abertura", botIds: [PIPA, IRIS] })).toEqual({ name: false, bots: 0 });
  });

  it("takes eight bots, and no other until one leaves", () => {
    const eight = [BENTO, CORAL, IRIS, JADE, MUSGO, OTO, PIPA, SOL];
    const full = eight.reduce(toggled, channelDraft(null));
    expect(full.botIds).toHaveLength(CHANNEL_BOTS_MAX);
    expect(toggled(full, TOME)).toBe(full);
    expect(toggled(toggled(full, BENTO), TOME).botIds.at(-1)).toBe(TOME);
  });

  it("is changed by another name or other bots, and not by the same ones in another order", () => {
    const draft = channelDraft(site);
    expect(isChanged(draft)).toBe(false);
    expect(isChanged({ ...draft, name: " site " })).toBe(false);
    expect(isChanged(channelDraft({ ...site, name: "o  site " })), "spaces that came from outside").toBe(false);
    expect(isChanged(toggled(toggled(draft, VEGA), VEGA))).toBe(false);
    expect(isChanged({ ...draft, name: "Site" })).toBe(true);
    expect(isChanged(toggled(draft, PIPA))).toBe(true);
  });

  it("lets a channel that lost its bots have another name, and asks for two when they change", () => {
    const left = channelDraft({ ...site, botIds: [VEGA] });
    expect(missingIn({ ...left, name: "sítio" }).bots).toBe(0);
    expect(missingIn({ ...left, botIds: [OTO] }).bots).toBe(1);
  });
});

describe("the space", () => {
  it("has one channel of a name, whatever the case, the accents and the spaces", async () => {
    const { state } = await setup();
    expect(channelNamed(state(), null, " VERSAO ")?.channelId).toBe(RELEASE);
    expect(channelNamed(state(), state().channels.find((c) => c.channelId === RELEASE) ?? null, "versao")).toBeUndefined();
    expect(channelNamed(state(), null, "Pipa")).toBeUndefined(); // the name of a bot
  });

  it("lets a channel have the name that one of another space has", async () => {
    const { state } = await setup();
    const other = { ...state(), channels: state().channels.map((c) => (c.channelId === RELEASE ? { ...c, spaceId: "space-other" as typeof SPACE } : c)) };
    expect(channelNamed(other, null, "versao")).toBeUndefined();
    expect(channelNamed(other, null, "site")?.channelId).toBe(SITE);
  });

  it("lends a channel its own bots alone", async () => {
    const { state } = await setup();
    const other = { ...state(), bots: state().bots.map((b) => (b.botId === PIPA ? { ...b, spaceId: "space-other" as typeof SPACE } : b)) };
    expect(botsFor(other, null).some((b) => b.botId === PIPA)).toBe(false);
    expect(botsFor(other, null)).toHaveLength(state().bots.length - 1);
  });

  it("is full at a hundred conversations, of which one of a removed bot is none", async () => {
    const { service, clock, state } = await setup();
    const [channel] = state().channels;
    if (channel === undefined) throw new Error("no channel");
    for (let n = state().channels.length; n < 100; n++) service.emit({ type: "channelChanged", channel: { ...channel, channelId: ChannelId(`channel-more-${n}`), name: `canal ${n}` } });
    await clock.settle();
    expect(isFull(state())).toBe(true);
    service.removeBot(PIPA);
    await clock.settle();
    expect(isFull(state())).toBe(false);
  });
});

describe("a channel the owner makes", () => {
  it("is made once, with its name and its bots, and the page hears which it is", async () => {
    const { client, clock, service, state, kept } = await setup();
    fill(client, "  abertura ");
    expect(client.saveChannel()).toBe(true);
    expect(client.saveChannel()).toBe(false);
    client.changeChannel((draft) => ({ ...draft, name: "outro" })); // it stays as it was asked for
    expect(kept.read()).toContain("abertura");
    await clock.settle();
    const act = state().channelActs.get(null);
    expect(act).toMatchObject({ status: "done", name: "abertura" });
    expect(madeOf(client)).toMatchObject([{ channelId: act?.status === "done" ? act.channelId : "", botIds: [PIPA, IRIS], spaceId: SPACE, lastMessage: null }]);
    expect(service.received("makeChannel")).toHaveLength(1);
    expect(kept.read()).toBeNull();
    client.endChannelAct(null);
    expect([state().channelActs.size, state().channelDraft]).toEqual([0, null]);
  });

  it("is not asked for while something misses, or by a service that does not offer it", async () => {
    const { client, service } = await setup();
    fill(client, "abertura", [PIPA]);
    expect(client.saveChannel()).toBe(false);
    client.changeChannel((draft) => ({ ...draft, name: " ", botIds: [PIPA, IRIS] }));
    expect(client.saveChannel()).toBe(false);
    expect(service.received("makeChannel")).toHaveLength(0);
    const older = await setup({ options: { abilities: ["makeBots"] } });
    fill(older.client);
    expect(older.client.saveChannel()).toBe(false);
  });

  it("is asked for again under the same id when the answer is lost, and is one", async () => {
    const { client, clock, service, state } = await setup();
    service.loseNextReply("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    expect(state().channelActs.get(null)?.status).toBe("sending");
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().channelActs.get(null)?.status).toBe("done");
    expect(idsOf(service, "makeChannel").size).toBe(1);
    expect(service.received("makeChannel")).toHaveLength(2);
    expect(madeOf(client)).toHaveLength(1);
  });

  it("is asked for again, the same, by a page that was loaded again meanwhile", async () => {
    const { client, clock, service, load, kept } = await setup();
    service.hold("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    service.letGo();
    const later = await load();
    expect(madeOf(later)).toHaveLength(1);
    expect(later.getState().channelActs.get(null)?.status).toBe("done");
    expect(idsOf(service, "makeChannel").size).toBe(1);
    expect(kept.read()).toBeNull();
  });

  it("opens as it was asked for on a page that was loaded again while the service is away", async () => {
    const { client, clock, service, load } = await setup();
    service.hold("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    const later = await load();
    later.openChannel(null);
    expect(later.getState().channelDraft).toMatchObject({ of: null, name: "abertura", botIds: [PIPA, IRIS] });
    expect(later.getState().channelActs.get(null)?.status).toBe("sending");
  });

  it("is the one that is there, when the service no longer knows the command and finds the name taken", async () => {
    const { client, clock, service, state } = await setup();
    service.loseNextReply("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    service.forgetAnswers();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().channelActs.get(null)).toMatchObject({ status: "done", channelId: madeOf(client)[0]?.channelId });
    expect(madeOf(client)).toHaveLength(1);
  });

  it("is not one of the same name with other bots, which another device made meanwhile", async () => {
    const { client, clock, service, state } = await setup();
    service.hold("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    service.asks({ type: "makeChannel", spaceId: SPACE, name: "abertura", botIds: [PIPA, SOL] });
    service.letGo();
    await clock.settle();
    expect(madeOf(client)).toHaveLength(1);
    expect(state().channelActs.get(null)).toMatchObject({ status: "failed", refusal: "nameTaken" });
  });

  it("is lost with nothing when the owner leaves the page after it was made", async () => {
    const { client, clock, state } = await setup();
    fill(client);
    client.saveChannel();
    await clock.settle();
    expect(client.leaveChannel(null)).toBe(false);
    expect(state().channelActs.get(null)?.status).toBe("done");
  });

  it("is kept by the browser only until the service refuses it", async () => {
    const { client, clock, service, kept, load } = await setup();
    service.refuseNext("invalid", "makeChannel");
    fill(client);
    client.saveChannel();
    expect(kept.read()).toContain("abertura");
    await clock.settle();
    expect(kept.read()).toBeNull();
    await load();
    expect(service.received("makeChannel")).toHaveLength(1);
  });

  it("is forgotten by the browser of a device that was removed", async () => {
    const { client, clock, service, kept } = await setup();
    service.hold("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    expect(kept.read()).toContain("abertura");
    service.dropConnections("deviceRemoved");
    await clock.settle();
    expect(kept.read()).toBeNull();
  });

  it.each(["nameTaken", "tooMany", "notFound", "invalid", "notOffered"] as const)("stays filled in when the service answers %s, and the next change clears it", async (reason) => {
    const { client, clock, service, state } = await setup();
    service.refuseNext(reason, "makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    expect(state().channelActs.get(null)).toMatchObject({ status: "failed", refusal: reason });
    expect(state().channelDraft).toMatchObject({ name: "abertura", botIds: [PIPA, IRIS] });
    client.changeChannel((draft) => ({ ...draft, name: "outra" }));
    expect(state().channelActs.size).toBe(0);
    expect(client.saveChannel()).toBe(true);
  });

  it("loses a bot that left the space while it was filled in", async () => {
    const { client, clock, service, state } = await setup();
    fill(client);
    service.removeBot(PIPA);
    await clock.settle();
    expect(state().channelDraft?.botIds).toEqual([IRIS]);
  });

  it("is refused to a service that came back older, which could not read the command", async () => {
    const { client, clock, service, kept } = await setup();
    service.hold("makeChannel");
    fill(client);
    client.saveChannel();
    await clock.settle();
    client.stop();
    const older = new MockService(scenario("busy"), { schedule: () => {}, version: 4 });
    const later = new FoldClient(older.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5, newChannel: kept });
    running.add(later);
    later.start();
    await clock.settle();
    expect(older.received("makeChannel")).toHaveLength(0);
    expect(later.getState().channelActs.get(null)).toMatchObject({ status: "failed", refusal: "notOffered" });
  });
});

describe("a channel the owner changes", () => {
  it("is told only of what changed", async () => {
    const { client, clock, service, state } = await setup();
    client.openChannel(SITE);
    client.changeChannel((draft) => ({ ...draft, name: "sítio" }));
    client.saveChannel();
    await clock.settle();
    expect(service.received("editChannel")).toEqual([{ type: "editChannel", channelId: SITE, name: "sítio" }]);
    expect(state().channelActs.get(SITE)?.status).toBe("done");
    expect(of(client, SITE)).toMatchObject({ name: "sítio", botIds: [VEGA, OTO] });
    client.endChannelAct(SITE);
    client.openChannel(SITE);
    client.changeChannel((draft) => toggled(draft, PIPA));
    client.saveChannel();
    await clock.settle();
    expect(service.received("editChannel").at(-1)).toEqual({ type: "editChannel", channelId: SITE, botIds: [VEGA, OTO, PIPA] });
  });

  it("is changed once when the answer is lost", async () => {
    const { client, clock, service, state } = await setup();
    service.loseNextReply("editChannel");
    client.openChannel(SITE);
    client.changeChannel((draft) => ({ ...draft, name: "sítio" }));
    client.saveChannel();
    await clock.settle();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().channelActs.get(SITE)?.status).toBe("done");
    expect(idsOf(service, "editChannel").size).toBe(1);
  });

  it("is refused to a service that came back older, which could not read the command", async () => {
    const clock = new Clock();
    const first = new MockService(scenario("busy"), { schedule: () => {}, abilities: ABILITIES });
    const older = new MockService(scenario("busy"), { schedule: () => {}, version: 4 });
    let now = first;
    const client = new FoldClient({ connect: (...asked) => now.transport.connect(...asked) }, { setTimer: clock.setTimer, now: clock.now, random: () => 0.5 });
    running.add(client);
    client.start();
    await clock.settle();
    first.hold("editChannel");
    client.openChannel(SITE);
    client.changeChannel((draft) => ({ ...draft, name: "sítio" }));
    client.saveChannel();
    await clock.settle();
    now = older;
    first.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(client.getState().serviceVersion).toBe(4);
    expect(older.received("editChannel")).toHaveLength(0);
    expect(client.getState().channelActs.get(SITE)).toMatchObject({ status: "failed", refusal: "notOffered" });
  });

  it("follows another device in what the owner did not touch", async () => {
    const { client, clock, service, state } = await setup();
    client.openChannel(SITE);
    client.changeChannel((draft) => toggled(draft, PIPA));
    const now = of(client, SITE);
    if (now === undefined) throw new Error("no channel");
    service.emit({ type: "channelChanged", channel: { ...now, name: "páginas", botIds: [VEGA, OTO, JADE] } });
    await clock.settle();
    expect(state().channelDraft).toMatchObject({ name: "páginas", botIds: [VEGA, OTO, PIPA] });
  });

  it("goes back to what it was, and says whether leaving loses something", async () => {
    const { client, state } = await setup();
    client.openChannel(SITE);
    expect(client.leaveChannel(SITE)).toBe(false);
    client.openChannel(SITE);
    client.changeChannel((draft) => ({ ...draft, name: "outro" }));
    client.resetChannel();
    expect(state().channelDraft).toMatchObject({ name: "site" });
    client.changeChannel((draft) => ({ ...draft, name: "outro" }));
    expect(client.leaveChannel(SITE)).toBe(true);
    expect(state().channelDraft).toBeNull();
    client.openChannel(SITE);
    expect(state().channelDraft).toMatchObject({ name: "site" });
  });

  it("is none of a bot's own, and none that is not there", async () => {
    const { client, state } = await setup();
    client.openChannel(channelOf(PIPA));
    expect(state().channelDraft).toBeNull();
    client.openChannel(ChannelId("channel-none"));
    expect(state().channelDraft).toBeNull();
  });
});

describe("a channel the owner removes", () => {
  it("goes with its conversation, and its bots stay", async () => {
    const { client, clock, service, state } = await setup();
    const release = client.show(SITE);
    await clock.settle();
    expect(state().histories.has(SITE)).toBe(true);
    client.removeChannel(SITE);
    client.removeChannel(SITE);
    await clock.settle();
    expect(service.received("removeChannel")).toHaveLength(1);
    expect(state().channelActs.get(SITE)).toMatchObject({ status: "done", name: "site" });
    expect(of(client, SITE)).toBeUndefined();
    expect([state().histories.has(SITE), state().recent.includes(SITE)]).toEqual([false, false]);
    expect(state().bots.some((b) => b.botId === VEGA)).toBe(true);
    release();
  });

  it("is over when the service no longer finds it", async () => {
    const { client, clock, service, state } = await setup();
    service.refuseNext("notFound", "removeChannel");
    client.removeChannel(SITE);
    await clock.settle();
    expect(state().channelActs.get(SITE)?.status).toBe("done");
  });

  it("does not wait for a connection: it would happen long after the owner asked", async () => {
    const { client, clock, service, state } = await setup();
    service.refuseConnections(true);
    service.dropConnections();
    await clock.settle();
    client.removeChannel(SITE);
    expect(state().channelActs.get(SITE)).toMatchObject({ status: "failed", refusal: "noAnswer" });
    service.refuseConnections(false);
    await clock.advance(60_000);
    expect(service.received("removeChannel")).toHaveLength(0);
    expect(of(client, SITE)).toBeDefined();
  });

  it("is found out from the next state when the answer is lost, whether it happened or not", async () => {
    const { client, clock, service, state } = await setup();
    service.loseNextReply("removeChannel");
    client.removeChannel(SITE);
    await clock.settle();
    await clock.advance(RECONNECT_FIRST_MS);
    expect(state().channelActs.get(SITE)?.status).toBe("done");
    service.hold("removeChannel");
    client.removeChannel(RELEASE);
    await clock.settle();
    service.dropConnections();
    await clock.settle();
    await clock.advance(10 * RECONNECT_FIRST_MS);
    expect(state().channelActs.get(RELEASE)).toMatchObject({ status: "failed", refusal: "noAnswer" });
    expect(service.received("removeChannel").filter((c) => c.channelId === RELEASE)).toHaveLength(1);
  });

  it("ends what its bots asked and wrote there, before it goes", async () => {
    const { client, clock, service, state } = await setup();
    const ask = scenario("busy").requests[0];
    if (ask === undefined) throw new Error("no request");
    service.ask({ ...ask, requestId: "request-in-site" as typeof ask.requestId, channelId: SITE, botId: VEGA });
    await clock.settle();
    expect(state().requests.some((r) => r.channelId === SITE)).toBe(true);
    client.removeChannel(SITE);
    await clock.settle();
    expect(state().requests.some((r) => r.channelId === SITE)).toBe(false);
    expect(state().ended.at(-1)?.resolution).toEqual({ by: "taskCancelled" });
  });
});

describe("the mock service", () => {
  it.each([
    ["a name that is taken", { name: "Versao", botIds: [PIPA, IRIS] }, "nameTaken"],
    ["one bot", { name: "abertura", botIds: [PIPA] }, "invalid"],
    ["a bot twice", { name: "abertura", botIds: [PIPA, PIPA] }, "invalid"],
    ["no name", { name: " ", botIds: [PIPA, IRIS] }, "invalid"],
    ["a bot that is not there", { name: "abertura", botIds: [PIPA, BotId("bot-none")] }, "notFound"],
  ])("refuses %s, as the contract says", async (_, { name, botIds }, reason) => {
    const { service, clock } = await setup();
    const refused = service.asks({ type: "makeChannel", spaceId: SPACE, name, botIds });
    await clock.settle();
    expect(refused).toMatchObject({ type: "commandRejected", reason });
  });

  it("refuses an edit that says nothing, and what is about a bot's own conversation", async () => {
    const { service } = await setup();
    expect(service.asks({ type: "editChannel", channelId: SITE })).toMatchObject({ reason: "invalid" });
    expect(service.asks({ type: "editChannel", channelId: channelOf(PIPA), name: "pipa" })).toMatchObject({ reason: "invalid" });
    expect(service.asks({ type: "removeChannel", channelId: channelOf(PIPA) })).toMatchObject({ reason: "invalid" });
    expect(service.asks({ type: "removeChannel", channelId: ChannelId("channel-none") })).toMatchObject({ reason: "notFound" });
  });
});
