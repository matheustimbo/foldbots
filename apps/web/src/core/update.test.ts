// @vitest-environment node
// Updates: what the owner is told and can ask for, and the client against the mock service of version 6.
import { Timestamp, UpdateNoticeId, UpdateRunId, decodeAbility, decodeBotActivity, decodeUpdate, type Bot, type Update } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import cases from "../../../../crates/client-contract/cases.json" with { type: "json" };
import { Clock } from "../../mock/clock.ts";
import { scenario } from "../../mock/scenario.ts";
import { MockService, type MockOptions } from "../../mock/service.ts";
import { ELSEWHERE, HERE, NEWER, OFFER, RUNNING, TABLET, updateNames, updateOf, type UpdateName, type UpdateSeed } from "../../mock/update.ts";
import { FoldClient, RECONNECT_MAX_MS, type ClientOptions } from "./client.ts";
import { awaitsAnswer, initialState, type ClientState } from "./model.ts";
import { CHANGE_LATE_MS, LOOK_AGAIN_MS, START_LASTS_MS, atWork, canUpdate, hasNewPage, isChanging, noUpdate, noticesBehind, ownEnd, shownNotice, updatePresses, updateView, whoOf, withUpdate } from "./update.ts";

const NOW = new Date("2026-12-28T14:20:00Z");
const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
});

/** A page open on a service with these updates. `at` moves the hands of both. */
async function open(of: UpdateName | UpdateSeed, options: MockOptions & { readonly client?: ClientOptions } = {}) {
  const clock = new Clock();
  const { client: clientOptions, ...rest } = options;
  const service = new MockService(scenario("ordinary", NOW), { schedule: () => {}, now: () => new Date(NOW.getTime() + clock.now()), update: typeof of === "string" ? updateOf(of, NOW) : of, ...rest });
  const client = new FoldClient(service.transport, { setTimer: clock.setTimer, now: clock.now, random: () => 1 - Number.EPSILON, ...clientOptions });
  running.add(client);
  client.start();
  await clock.settle();
  const { updater } = service;
  const view = (goesOn = false) => updateView(client.getState().update, goesOn);
  /** The service is taken away, and the client noticed. */
  const cut = async () => {
    service.refuseConnections(true);
    service.dropConnections();
    await clock.settle();
  };
  /** Leaves the update under way, as the button does. */
  const leaves = () => {
    const runId = client.getState().update.now?.run?.runId;
    if (runId !== undefined) client.leaveUpdate(runId);
  };
  const back = async (wait = 2 * RECONNECT_MAX_MS) => {
    service.refuseConnections(false);
    await clock.advance(wait);
  };
  return { clock, service, updater, client, view, cut, back, leaves, state: () => client.getState(), looks: () => service.received("lookForUpdate").length };
}

describe("the contract's own cases", () => {
  it.each(cases.updatePages)("$about", ({ abilities, update, then }) => {
    const held = update === undefined ? noUpdate : withUpdate(noUpdate, decodeUpdate(update), Timestamp("2026-12-28T14:20:00Z"), 0);
    const known = abilities.map((a) => decodeAbility(a)).filter((a) => typeof a === "string");
    const state: ClientState = { ...initialState, serviceVersion: update === undefined ? 5 : 6, abilities: new Set(known), update: held };
    expect(updatePresses(state)).toEqual(then);
  });

  it.each(cases.botsAtWork)("$about", ({ activities, then }) => {
    const { working, waiting } = atWork(activities.map((a) => ({ activity: decodeBotActivity(a) }) as Bot));
    expect({ working: working.length, waiting: waiting.length }).toEqual(then);
  });
});

describe("a service that does not update from the app", () => {
  it.each<[string, MockOptions]>([
    ["of version 6 without the ability", { abilities: ["makeBots"], version: 6 }],
    ["of version 5, whatever its list says", { version: 5, abilities: ["makeBots", "updates"] }],
    ["of version 4", { version: 4 }],
    ["of version 2", { version: 2 }],
  ])("%s gets no command of updates", async (_, options) => {
    const { client, clock, service, state } = await open("offer", options);
    client.showUpdate();
    client.lookForUpdate();
    client.startUpdate(OFFER);
    client.leaveUpdate(UpdateRunId("update_run_1"));
    client.dismissUpdateNotice(UpdateNoticeId("update_notice_1"));
    await clock.advance(LOOK_AGAIN_MS);
    expect(canUpdate(state())).toBe(false);
    expect(service.commands.map((c) => c.command.type).filter((t) => /update/i.test(t))).toEqual([]);
    expect(state().status).toBe("live");
  });
});

describe("a look for a newer version", () => {
  it("begins as the page opens, and not before", async () => {
    const { client, clock, updater, view, looks } = await open("finds");
    await clock.advance(5 * LOOK_AGAIN_MS);
    expect(looks()).toBe(0);
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(1);
    expect(view()).toEqual({ is: "looking" });
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "offer", offer: { offerId: OFFER } });
  });

  it("is made once a minute at most, and one asked for earlier asks nobody", async () => {
    const { client, clock, looks } = await open("current");
    const close = client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(0); // the last one ended five seconds ago
    expect(client.lookForUpdate()).toBe(false);
    close();
    client.showUpdate();
    await clock.advance(LOOK_AGAIN_MS - 5_000 - 1);
    expect(client.lookForUpdate()).toBe(false);
    expect(looks()).toBe(0);
    await clock.advance(1);
    expect(client.lookForUpdate()).toBe(true);
    await clock.settle();
    expect(looks()).toBe(1);
  });

  it("does not begin again by itself while the page stays open", async () => {
    const { client, clock, updater, looks } = await open("finds");
    client.showUpdate();
    await clock.settle();
    updater.next();
    await clock.advance(10 * LOOK_AGAIN_MS);
    expect(looks()).toBe(1);
  });

  it("that the connection cut short is made again on the next one", async () => {
    const { client, clock, service, cut, back, looks } = await open("finds");
    service.hold("lookForUpdate");
    client.showUpdate();
    await clock.settle();
    await cut();
    expect(awaitsAnswer(client.getState())).toBe(false);
    service.loseHeld();
    await back();
    expect(looks()).toBe(2);
  });

  it("is not made for a page that closed before there was a connection", async () => {
    const { client, clock, cut, back, looks } = await open("finds");
    await cut();
    client.showUpdate()();
    await back();
    await clock.settle();
    expect(looks()).toBe(0);
  });

  it("says that the owner's computer did not answer, and lets them ask again", async () => {
    const { client, clock, service, view, looks } = await open("lookSilent");
    service.loseComputer(true);
    client.showUpdate();
    await clock.settle();
    expect(view()).toEqual({ is: "lookFailed", computer: true });
    service.loseComputer(false);
    expect(client.lookForUpdate()).toBe(true);
    await clock.settle();
    expect(looks()).toBe(2);
    expect(view()).toEqual({ is: "looking" });
  });

  it("that failed keeps the offer of before", async () => {
    const { client, clock, updater, view } = await open({ ...updateOf("offer", NOW), look: { at: Timestamp("2026-12-28T10:00:00Z"), failed: false }, finds: "noAnswer" });
    client.showUpdate();
    await clock.settle();
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "offer", lookFailed: true });
  });
});

describe("an update", () => {
  it("goes from the offer to the change, says it is changing while the service is away, and comes back on another version", async () => {
    const { client, clock, updater, view, state, back } = await open("offer");
    client.showUpdate();
    client.startUpdate(OFFER);
    await clock.settle();
    expect(view()).toEqual({ is: "preparing", step: 1 });
    updater.next();
    await clock.settle();
    expect(view()).toEqual({ is: "preparing", step: 2 });
    updater.next();
    await clock.settle();
    expect(state().status).toBe("offline");
    expect(isChanging(state())).toBe(true);
    expect(view()).toEqual({ is: "changing", late: false });
    expect(hasNewPage(state().update)).toBe(false);
    updater.next();
    await back();
    expect(state().status).toBe("live");
    expect(isChanging(state())).toBe(false);
    expect(hasNewPage(state().update)).toBe(true);
    expect(ownEnd(state())).toBeNull();
  });

  it("is not said to change when the connection is lost before the service said so", async () => {
    for (const name of ["offer", "fetching", "building", "looking"] as const) {
      const { cut, state } = await open(name);
      await cut();
      expect(isChanging(state()), name).toBe(false);
    }
  });

  it("takes longer than it should after twelve minutes, from what the service said and then by the page's own clock", async () => {
    const { client, clock, updater, view } = await open("offer");
    client.startUpdate(OFFER);
    await clock.settle();
    updater.next();
    updater.next();
    await clock.settle();
    await clock.advance(CHANGE_LATE_MS - 1);
    expect(view()).toEqual({ is: "changing", late: false });
    await clock.advance(1);
    expect(view()).toEqual({ is: "changing", late: true });
    // One that a page finds already old says so at once.
    const old = await open("late");
    expect(old.view()).toEqual({ is: "changing", late: true });
  });

  it("starts nothing for an offer that is gone, and tells of the new one", async () => {
    const { client, clock, service, updater, view, state } = await open("offer");
    client.showUpdate();
    await clock.settle();
    service.hold("startUpdate");
    client.startUpdate(OFFER);
    await clock.settle();
    updater.offer({ offerId: NEWER, madeAt: Timestamp("2026-12-28T14:19:00Z"), changes: [], moreChanges: 0 });
    service.letGo();
    await clock.settle();
    expect(state().update.asked).toMatchObject({ status: "failed", refusal: "offerGone" });
    expect(view()).toMatchObject({ is: "offer", offer: { offerId: NEWER } });
    client.startUpdate(OFFER);
    await clock.settle();
    expect(service.received("startUpdate")).toHaveLength(1); // what the owner saw is not what there is
  });

  it("started from two devices is brought once, and this one is told who began it", async () => {
    const { client, clock, service, updater, state, view } = await open("offer");
    service.hold("startUpdate");
    client.startUpdate(OFFER);
    await clock.settle();
    updater.start(ELSEWHERE);
    service.letGo();
    await clock.settle();
    expect(state().update.asked).toMatchObject({ refusal: "updateOpen" });
    expect(view()).toEqual({ is: "preparing", step: 1 });
    expect(whoOf(state().update.now?.run?.by, state().clientId)).toEqual({ device: "Notebook" });
  });

  it("whose start lost its answer is not started twice, and goes again on the next connection", async () => {
    const { client, clock, service, state, back, view } = await open("offer");
    service.loseNextReply("startUpdate");
    client.startUpdate(OFFER);
    await clock.settle();
    await back(1_000);
    expect(service.received("startUpdate")).toHaveLength(2);
    expect(new Set(service.commands.filter((c) => c.command.type === "startUpdate").map((c) => c.commandId)).size).toBe(1);
    expect(state().update.asked).toMatchObject({ status: "accepted" });
    expect(view()).toEqual({ is: "preparing", step: 1 });
  });

  it("does not begin long after the owner said yes", async () => {
    const { client, clock, service, cut, back, state, view } = await open("offer");
    service.hold("startUpdate");
    client.startUpdate(OFFER);
    await clock.settle();
    await cut();
    service.loseHeld();
    await clock.advance(START_LASTS_MS);
    await back();
    expect(service.received("startUpdate")).toHaveLength(1);
    expect(state().update.asked).toMatchObject({ status: "failed", refusal: "computerUnreachable" });
    expect(awaitsAnswer(state())).toBe(false);
    expect(view()).toMatchObject({ is: "offer" });
  });

  it("is not asked for again of a service that came back older", async () => {
    const { clock, service, cut, state, leaves } = await open("building");
    service.hold("leaveUpdate");
    leaves();
    await clock.settle();
    await cut();
    const older = new MockService(scenario("ordinary", NOW), { schedule: () => {}, version: 5 });
    Object.assign(service.transport, older.transport);
    await clock.advance(2 * RECONNECT_MAX_MS);
    expect(state().serviceVersion).toBe(5);
    expect(older.received("leaveUpdate")).toEqual([]);
    expect(awaitsAnswer(state())).toBe(false);
    expect(state().update.now).toBeNull();
  });

  it("is left with one press, and says so until the owner goes on or the page closes", async () => {
    const { client, clock, service, updater, view, leaves, looks } = await open("building");
    const close = client.showUpdate();
    service.hold("leaveUpdate");
    leaves();
    await clock.settle();
    expect(view()).toEqual({ is: "leaving" }); // from the press on
    service.letGo();
    await clock.settle();
    expect(view()).toEqual({ is: "leaving" });
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "left", left: { by: { clientId: HERE.clientId } } });
    client.passLeft();
    expect(view()).toMatchObject({ is: "offer" });
    expect(looks()).toBe(0);
    close();
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(1);
  });

  it("that is left on another device, or at the computer, is told of here with who left it", async () => {
    for (const [device, who] of [[TABLET, { device: "Tablet da cozinha" }], [null, "computer"]] as const) {
      const { client, clock, updater, view, state } = await open("building");
      client.showUpdate();
      updater.leave(device);
      await clock.settle();
      expect(view()).toEqual({ is: "leaving" });
      updater.next();
      await clock.settle();
      expect(view()).toMatchObject({ is: "left" });
      expect(whoOf(state().update.now?.left?.by, state().clientId)).toEqual(who);
    }
  });

  it("that was left is still told of to who opens the page after, before any look", async () => {
    let kept: readonly UpdateRunId[] = [];
    const options = { client: { update: { arrived: false, read: () => kept, write: (seen: readonly UpdateRunId[]) => void (kept = seen) } } };
    const { client, clock, view, looks } = await open("leftElsewhere", options);
    const close = client.showUpdate();
    await clock.settle();
    expect([looks(), view()?.is]).toEqual([0, "left"]);
    close();
    client.showUpdate();
    await clock.settle();
    expect([looks(), view()?.is]).toEqual([1, "looking"]);
    // A page loaded again knows that the owner saw it.
    const again = await open("leftElsewhere", options);
    again.client.showUpdate();
    await again.clock.settle();
    expect(again.looks()).toBe(1);
  });

  it("goes on being left when the connection is lost meanwhile", async () => {
    const { client, clock, service, updater, view, back, leaves } = await open("building");
    client.showUpdate();
    service.loseNextReply("leaveUpdate");
    leaves();
    await clock.settle();
    await back(1_000);
    expect(service.received("leaveUpdate")).toHaveLength(2);
    expect(client.getState().update.asked).toMatchObject({ status: "accepted" });
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "left" });
  });

  it("is not left once the version changes", async () => {
    const { clock, service, updater, state, view, leaves } = await open("building");
    service.hold("leaveUpdate");
    leaves();
    await clock.settle();
    service.refuseNext("updateChanging", "leaveUpdate");
    service.letGo();
    await clock.settle();
    expect(state().update.asked).toMatchObject({ status: "failed", refusal: "updateChanging" });
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "changing" });
  });

  it("is left by its run, so a press meant for one before leaves nothing", async () => {
    const { client, clock, service, updater, state, view } = await open("building");
    const before = state().update.now?.run?.runId ?? UpdateRunId("");
    updater.fail("cannotBuild");
    updater.start(HERE);
    await clock.settle();
    client.leaveUpdate(before);
    await clock.settle();
    expect(service.received("leaveUpdate")).toEqual([]);
    expect(view()).toEqual({ is: "preparing", step: 1 });
    // One that was on its way is no leaving of the new one either.
    client.leaveUpdate(state().update.now?.run?.runId ?? before);
    await clock.settle();
    updater.next();
    updater.start(HERE);
    await clock.settle();
    expect(view()).toEqual({ is: "preparing", step: 1 });
  });

  it("that was left hides neither the failure before it nor that this device did not read it", async () => {
    const { client, clock, updater, view, state } = await open("failedNoRoom");
    updater.start(TABLET);
    updater.leave(TABLET);
    updater.next();
    await clock.settle();
    expect(ownEnd(state())).toBe("failed");
    client.showUpdate();
    await clock.settle();
    expect(view()).toMatchObject({ is: "left" });
    expect(ownEnd(state())).toBe("failed"); // not on screen yet
    client.passLeft();
    await clock.settle();
    expect(view()).toEqual({ is: "failed", problem: "noRoom" });
    expect(ownEnd(state())).toBeNull();
  });

  it("that failed says why, also after a look, until the owner goes on", async () => {
    const { client, clock, updater, view, state } = await open("offer");
    const close = client.showUpdate();
    client.startUpdate(OFFER);
    await clock.settle();
    updater.fail("noRoom");
    await clock.settle();
    expect(view()).toEqual({ is: "failed", problem: "noRoom" });
    expect(view(true)).toMatchObject({ is: "offer" });
    close();
    await clock.advance(LOOK_AGAIN_MS);
    client.showUpdate();
    await clock.settle();
    expect(view()).toEqual({ is: "looking" });
    updater.next();
    await clock.settle();
    expect(view()).toEqual({ is: "failed", problem: "noRoom" });
    expect(ownEnd(state())).toBeNull(); // the owner saw it here
  });

  it("that failed three times is brought at the computer", async () => {
    const { client, clock, updater, view } = await open("offer");
    client.showUpdate();
    for (let i = 0; i < 3; i++) {
      client.startUpdate(OFFER);
      await clock.settle();
      updater.fail("cannotBuild");
      await clock.settle();
    }
    expect(view()).toEqual({ is: "failedThreeTimes" });
  });

  it("that asks something at the computer is brought there from then on", async () => {
    const { client, clock, updater, view, state } = await open("offer");
    client.startUpdate(OFFER);
    await clock.settle();
    updater.fail("needsComputer");
    await clock.settle();
    expect(state().update.now?.offer?.needsComputer).toBe("needsAnswer");
    expect(view()).toMatchObject({ is: "needsComputer", offer: { offerId: OFFER } });
    client.startUpdate(OFFER);
    expect(state().update.asked).toMatchObject({ status: "accepted" }); // the first one, and no other
  });

  it.each<[UpdateName, object]>([
    ["failedUnknown", { is: "failed", problem: { raw: "x-heat" } }],
    ["historyChanged", { is: "historyChanged" }],
    ["historyFound", { is: "historyChanged" }],
    ["failedThreeTimes", { is: "failedThreeTimes" }],
    ["leaving", { is: "leaving" }],
    ["wentBack", { is: "wentBack" }],
    ["endedUnknown", { is: "ended" }],
    ["computer", { is: "needsComputer" }],
    ["computerUnknown", { is: "needsComputer" }],
    ["unknownPhase", { is: "underWay" }],
    ["neverLooked", { is: "neverLooked" }],
    ["noAnswer", { is: "lookFailed", computer: false }],
    ["current", { is: "current" }],
  ])("%s is told apart", async (name, expected) => {
    const { view } = await open(name);
    expect(view()).toMatchObject(expected);
  });

  it("that went back is said once a look did not take its place", async () => {
    const { client, clock, updater, view } = await open("wentBack");
    client.lookForUpdate();
    await clock.settle();
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "offer" }); // once is not three times
  });
});

describe("how the owner's own update ended", () => {
  const kept = (...seen: readonly UpdateRunId[]) => {
    const store = { seen };
    return { store, client: { update: { arrived: false, read: () => store.seen, write: (runs: readonly UpdateRunId[]) => void (store.seen = runs) } } };
  };
  const SEED_RUN = UpdateRunId("update_run_seed");

  it("is known to the device that began it, also after its page loaded again, until it was read, and to no other", async () => {
    const { client, clock, updater, state } = await open("offer");
    client.startUpdate(OFFER);
    await clock.settle();
    updater.fail("noRoom");
    await clock.settle();
    expect(ownEnd(state())).toBe("failed");
    expect(ownEnd((await open("failedNoRoom")).state())).toBe("failed");
    expect(ownEnd((await open("failedNoRoom", { client: kept(SEED_RUN).client })).state())).toBeNull();
    expect(ownEnd((await open("failedNoRoom", { client: kept(UpdateRunId("update_run_before")).client })).state())).toBe("failed");
    expect(ownEnd((await open("failedElsewhere")).state())).toBeNull();
  });

  it("is not hidden either from a device that did not begin it, by the look that opening the page makes", async () => {
    const seed = updateOf("wentBack", NOW);
    const mine = kept();
    const { client, clock, view, looks, state } = await open({ ...seed, ...(seed.last && { last: { ...seed.last, run: { ...seed.last.run, by: { clientId: ELSEWHERE.clientId, deviceName: "Notebook" } } } }) }, { client: mine.client });
    expect(ownEnd(state())).toBeNull();
    const close = client.showUpdate();
    await clock.settle();
    expect([looks(), view()?.is, mine.store.seen]).toEqual([0, "wentBack", [SEED_RUN]]);
    close();
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(1);
  });

  it("is on the page that says why, also when another device looked meanwhile", async () => {
    const { client, clock, updater, state, view } = await open("wentBack");
    updater.look();
    updater.next();
    await clock.settle();
    expect(ownEnd(state())).toBe("wentBack");
    client.showUpdate();
    await clock.settle();
    expect(view()).toEqual({ is: "wentBack" });
    await clock.advance(LOOK_AGAIN_MS);
    client.lookForUpdate();
    await clock.settle();
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "offer" });
  });

  it("is not taken off the page by the look that opening makes", async () => {
    const mine = kept();
    const { client, clock, view, looks } = await open("wentBack", { client: mine.client });
    const close = client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(0);
    expect(view()).toEqual({ is: "wentBack" });
    expect(mine.store.seen).toEqual([SEED_RUN]);
    close();
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(1);
  });

  it("is not taken off the page either when this build does not know how it ended", async () => {
    const mine = kept();
    const { client, clock, view, looks, state } = await open("endedUnknown", { client: mine.client });
    expect(ownEnd(state())).toBeNull(); // and the app has no sentence for a strip
    client.showUpdate();
    await clock.settle();
    expect([looks(), view()]).toEqual([0, { is: "ended" }]);
    expect(mine.store.seen).toEqual([SEED_RUN]);
  });

  it("needs no word when it went well: the page says which version it is of", async () => {
    const mine = kept();
    const seed: UpdateSeed = { running: { versionId: RUNNING, madeAt: Timestamp("2026-12-28T12:00:00Z") }, phase: "idle", since: Timestamp("2026-12-28T14:00:00Z"), last: { run: { runId: SEED_RUN, by: { clientId: HERE.clientId, deviceName: HERE.name }, at: Timestamp("2026-12-28T13:50:00Z") }, offerId: OFFER, result: "updated", at: Timestamp("2026-12-28T14:00:00Z") } };
    const { client, clock, view, looks, state } = await open(seed, { client: { update: { ...mine.client.update, arrived: true } } });
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(0);
    expect(view()).toEqual({ is: "done" });
    client.knowArrival();
    expect(state().update.arrived).toBe(false);
  });
});

describe("the notices of updates", () => {
  const notice = (of: typeof ELSEWHERE, n: number) => ({ noticeId: UpdateNoticeId(`update_notice_${n}`), clientId: of.clientId, deviceName: of.name, at: Timestamp(`2026-12-28T13:0${n}:00Z`), offerId: OFFER });
  const shownTo = (state: ClientState) => shownNotice(state.update, state.clientId);

  it("of another device is dismissed by its id", async () => {
    const { client, clock, service, state } = await open("notice");
    const shown = shownTo(state());
    expect(shown?.deviceName).toBe("Notebook");
    client.dismissUpdateNotice(UpdateNoticeId("update_notice_of_before"));
    if (shown !== null) client.dismissUpdateNotice(shown.noticeId);
    if (shown !== null) client.dismissUpdateNotice(shown.noticeId);
    await clock.settle();
    expect(service.received("dismissUpdateNotice")).toHaveLength(1);
    expect(shownTo(state())).toBeNull();
  });

  it("of this device is not shown to it, and it cannot dismiss it", async () => {
    const { client, clock, service, state } = await open("offer");
    client.startUpdate(OFFER);
    await clock.settle();
    const [own] = state().update.now?.notices ?? [];
    expect(own?.clientId).toBe(HERE.clientId);
    expect(shownTo(state())).toBeNull();
    client.dismissUpdateNotice(own?.noticeId ?? UpdateNoticeId(""));
    await clock.settle();
    expect(service.received("dismissUpdateNotice")).toEqual([]);
  });

  it("of another device is not held back by an older one of this device, and is dismissed", async () => {
    const { client, clock, state } = await open({ ...updateOf("offer", NOW), notices: [notice(HERE, 1), notice(TABLET, 2), notice(ELSEWHERE, 3)] });
    for (const name of ["Tablet da cozinha", "Notebook"]) {
      const shown = shownTo(state());
      expect(shown?.deviceName).toBe(name);
      if (shown !== null) client.dismissUpdateNotice(shown.noticeId);
      await clock.settle();
    }
    expect(shownTo(state())).toBeNull();
    expect(state().update.now?.notices).toHaveLength(1);
  });

  it("are counted only as far as they will be shown here", async () => {
    const behind = async (...notices: ReturnType<typeof notice>[]) => {
      const { update, clientId } = (await open({ ...updateOf("offer", NOW), notices })).state();
      return noticesBehind(update, clientId);
    };
    expect(await behind(notice(ELSEWHERE, 1), notice(TABLET, 2))).toBe(1);
    expect(await behind(notice(ELSEWHERE, 1), notice(HERE, 2))).toBe(0); // `waiting` counts it, and it never comes
    expect(await behind(notice(HERE, 1), notice(TABLET, 2))).toBe(0);
  });
});

it("a service of an unknown phase that then ends is followed as any other", async () => {
  const { updater, clock, view } = await open("unknownPhase");
  updater.fail("interrupted");
  await clock.settle();
  expect(view()).toMatchObject({ is: "failed", problem: "interrupted" });
});

describe("the mock keeps the times as the recorded runs do", () => {
  const newestEnd = ({ last, left }: Update) => left?.at ?? last?.at;

  it.each(updateNames)("in the state %s", async (name) => {
    const { now } = (await open(name)).state().update;
    if (now === null) return;
    const ended = newestEnd(now);
    if (now.phase === "idle" && ended !== undefined && (now.look === undefined || now.look.at < ended)) expect(now.since).toBe(ended);
    if (now.run !== undefined) expect(now.run.at <= now.since).toBe(true);
  });

  it("idle begins at the end before it, and each phase after the one before, also with a clock that stands still", async () => {
    const { updater } = await open("offer");
    const times: string[] = [];
    const next = (does: () => void) => {
      does();
      times.push(updater.update.since);
      if (updater.update.phase === "idle") expect(updater.update.since).toBe(newestEnd(updater.update));
    };
    next(() => updater.start(HERE));
    expect(updater.update.run?.at).toBe(updater.update.since);
    next(() => updater.next());
    next(() => updater.fail("cannotBuild"));
    next(() => updater.start(HERE));
    next(() => updater.leave(HERE));
    next(() => updater.next());
    next(() => updater.start(HERE));
    next(() => updater.next());
    next(() => updater.change());
    next(() => updater.comeBack("wentBack"));
    expect(times).toEqual([...new Set(times)].sort());
  });
});
