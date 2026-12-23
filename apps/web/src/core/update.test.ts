// Updates: what the owner is told and can ask for, and the client against the mock service of version 6.
import { Timestamp, UpdateNoticeId, UpdateOfferId, decodeAbility, decodeBotActivity, decodeUpdate, type Bot, type UpdateNotice } from "@foldbots/client-contract";
import { afterEach, describe, expect, it } from "vitest";
import cases from "../../../../crates/client-contract/cases.json" with { type: "json" };
import { Clock } from "../../mock/clock.ts";
import { scenario } from "../../mock/scenario.ts";
import { MockService, THIS_CLIENT, type MockOptions } from "../../mock/service.ts";
import { ELSEWHERE, NEWER, OFFER, RUNNING, TABLET, updateOf, type UpdateName, type UpdateSeed } from "../../mock/update.ts";
import { FoldClient, RECONNECT_MAX_MS, type ClientOptions } from "./client.ts";
import { awaitsAnswer, initialState, type ClientState } from "./model.ts";
import { CHANGE_LATE_MS, LOOK_AGAIN_MS, START_LASTS_MS, atWork, canUpdate, hasNewPage, isChanging, noUpdate, ofOther, ownEnd, runOf, shownNotice, updatePresses, updateView, withUpdate } from "./update.ts";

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
  const back = async (wait = 2 * RECONNECT_MAX_MS) => {
    service.refuseConnections(false);
    await clock.advance(wait);
  };
  return { clock, service, updater, client, view, cut, back, state: () => client.getState(), looks: () => service.received("lookForUpdate").length };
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
    expect(working.length + waiting.length).toBe(then);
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
    client.showUpdateNotices();
    client.lookForUpdate();
    client.startUpdate(OFFER);
    client.leaveUpdate();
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
    service.letGo();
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
    expect(ownEnd(state().update)).toBeNull();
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
    updater.offer({ offerId: NEWER, madeAt: Timestamp("2026-12-28T14:19:00Z"), changes: [], moreChanges: 0, needsComputer: false });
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
    expect(runOf(state())?.by ?? null).toBe("Notebook");
    expect(state().update.started).toBeNull();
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
    service.letGo();
    await clock.advance(START_LASTS_MS);
    await back();
    expect(service.received("startUpdate")).toHaveLength(1);
    expect(state().update.asked).toMatchObject({ status: "failed", refusal: "computerUnreachable" });
    expect(awaitsAnswer(state())).toBe(false);
    expect(view()).toMatchObject({ is: "offer" });
  });

  it("is not asked for again of a service that came back older", async () => {
    const { client, clock, service, cut, state } = await open("building");
    service.hold("leaveUpdate");
    client.leaveUpdate();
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

  it("is left with one press, and says so until the page closes", async () => {
    const { client, clock, service, view } = await open("building");
    const close = client.showUpdate();
    service.hold("leaveUpdate");
    client.leaveUpdate();
    await clock.settle();
    expect(view()).toEqual({ is: "leaving" });
    service.letGo();
    await clock.settle();
    expect(view()).toEqual({ is: "left" });
    close();
    expect(view()).toMatchObject({ is: "offer" });
  });

  it("goes on being left when the connection is lost meanwhile", async () => {
    const { client, clock, service, view, back } = await open("building");
    client.showUpdate();
    service.loseNextReply("leaveUpdate");
    client.leaveUpdate();
    await clock.settle();
    await back(1_000);
    expect(service.received("leaveUpdate")).toHaveLength(2);
    expect(client.getState().update.asked).toMatchObject({ status: "accepted" });
    expect(view()).toEqual({ is: "left" });
  });

  it("is not left once the version changes", async () => {
    const { client, clock, service, updater, state, view } = await open("building");
    service.hold("leaveUpdate");
    client.leaveUpdate();
    await clock.settle();
    service.refuseNext("updateChanging", "leaveUpdate");
    service.letGo();
    await clock.settle();
    expect(state().update.asked).toMatchObject({ status: "failed", refusal: "updateChanging" });
    updater.next();
    await clock.settle();
    expect(view()).toMatchObject({ is: "changing" });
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
    expect(ownEnd(state().update)).toBeNull(); // the owner saw it here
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

  it.each<[UpdateName, object]>([
    ["failedUnknown", { is: "failed", problem: { raw: "x-heat" } }],
    ["historyChanged", { is: "historyChanged" }],
    ["wentBack", { is: "wentBack" }],
    ["endedUnknown", { is: "ended" }],
    ["computer", { is: "needsComputer" }],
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
    expect(view()).toMatchObject({ is: "needsComputer" });
  });
});

describe("how the owner's own update ended", () => {
  const kept = (started: UpdateOfferId | null = null) => {
    const store = { started };
    return { store, client: { update: { arrived: false, read: () => store.started, write: (s: UpdateOfferId | null) => void (store.started = s) } } };
  };

  it("is known to the device that began it, also after its page loaded again, and to no other", async () => {
    const mine = kept();
    const { client, clock, updater, state } = await open("offer", { client: mine.client });
    client.startUpdate(OFFER);
    await clock.settle();
    updater.fail("noRoom");
    await clock.settle();
    expect(ownEnd(state().update)).toBe("failed");
    expect(mine.store.started).toBe(OFFER);
    const again = await open("failedNoRoom", { client: kept(OFFER).client });
    expect(ownEnd(again.state().update)).toBe("failed");
    const other = await open("failedNoRoom");
    expect(ownEnd(other.state().update)).toBeNull();
  });

  it("is not taken off the page by the look that opening makes", async () => {
    const mine = kept(OFFER);
    const { client, clock, view, looks } = await open("wentBack", { client: mine.client });
    const close = client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(0);
    expect(view()).toEqual({ is: "wentBack" });
    expect(mine.store.started).toBeNull();
    close();
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(1);
  });

  it("is not taken off the page either when this build does not know how it ended", async () => {
    const mine = kept(OFFER);
    const { client, clock, view, looks, state } = await open("endedUnknown", { client: mine.client });
    expect(ownEnd(state().update)).toBeNull(); // and the app has no sentence for a strip
    client.showUpdate();
    await clock.settle();
    expect([looks(), view()]).toEqual([0, { is: "ended" }]);
    expect(mine.store.started).toBeNull();
  });

  it("needs no word when it went well: the page says which version it is of", async () => {
    const mine = kept(OFFER);
    const seed: UpdateSeed = { running: { versionId: RUNNING, madeAt: Timestamp("2026-12-28T12:00:00Z") }, phase: "idle", since: Timestamp("2026-12-28T14:00:00Z"), last: { offerId: OFFER, result: "updated", at: Timestamp("2026-12-28T14:00:00Z") } };
    const { client, clock, view, looks, state } = await open(seed, { client: { update: { ...mine.client.update, arrived: true } } });
    expect(mine.store.started).toBeNull();
    client.showUpdate();
    await clock.settle();
    expect(looks()).toBe(0);
    expect(view()).toEqual({ is: "done" });
    client.knowArrival();
    expect(state().update.arrived).toBe(false);
  });
});

describe("the notices of updates", () => {
  const notice = (client: { clientId: UpdateNotice["clientId"]; name: string }, n: number, minute = n) => ({ noticeId: UpdateNoticeId(`update_notice_${n}`), clientId: client.clientId, deviceName: client.name, at: Timestamp(`2026-12-28T13:0${minute}:00Z`), offerId: OFFER });
  const ME = { clientId: THIS_CLIENT, name: "Este navegador" };

  it("of another device is dismissed by its id", async () => {
    const { client, clock, service, state } = await open("notice");
    const shown = shownNotice(state());
    expect(shown).toMatchObject({ own: false, notice: { deviceName: "Notebook" } });
    client.dismissUpdateNotice(UpdateNoticeId("update_notice_of_before"));
    if (shown !== null) client.dismissUpdateNotice(shown.notice.noticeId);
    if (shown !== null) client.dismissUpdateNotice(shown.notice.noticeId);
    await clock.settle();
    expect(service.received("dismissUpdateNotice")).toHaveLength(1);
    expect(shownNotice(state())).toBeNull();
  });

  it("of this device is not shown to it, and it cannot dismiss it", async () => {
    const { client, clock, service, state } = await open("offer");
    client.startUpdate(OFFER);
    await clock.settle();
    const own = state().update.now?.notice;
    expect(own?.clientId).toBe(THIS_CLIENT);
    expect(shownNotice(state())).toBeNull();
    client.dismissUpdateNotice(own?.noticeId ?? UpdateNoticeId(""));
    await clock.settle();
    expect(service.received("dismissUpdateNotice")).toEqual([]);
  });

  it("that wait behind one of this device are read to the last, page by page, and again when another comes", async () => {
    const seed = { ...updateOf("offer", NOW), notices: [notice(ME, 1), notice(TABLET, 2), notice(ELSEWHERE, 3)] };
    const { client, clock, service, updater, state } = await open(seed);
    client.showUpdateNotices();
    await clock.settle();
    const shown = shownNotice(state());
    expect(shown?.own).toBe(true);
    expect(shown?.behind?.map((n) => n.deviceName)).toEqual(["Tablet da cozinha", "Notebook"]);
    expect(shown && ofOther(shown, THIS_CLIENT)?.deviceName).toBe("Tablet da cozinha");
    const reads = service.received("readUpdateNotices").length;
    expect(reads).toBe(2);
    updater.start({ clientId: ELSEWHERE.clientId, name: "Notebook" });
    await clock.advance(1_000);
    expect(service.received("readUpdateNotices")).toHaveLength(reads); // the same device, the same offer: no other notice
  });

  it("that the service refuses to read are not asked for without end", async () => {
    const { client, clock, service } = await open("noticeBehind");
    for (let i = 0; i < 5; i++) service.refuseNext("notFound", "readUpdateNotices");
    client.showUpdateNotices();
    await clock.advance(LOOK_AGAIN_MS);
    expect(service.received("readUpdateNotices")).toHaveLength(1);
  });

  it("say who began the update under way, and nothing of an older one", async () => {
    const { state } = await open("otherBuilding");
    expect(runOf(state())?.by ?? null).toBe("Notebook");
    // Its notice is of before the last look, and the update under way began at the computer.
    const older = await open({ ...updateOf("building", NOW), notices: [{ ...notice(ELSEWHERE, 1), at: Timestamp("2026-12-28T10:00:00Z") }] });
    expect(runOf(older.state())?.by ?? null).toBeNull();
    const idle = await open("notice");
    expect(runOf(idle.state())?.by ?? null).toBeNull();
  });
});

it("a service of an unknown phase that then ends is followed as any other", async () => {
  const { updater, clock, view } = await open("unknownPhase");
  updater.leave();
  await clock.settle();
  expect(view()).toMatchObject({ is: "offer" });
});
