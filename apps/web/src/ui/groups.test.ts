// @vitest-environment node
import { BotId, ChannelId, type Bot, type BotActivity } from "@foldbots/client-contract";
import { describe, expect, it } from "vitest";
import { BENTO, CORAL, PIPA, TEAM, channelOf, scenario, type ScenarioName } from "../../mock/scenario.ts";
import { MockService, type MockSeed } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import type { ClientState } from "../core/model.ts";
import { groupsOf, namesOf } from "./groups.ts";

async function stateOf(name: ScenarioName, seed: (s: MockSeed) => MockSeed = (s) => s): Promise<ClientState> {
  const client = new FoldClient(new MockService(seed(scenario(name)), { schedule: () => {} }).transport);
  client.start();
  while (client.getState().space === null) await new Promise((resolve) => setTimeout(resolve, 1));
  client.stop();
  return client.getState();
}

const doing = (activity: BotActivity, botId = CORAL) => (s: MockSeed): MockSeed => ({ ...s, bots: s.bots.map((b): Bot => (b.botId === botId ? { ...b, activity } : b)) });

/** The channels of each group, in order. */
const places = (state: ClientState) => {
  const { waiting, working, talks } = groupsOf(state);
  return { waiting: waiting.map((r) => r.channel.channelId), working: working.map((r) => r.channel.channelId), talks: talks.map((r) => r.channel.channelId) };
};

describe("the groups of the home", () => {
  it("has each conversation in one group, by what its bot is doing", async () => {
    // Bento asks, Pipa stopped on an error, Coral works.
    expect(places(await stateOf("away"))).toEqual({ waiting: [channelOf(BENTO), channelOf(PIPA)], working: [channelOf(CORAL)], talks: [] });
    // Nobody waits: the newest message first.
    expect(places(await stateOf("ordinary"))).toEqual({ waiting: [], working: [], talks: [channelOf(BENTO), channelOf(PIPA), channelOf(CORAL)] });
  });

  it("takes for work every activity that is one, also one it cannot name, and none that is not", async () => {
    const group = async (activity: BotActivity) => {
      const { waiting, working } = places(await stateOf("ordinary", doing(activity)));
      return waiting.includes(channelOf(CORAL)) ? "waiting" : working.includes(channelOf(CORAL)) ? "working" : "talks";
    };
    const all: Record<string, string> = {};
    for (const activity of ["idle", "thinking", "working", "writing", "awaitingApproval", "asking", "done", "paused", "error", "rateLimited"] satisfies BotActivity[]) all[activity] = await group(activity);
    expect(all).toEqual({ idle: "talks", thinking: "working", working: "working", writing: "working", awaitingApproval: "talks", asking: "talks", done: "talks", paused: "talks", error: "waiting", rateLimited: "working" });
    expect(await group({ raw: "dancing" })).toBe("working");
  });

  it("puts the oldest request first, and each bot that asks in a channel once, with all it asks", async () => {
    const state = await stateOf("pair");
    expect(groupsOf(state).waiting.map((r) => [r.bot.botId, r.requests.length])).toEqual([[BENTO, 2], [PIPA, 0]]);
    const inTeam = await stateOf("requests", (s) => ({ ...s, requests: s.requests.filter((r) => r.botId === BENTO || r.botId === PIPA).map((r) => ({ ...r, channelId: TEAM })) }));
    const rows = groupsOf(inTeam).waiting;
    expect(rows.map((r) => [r.bot.botId, r.channel.channelId])).toEqual([[BENTO, TEAM], [PIPA, TEAM]]);
    // Their own conversations are still there to open.
    expect(places(inTeam).talks).toEqual(expect.arrayContaining([channelOf(BENTO), channelOf(PIPA)]));
    expect(places(inTeam).talks).not.toContain(TEAM);
  });

  it("puts the pinned conversations first, and leaves none out for having no message", async () => {
    const quiet = BotId("bot-quiet");
    const state = await stateOf("ordinary", (s) => ({
      ...s,
      bots: [...s.bots.map((b) => ({ ...b, pinned: b.botId === CORAL })), { ...(s.bots[0] as Bot), botId: quiet, name: "Quieto", pinned: false }],
      channels: [...s.channels, { channelId: ChannelId("channel-quiet"), name: null, botIds: [quiet], unread: 0, readUpTo: null }],
    }));
    expect(places(state).talks).toEqual([channelOf(CORAL), channelOf(BENTO), channelOf(PIPA), "channel-quiet"]);
  });
});

it("names one or two, and from three the first and how many more", () => {
  expect([["Convites"], ["Convites", "Site"], ["Convites", "Site", "Fotos"], ["A", "B", "C", "D"]].map(namesOf)).toEqual(["Convites", "Convites e Site", "Convites e mais 2", "A e mais 3"]);
});
