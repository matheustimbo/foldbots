// How a device gets in: the client against the mock's door and the mock service, whose bodies and
// frames cross the contract's codec.
import { CommandId, FolderPath, decodePairRequest, decodeSessionRequest, encodeCommandEnvelope, type Command, type EntryRefusal } from "@foldbots/client-contract";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { MOCK_CODE, MockDoor, type MockBrowser } from "../../mock/door.ts";
import { BENTO, CORAL, ROUNDS, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, SPACE, THIS_CLIENT } from "../../mock/service.ts";
import { serveDoor, type DoorServer } from "../../mock/socket-server.mjs";
import { FIRST_LOOK, decodeKept, encodeKept, newDraft, type BotDraft } from "./bots.ts";
import { CONNECT_TIMEOUT_MS, ENTRY_SAID_MS, FoldClient, RECONNECT_FIRST_MS, RECONNECT_MAX_MS } from "./client.ts";
import { httpDoor, judgePair, judgeSession, takeLink, type Barred, type Link } from "./entry.ts";
import { initialState, type ClientState } from "./model.ts";

const KEY = "k".repeat(22);
const SUGGESTED = "Navegador no Linux";
const NAME = "Celular da Ana";
const DM = channelOf(BENTO);
const refused = (why: string) => JSON.stringify({ reason: why });

const running = new Set<FoldClient>();
afterEach(() => {
  for (const client of running) client.stop();
  running.clear();
  window.localStorage.clear();
  window.sessionStorage.clear();
  window.history.replaceState(null, "", "/");
});

interface PageOptions {
  door: MockDoor;
  browser?: MockBrowser;
  key?: string;
  kept?: boolean;
  link?: Link | null;
  service?: MockService;
  clock?: Clock;
  /** What the owner says when asked for a name. Null: nothing yet. */
  says?: string | null;
  inTurn?: <T>(run: () => Promise<T>) => Promise<T>;
  newBot?: Memory;
  newChannel?: Memory;
}

/** What the browser keeps under one name, which a page that loads again finds. */
const memory = (kept: string | null = null) => ({ read: () => kept, write: (text: string | null) => void (kept = text) });
type Memory = ReturnType<typeof memory>;

/** One load of the page, in a browser that other loads may share. */
async function load({ door, browser = door.browser(), key = KEY, kept = true, link = null, service = new MockService(scenario("away"), { schedule: () => {} }), clock = new Clock(), says = NAME, inTurn, newBot, newChannel }: PageOptions) {
  let sockets = 0;
  const transport = {
    connect: (...args: Parameters<typeof service.transport.connect>) => {
      sockets++;
      return service.transport.connect(...args);
    },
  };
  const client = new FoldClient(transport, { setTimer: clock.setTimer, random: () => 1 - Number.EPSILON, ...(newBot && { newBot }), ...(newChannel && { newChannel }), entry: { door: browser, key, kept, name: SUGGESTED, link, ...(inTurn && { inTurn }) } });
  running.add(client);
  const steps: string[] = [];
  client.subscribe(() => {
    const { entry } = client.getState();
    const step = entry === null ? "" : entry.step === "refused" ? `refused ${JSON.stringify(entry.why)}` : entry.step;
    if (step !== (steps.at(-1) ?? "")) steps.push(step);
    if (step === "naming" && says !== null) queueMicrotask(() => client.enter(says));
  });
  client.start();
  await clock.settle();
  return { door, browser, service, clock, client, steps, state: client.getState, sockets: () => sockets, paths: () => browser.asked.map((a) => a.path) };
}

const link = (code: string = MOCK_CODE): Link => ({ code });
const refusal = (why: Barred, lostText = false, others: boolean | null = null): ClientState => ({ ...initialState, status: "offline", entry: { step: "refused", why, lostText, others } });

describe("what an answer says of this device", () => {
  it("only a 401 of /session that gives a reason says that it is not authorised", () => {
    for (const why of ["notPaired", "deviceRemoved", "deviceExpired"]) expect(judgeSession({ status: 401, body: refused(why) })).toEqual({ is: "refused", why });
    expect(judgeSession({ status: 401, body: refused("aReasonOfLater") })).toEqual({ is: "refused", why: { raw: "aReasonOfLater" } });
    // Something else on the way may answer 401 too.
    for (const body of ["", "<html>", "{}"]) expect(judgeSession({ status: 401, body }), body).toEqual({ is: "unknown" });
    // The same words under another status say nothing.
    for (const status of [200, 400, 403, 410, 413, 429, 500, 503]) expect(judgeSession({ status, body: refused("deviceRemoved") }), String(status)).toEqual({ is: "unknown" });
    expect(judgeSession(null)).toEqual({ is: "unknown" });
  });

  it("a 204 is in, a 404 is a service older than the question, and a page of someone else is neither", () => {
    expect(judgeSession({ status: 204, body: "" })).toEqual({ is: "in" });
    expect(judgeSession({ status: 404, body: "there is nothing here" })).toEqual({ is: "older" });
    expect(judgeSession({ status: 200, body: "<!doctype html>" })).toEqual({ is: "unknown" });
  });

  it("a link is refused only by a reason, and used only by the contract's answer", () => {
    expect(judgePair({ status: 200, body: '{"clientId":"client_1"}' })).toEqual({ is: "in" });
    for (const [status, why] of [[404, "linkUnknown"], [410, "linkUsed"], [410, "linkExpired"], [409, "tooManyDevices"], [429, "tooManyAttempts"], [400, "invalid"]] as const) {
      expect(judgePair({ status, body: refused(why) })).toEqual({ is: "refused", why });
    }
    expect(judgePair({ status: 418, body: refused("aReasonOfLater") })).toEqual({ is: "refused", why: { raw: "aReasonOfLater" } });
    for (const answer of [null, { status: 200, body: "<!doctype html>" }, { status: 404, body: "there is nothing here" }, { status: 502, body: "" }]) expect(judgePair(answer)).toEqual({ is: "unknown" });
    // The contract reads these three from the status alone.
    for (const status of [403, 413, 503]) expect(judgePair({ status, body: refused("linkUsed") }), String(status)).toEqual({ is: "unknown" });
  });
});

describe("the link in the address", () => {
  const open = (address: string) => {
    window.history.replaceState({ kept: MOCK_CODE }, "", address);
    return takeLink(window.location, window.history);
  };
  const here = () => window.location.pathname + window.location.search + window.location.hash;

  it("leaves the address and the history entry as it is read, whatever it is", () => {
    for (const code of [MOCK_CODE, "short", "", `${MOCK_CODE}.`, "%20%20"]) {
      const entries = window.history.length;
      expect(open(`/pair#${code}`)).toEqual({ code });
      expect([here(), window.history.state, window.history.length]).toEqual(["/", null, entries]);
    }
  });

  it("is not a conversation's address, nor anything on another page", () => {
    for (const address of ["/#/c/channel-1", "/", "/other#x"]) {
      expect(open(address), address).toBeNull();
      expect(here()).toBe(address);
    }
    // On this path a link pasted over the conversation would change only what follows the `#`, and no page would load to read it.
    expect(open("/pair?a=b#/c/channel-1")).toBeNull();
    expect(here()).toBe("/?a=b#/c/channel-1");
  });
});

describe("a page that loads", () => {
  it("asks with its key, and opens the socket when the device is in", async () => {
    const door = new MockDoor();
    const { browser, state, sockets, steps } = await load({ door, browser: door.browser(KEY) });
    expect(browser.asked.map(({ path, body }) => [path, decodeSessionRequest(body)])).toEqual([["/session", { key: KEY }]]);
    expect([state().status, state().entry, sockets(), steps]).toEqual(["live", null, 1, []]);
  });

  it.each(["notPaired", "deviceRemoved", "deviceExpired"] as const)("that hears %s says so, opens no socket and asks no more", async (why) => {
    const door = new MockDoor();
    const browser = door.browser(why === "notPaired" ? undefined : KEY);
    if (why !== "notPaired") door.leave(why);
    const page = await load({ door, browser });
    expect(page.state()).toEqual(refusal(why));
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.sockets(), page.paths(), page.clock.pending]).toEqual([0, ["/session"], 0]);
  });

  it("is served as before by a service with no /session", async () => {
    const door = new MockDoor();
    door.answersOnly({ status: 404, body: "" });
    const { state, sockets, steps } = await load({ door });
    expect([state().status, sockets(), steps]).toEqual(["live", 1, []]);
  });

  it.each([[400], [403], [405], [413], [500], [503], [200], [null]])("leaves it to the socket when the answer is %s, and never speaks of a link", async (status) => {
    const door = new MockDoor();
    door.answersOnly(status === null ? null : { status, body: "" });
    const service = new MockService(scenario("away"), { schedule: () => {} });
    service.refuseConnections(true);
    const page = await load({ door, service });
    await page.clock.advance(RECONNECT_FIRST_MS / 2);
    expect(page.state()).toMatchObject({ status: "offline", entry: null });
    service.refuseConnections(false);
    await page.clock.advance(RECONNECT_MAX_MS);
    expect([page.state().status, page.steps]).toEqual(["live", []]);
  });

  it("that hears nothing asks again at once when the owner says so, and not more than once", async () => {
    const door = new MockDoor();
    door.answersOnly(null);
    const service = new MockService(scenario("away"), { schedule: () => {} });
    service.refuseConnections(true);
    const page = await load({ door, browser: door.browser(KEY), service });
    expect([page.state().status, page.paths().length]).toEqual(["offline", 1]);
    page.client.tryAgain();
    page.client.tryAgain();
    await page.clock.settle();
    expect(page.paths()).toHaveLength(2);
    door.answersOnly();
    service.refuseConnections(false);
    page.client.tryAgain();
    await page.clock.settle();
    expect([page.state().status, page.sockets()]).toEqual(["live", 3]);
    page.client.tryAgain();
    expect(page.state().status).toBe("live");
  });

  it("does not wait for ever for an answer", async () => {
    const door = new MockDoor();
    const answer = door.holdNext("/session");
    const { clock, state, sockets } = await load({ door, browser: door.browser(KEY) });
    expect([state().status, sockets()]).toEqual(["connecting", 0]);
    await clock.advance(CONNECT_TIMEOUT_MS);
    expect([state().status, sockets()]).toEqual(["live", 1]);
    answer();
  });

  it("that is stopped while it asks opens nothing", async () => {
    const door = new MockDoor();
    const answer = door.holdNext("/session");
    const { client, clock, sockets } = await load({ door, browser: door.browser(KEY) });
    client.stop();
    answer();
    await clock.advance(RECONNECT_MAX_MS);
    expect([sockets(), clock.pending]).toEqual([0, 0]);
  });
});

// Two computers can be behind one address, one after the other, as at the end of a tunnel: what is kept under that
// address is then of the first.
describe("what was asked for before the page loaded", () => {
  const asked = (id: string, command: Command) => ({ text: JSON.stringify(encodeCommandEnvelope({ commandId: CommandId(id), command })), clientId: THIS_CLIENT });
  const draft: BotDraft = { ...newDraft("quick", () => 0.5), name: "Nuno", job: "Contratos", touched: true };
  const botAsked = () =>
    memory(encodeKept({ draft, asked: asked("asked-bot", { type: "makeBot", spaceId: SPACE, name: "Nuno", job: "Contratos", look: FIRST_LOOK, folder: { kind: "use", path: FolderPath("contratos") }, acts: "directly", publishes: "asksToSend", strength: "strongest" }) }));
  const channelAsked = () => memory(JSON.stringify({ version: 1, asked: asked("asked-channel", { type: "makeChannel", spaceId: SPACE, name: "abertura", botIds: [BENTO, CORAL] }) }));
  const service = () => new MockService(scenario("away"), { schedule: () => {}, abilities: ["makeBots", "existingFolders", "channels"] });

  it("a bot, with its folder, is not sent to the service that a link lets this device into, and what was filled in stays", async () => {
    const door = new MockDoor();
    const newBot = botAsked();
    const page = await load({ door, link: link(door.link()), service: service(), newBot });
    expect([page.state().status, page.steps.slice(0, 2)]).toEqual(["live", ["naming", "pairing"]]);
    expect(page.service.received("makeBot")).toEqual([]);
    expect(page.state().making).toBeNull();
    expect(page.state().draft).toMatchObject({ name: "Nuno", job: "Contratos" });
    expect(decodeKept(newBot.read())).toMatchObject({ draft: { name: "Nuno", job: "Contratos" }, asked: null });
  });

  it("a channel is not sent to the service that a link lets this device into, and is kept no more", async () => {
    const door = new MockDoor();
    const newChannel = channelAsked();
    const page = await load({ door, link: link(door.link()), service: service(), newChannel });
    expect(page.state().status).toBe("live");
    expect(page.service.received("makeChannel")).toEqual([]);
    expect(page.state().channelActs.size).toBe(0);
    expect(newChannel.read()).toBeNull();
  });

  it("is no longer kept once the service refused this device, before the owner names it", async () => {
    const door = new MockDoor();
    const [newBot, newChannel] = [botAsked(), channelAsked()];
    const page = await load({ door, link: link(door.link()), service: service(), newBot, newChannel, says: null });
    expect(page.state().entry?.step).toBe("naming");
    expect([decodeKept(newBot.read()).asked, newChannel.read(), page.state().pending.size]).toEqual([null, null, 0]);
  });

  it.each([false, true])("goes to the service that this device is still in (with a link: %s)", async (hasLink) => {
    const door = new MockDoor();
    const page = await load({ door, browser: door.browser(KEY), link: hasLink ? link(door.link()) : null, service: service(), newBot: botAsked(), newChannel: channelAsked() });
    expect([page.service.received("makeBot").length, page.service.received("makeChannel").length]).toEqual([1, 1]);
  });
});

describe("a connection that ends", () => {
  it("is asked about when it failed before it opened, and not when it had opened", async () => {
    const door = new MockDoor();
    const { service, clock, paths, state } = await load({ door, browser: door.browser(KEY) });
    service.dropConnections();
    await clock.advance(RECONNECT_FIRST_MS);
    expect([state().status, paths()]).toEqual(["live", ["/session"]]);
    service.refuseConnections(true);
    service.dropConnections();
    await clock.advance(2 * RECONNECT_FIRST_MS);
    expect([state().status, paths()]).toEqual(["offline", ["/session"]]);
    service.refuseConnections(false);
    await clock.advance(4 * RECONNECT_FIRST_MS);
    expect([state().status, paths()]).toEqual(["live", ["/session", "/session"]]);
  });

  it.each(["notPaired", "deviceRemoved", "deviceExpired"] as const)("and is not let in again (%s) drops all it held", async (why) => {
    const door = new MockDoor();
    const browser = door.browser(KEY);
    const page = await load({ door, browser });
    expect(page.state().space).not.toBeNull();
    page.service.refuseConnections(true);
    page.service.dropConnections();
    if (why === "notPaired") door.answersOnly({ status: 401, body: refused(why) });
    else door.leave(why);
    await page.clock.advance(4 * RECONNECT_FIRST_MS);
    expect(page.state()).toEqual(refusal(why));
    page.service.refuseConnections(false);
    const opened = page.sockets();
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.sockets(), page.clock.pending]).toEqual([opened, 0]);
  });

  it("with deviceRemoved drops all it held and what was on its way, and stops", async () => {
    const door = new MockDoor();
    const page = await load({ door, browser: door.browser(KEY) });
    const release = page.client.show(DM);
    await page.clock.settle();
    expect(page.state().histories.size).toBe(1);
    page.service.goSilent(true);
    page.client.postMessage(DM, "não chegou a sair");
    page.service.goSilent(false);
    page.service.dropConnections("deviceRemoved");
    expect(page.state()).toEqual(refusal("deviceRemoved", true, false));
    release();
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.state(), page.sockets(), page.paths(), page.clock.pending]).toEqual([refusal("deviceRemoved", true, false), 1, ["/session"], 0]);
  });

  it("with deviceRemoved says that a text was lost only when there was one", async () => {
    const door = new MockDoor();
    const lost = async (happens: (page: Awaited<ReturnType<typeof load>>) => unknown) => {
      const page = await load({ door, browser: door.browser(KEY) });
      await happens(page);
      page.service.dropConnections("deviceRemoved");
      return page.state().entry;
    };
    const said = (lostText: boolean) => ({ step: "refused", why: "deviceRemoved", lostText, others: false });
    expect(await lost(() => null)).toEqual(said(false));
    // The service has this one.
    const arrives = async ({ client, clock }: Awaited<ReturnType<typeof load>>) => {
      client.postMessage(DM, "chegou");
      await clock.settle();
    };
    expect(await lost(arrives)).toEqual(said(false));
    expect(await lost(({ client }) => client.holdsUnsent(() => true))).toEqual(said(true));
    expect(await lost(({ client }) => client.holdsUnsent(() => true)())).toEqual(said(false));
  });

  it("knows whether another device was in only while it had the list as it is now", async () => {
    const others = async (more: boolean, byDoor: boolean, version: 3 | 4 = 4) => {
      const door = new MockDoor();
      const service = new MockService(scenario("busy"), { schedule: () => {}, version });
      const page = await load({ door, browser: door.browser(KEY), service });
      if (more) service.letIn("Outro");
      await page.clock.settle();
      door.leave("deviceRemoved");
      if (byDoor) service.refuseConnections(true);
      service.dropConnections(byDoor ? undefined : "deviceRemoved");
      await page.clock.advance(4 * RECONNECT_FIRST_MS);
      const { entry } = page.state();
      return entry?.step === "refused" ? entry.others : entry;
    };
    expect([await others(true, false), await others(false, false)]).toEqual([true, false]);
    expect([await others(true, true), await others(false, true)], "it was away meanwhile").toEqual([null, null]);
    expect(await others(false, false, 3), "the service has no list").toBeNull();

    const door = new MockDoor();
    const page = await load({ door, browser: door.browser(KEY) });
    page.service.goSilent(true);
    page.service.dropConnections();
    await page.clock.advance(2 * RECONNECT_FIRST_MS);
    expect(page.sockets()).toBe(2);
    page.service.dropConnections("deviceRemoved");
    expect(page.state().entry, "the list is still the one of the connection before").toMatchObject({ why: "deviceRemoved", others: null });
  });

  it("says that an answer on its way was lost when it was one of the owner's own, whichever way it ends", async () => {
    const lost = async (reply: "words" | "none", taken: boolean, byDoor: boolean) => {
      const door = new MockDoor();
      const service = new MockService(scenario("busy"), { schedule: () => {} });
      const page = await load({ door, browser: door.browser(KEY), service });
      page.client.showRequest(ROUNDS);
      await page.clock.settle();
      service.goSilent(!taken);
      expect(page.client.answer(ROUNDS, reply === "none" ? { answer: "dismiss" } : { answer: "reply", replies: [{ chosen: [], ownWords: "Três vezes" }] })).toBe(true);
      await page.clock.settle();
      service.goSilent(false);
      door.leave("deviceRemoved");
      if (byDoor) service.refuseConnections(true);
      service.dropConnections(byDoor ? undefined : "deviceRemoved");
      await page.clock.advance(4 * RECONNECT_FIRST_MS);
      const { entry } = page.state();
      return entry?.step === "refused" ? entry.lostText : entry;
    };
    expect([await lost("words", false, false), await lost("words", false, true)]).toEqual([true, true]);
    expect([await lost("words", true, false), await lost("none", false, false)], "the service has it, or it had no text").toEqual([false, false]);
  });

  it("with deviceRemoved forgets what was shown, for whoever starts it again", async () => {
    const door = new MockDoor();
    const { service, client, clock, state } = await load({ door, browser: door.browser(KEY) });
    client.show(DM);
    await clock.settle();
    service.dropConnections("deviceRemoved");
    const before = service.commands.length;
    client.start();
    await clock.settle();
    expect([state().status, state().histories.size]).toEqual(["live", 0]);
    expect(service.commands.slice(before).map(({ command }) => command.type)).toEqual(["hello", "readState"]);
  });

  it("with an answer of 401 from something else keeps what it held, and goes on", async () => {
    const door = new MockDoor();
    const { service, client, clock, state } = await load({ door, browser: door.browser(KEY) });
    client.holdsUnsent(() => true);
    service.refuseConnections(true);
    service.dropConnections();
    door.answersOnly({ status: 401, body: "<!doctype html>" });
    await clock.advance(4 * RECONNECT_FIRST_MS);
    expect(state()).toMatchObject({ entry: null, space: { name: "Lume" } });
    service.refuseConnections(false);
    door.answersOnly();
    await clock.advance(RECONNECT_MAX_MS);
    expect(state()).toMatchObject({ status: "live", entry: null });
  });

  it("with any other reason keeps what it held", async () => {
    const door = new MockDoor();
    const { service, state } = await load({ door, browser: door.browser(KEY) });
    service.dropConnections("goingAway");
    expect(state()).toMatchObject({ status: "offline", entry: null, space: { name: "Lume" } });
  });
});

describe("a page opened by a link", () => {
  it("is authorised once, says so by the name it gave, and then shows the space", async () => {
    const door = new MockDoor();
    const page = await load({ door, link: link(door.link()) });
    expect(page.steps).toEqual(["naming", "pairing", "paired"]);
    expect(page.browser.asked.filter((a) => a.path === "/pair").map((a) => decodePairRequest(a.body))).toEqual([{ code: MOCK_CODE, name: NAME, key: KEY }]);
    expect(page.state()).toMatchObject({ status: "live", entry: { step: "paired", name: NAME } });
    await page.clock.advance(ENTRY_SAID_MS);
    expect([page.state().status, page.state().entry, page.sockets()]).toEqual(["live", null, 1]);
  });

  it("waits for the owner to name the device, and uses the link only then", async () => {
    const door = new MockDoor();
    const page = await load({ door, link: link(door.link()), says: null });
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.state().entry, page.paths(), page.sockets(), page.clock.pending]).toEqual([{ step: "naming", name: SUGGESTED }, ["/session"], 0, 0]);
    expect([page.client.enter("  "), page.client.enter(""), page.client.enter("a".repeat(41))]).toEqual([false, false, false]);
    expect(page.state().entry).toEqual({ step: "naming", name: SUGGESTED });
    expect(page.client.enter(" Tablet da cozinha ")).toBe(true);
    expect(page.state().entry).toEqual({ step: "pairing", name: "Tablet da cozinha" });
    expect(page.client.enter("Outro")).toBe(false);
    await page.clock.settle();
    expect(page.browser.asked.filter((a) => a.path === "/pair").map((a) => decodePairRequest(a.body).name)).toEqual(["Tablet da cozinha"]);
    expect(page.state()).toMatchObject({ status: "live", entry: { step: "paired", name: "Tablet da cozinha" } });
  });

  it("does not use the link when another tab let the browser in while the owner thought of a name", async () => {
    const door = new MockDoor();
    const browser = door.browser();
    const code = link(door.link());
    const waits = await load({ door, browser, link: code, says: null });
    await load({ door, browser, link: code });
    waits.client.enter(NAME);
    await waits.clock.settle();
    expect([waits.state().entry, waits.paths().filter((p) => p === "/pair").length, door.devices]).toEqual([{ step: "alreadyIn" }, 1, 1]);
  });

  it("in a browser that is in already says so until the owner goes on", async () => {
    const door = new MockDoor();
    const page = await load({ door, browser: door.browser(KEY), link: link(door.link()) });
    await page.clock.advance(10 * ENTRY_SAID_MS);
    expect(page.state()).toMatchObject({ status: "live", entry: { step: "alreadyIn" } });
    page.client.goOn();
    expect(page.state().entry).toBeNull();
  });

  it.each<["tooManyDevices" | "tooManyAttempts", (door: MockDoor, on: boolean) => void]>([
    ["tooManyDevices", (door, on) => void (door.full = on)],
    ["tooManyAttempts", (door, on) => void (door.guessed = on)],
  ])("that hears %s keeps the link and the name, and the owner tries again with them", async (why, set) => {
    const door = new MockDoor();
    if (why === "tooManyDevices") door.link();
    set(door, true);
    const page = await load({ door, link: link() });
    expect(page.state()).toEqual(refusal(why));
    page.client.tryAgain();
    await page.clock.settle();
    expect(page.state()).toEqual(refusal(why));
    set(door, false);
    door.link();
    page.client.tryAgain();
    expect(page.state().entry).toEqual({ step: "pairing", name: NAME });
    await page.clock.settle();
    expect(page.state()).toMatchObject({ status: "live", entry: { step: "paired", name: NAME } });
  });

  it("has no link to try again after any other answer", async () => {
    const door = new MockDoor();
    const page = await load({ door, link: link() });
    page.client.tryAgain();
    await page.clock.settle();
    expect([page.state(), page.paths()]).toEqual([refusal("linkUnknown"), ["/session", "/session", "/pair"]]);
  });

  it.each(["deviceRemoved", "deviceExpired"] as const)("comes back after %s", async (why) => {
    const door = new MockDoor();
    const browser = door.browser(KEY);
    door.leave(why);
    const { steps, state } = await load({ door, browser, link: link(door.link()) });
    expect([steps, state().status]).toEqual([["naming", "pairing", "paired"], "live"]);
  });

  it("and removed while it says that it got in goes on saying that it was removed", async () => {
    const door = new MockDoor();
    const page = await load({ door, link: link(door.link()) });
    expect(page.state().entry?.step).toBe("paired");
    page.service.dropConnections("deviceRemoved");
    await page.clock.advance(2 * ENTRY_SAID_MS);
    expect([page.state(), page.clock.pending]).toEqual([refusal("deviceRemoved", false, false), 0]);
  });

  it.each<[string, readonly string[], (door: MockDoor) => MockBrowser]>([
    ["the browser is in already", ["/session"], (door) => door.browser(KEY)],
    ["it let the browser in", ["/session", "/session", "/pair", "/session"], (door) => door.browser()],
    [
      "the service is older than links",
      ["/session"],
      (door) => {
        door.answersOnly({ status: 404, body: "" });
        return door.browser(KEY);
      },
    ],
  ])("forgets it when %s", async (_, asked, as) => {
    const door = new MockDoor();
    const code = door.link();
    const page = await load({ door, browser: as(door), link: link(code) });
    expect(page.state().status).toBe("live");
    // The one answer that a link still held would be used for.
    door.answersOnly({ status: 401, body: refused("notPaired") });
    page.service.refuseConnections(true);
    page.service.dropConnections();
    await page.clock.advance(4 * RECONNECT_FIRST_MS);
    expect([page.state(), page.paths()]).toEqual([refusal("notPaired"), [...asked, "/session"]]);
  });

  it("goes on out of turn when the browser refuses it a turn", async () => {
    const door = new MockDoor();
    const page = await load({ door, link: link(door.link()), inTurn: () => Promise.reject(new DOMException("denied", "SecurityError")) });
    expect([page.steps, page.state().status]).toEqual([["naming", "pairing", "paired"], "live"]);
  });

  it("is one device still when the same browser uses another link", async () => {
    const door = new MockDoor();
    await load({ door, link: link(door.link()) });
    // Its cookie is gone, and its key is not.
    const again = await load({ door, link: link(door.link("N".repeat(22))) });
    expect([again.steps, door.devices]).toEqual([["naming", "pairing", "paired"], 1]);
  });

  it("does not use it when the browser is in already", async () => {
    const door = new MockDoor();
    const page = await load({ door, browser: door.browser(KEY), link: link(door.link()) });
    expect([page.steps, page.paths(), page.state().status]).toEqual([["alreadyIn"], ["/session"], "live"]);
    const other = await load({ door, key: "o".repeat(22), link: link() });
    expect(other.steps).toEqual(["naming", "pairing", "paired"]);
  });

  it.each<[EntryRefusal & string, (door: MockDoor) => void]>([
    ["linkUnknown", () => {}],
    [
      "linkUnknown", // one that was good, and the service started again
      (door) => {
        door.link();
        door.restart();
      },
    ],
    [
      "linkExpired",
      (door) => {
        door.link();
        door.endLinks();
      },
    ],
    [
      "linkExpired",
      (door) => {
        door.link();
        door.link("N".repeat(22));
      },
    ],
    [
      "tooManyDevices",
      (door) => {
        door.link();
        door.full = true;
      },
    ],
    [
      "tooManyAttempts",
      (door) => {
        door.guessed = true;
      },
    ],
  ])("hears %s, opens no socket and tries no more", async (why, before) => {
    const door = new MockDoor();
    before(door);
    const page = await load({ door, link: link() });
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.state(), page.sockets(), page.paths(), page.clock.pending]).toEqual([refusal(why), 0, ["/session", "/session", "/pair"], 0]);
  });

  it("another device used hears linkUsed", async () => {
    const door = new MockDoor();
    await load({ door, link: link(door.link()) });
    const late = await load({ door, key: "o".repeat(22), link: link() });
    expect([late.state(), late.sockets(), door.devices]).toEqual([refusal("linkUsed"), 0, 1]);
  });

  it.each(["", "C".repeat(21), "C".repeat(23), `${"C".repeat(21)}!`, `${"C".repeat(21)}%`])("with %j for a code sends it to no one", async (code) => {
    const door = new MockDoor();
    door.link();
    const page = await load({ door, link: link(code) });
    expect([page.state(), page.paths(), page.sockets()]).toEqual([refusal("linkCut"), ["/session"], 0]);
  });

  it("is not used by a tab whose key the browser does not keep", async () => {
    const door = new MockDoor();
    const page = await load({ door, kept: false, link: link(door.link()) });
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.state().entry, page.paths(), page.sockets(), door.devices]).toEqual([{ step: "refused", why: "notKept", lostText: false, others: null }, ["/session"], 0, 0]);
    expect((await load({ door, link: link() })).steps).toEqual(["naming", "pairing", "paired"]);
  });

  it("goes on with a key the browser does not keep when the service is older than links", async () => {
    const door = new MockDoor();
    door.answersOnly({ status: 404, body: "" });
    expect((await load({ door, kept: false })).state()).toMatchObject({ status: "live", entry: null });
  });

  it("whose answer is lost sends the same body again, and is one device", async () => {
    const door = new MockDoor();
    door.link();
    door.loseNext("/pair");
    const page = await load({ door, link: link() });
    expect(page.state()).toMatchObject({ status: "offline", entry: null });
    expect([page.browser.holdsCookie, page.sockets()]).toEqual([false, 0]);
    await page.clock.advance(RECONNECT_FIRST_MS);
    const [first, second, ...more] = page.browser.asked.filter((a) => a.path === "/pair").map((a) => a.body);
    expect([second, more]).toEqual([first, []]);
    expect([page.steps, page.state().status, door.devices]).toEqual([["naming", "pairing", "", "pairing", "paired"], "live", 1]);
  });

  it("whose answer is lost is let in by the same link though a newer one was made", async () => {
    const door = new MockDoor();
    door.link();
    door.loseNext("/pair");
    const page = await load({ door, link: link() });
    door.link("N".repeat(22));
    await page.clock.advance(RECONNECT_FIRST_MS);
    expect([page.state().status, door.devices]).toEqual(["live", 1]);
  });

  it("whose answer is lost, and whose link then ends, hears linkUsed", async () => {
    const door = new MockDoor();
    door.link();
    door.loseNext("/pair");
    const page = await load({ door, link: link() });
    door.endLinks();
    await page.clock.advance(RECONNECT_FIRST_MS);
    expect(page.state()).toEqual(refusal("linkUsed"));
  });

  it("does not say that the link is unused when its own request used it", async () => {
    const door = new MockDoor();
    const browser = door.browser();
    door.link();
    // The cookie came, and the rest of the answer did not.
    const cut: MockBrowser = {
      asked: browser.asked,
      get holdsCookie() {
        return browser.holdsCookie;
      },
      post: async (path, body, signal) => {
        const answer = await browser.post(path, body, signal);
        return path === "/pair" ? { ...answer, body: "" } : answer;
      },
    };
    const page = await load({ door, browser: cut, link: link() });
    await page.clock.advance(RECONNECT_FIRST_MS);
    expect([page.steps, page.paths()]).toEqual([["naming", "pairing", "", "paired"], ["/session", "/session", "/pair", "/session"]]);
  });

  it("keeps it for when the service can say who this is", async () => {
    const door = new MockDoor();
    door.link();
    door.answersOnly({ status: 503, body: "" });
    const page = await load({ door, link: link() });
    expect([page.state().status, page.state().entry, page.paths(), page.sockets()]).toEqual(["offline", null, ["/session"], 0]);
    door.answersOnly();
    await page.clock.advance(RECONNECT_FIRST_MS);
    expect([page.steps, page.state().status]).toEqual([["naming", "pairing", "paired"], "live"]);
  });

  it("goes on without it when the service is older than links", async () => {
    const door = new MockDoor();
    door.answersOnly({ status: 404, body: "" });
    const page = await load({ door, link: link() });
    expect([page.steps, page.paths(), page.state().status]).toEqual([[], ["/session"], "live"]);
  });

  it("that reloads in the middle is asked for the link again, and the same one lets it in", async () => {
    const door = new MockDoor();
    const browser = door.browser();
    door.link();
    const answer = door.holdNext("/pair");
    const first = await load({ door, browser, link: link() });
    expect(first.state().entry).toEqual({ step: "pairing", name: NAME });
    first.client.stop();
    answer();
    const second = await load({ door, browser });
    expect(second.state()).toEqual(refusal("notPaired"));
    const third = await load({ door, browser, link: link() });
    expect([third.steps, third.state().status, door.devices]).toEqual([["naming", "pairing", "paired"], "live", 1]);
  });

  it("in two tabs at once lets the browser in once, and leaves it a cookie that is good", async () => {
    const door = new MockDoor();
    const browser = door.browser();
    door.link();
    let last: Promise<unknown> = Promise.resolve();
    const inTurn = <T>(run: () => Promise<T>): Promise<T> => {
      const mine = last.then(run);
      last = mine;
      return mine;
    };
    // The first tab's answer is slower than the whole of the second's.
    const answer = door.holdNext("/pair");
    const one = await load({ door, browser, link: link(), inTurn });
    const two = await load({ door, browser, link: link(), inTurn });
    expect(two.paths()).toEqual(["/session", "/session", "/pair"]);
    answer();
    await two.clock.settle();
    await two.clock.settle();
    await two.clock.settle();
    expect([one.steps, two.steps, door.devices]).toEqual([["naming", "pairing", "paired"], ["alreadyIn"], 1]);
    expect((await load({ door, browser })).state().status).toBe("live");
  });

  it("in two tabs that take no turns leaves the browser a cookie that is good, whichever answer comes last", async () => {
    const door = new MockDoor();
    const browser = door.browser();
    const code = link(door.link());
    const release = door.holdNext("/pair");
    const first = await load({ door, browser, link: code });
    const second = await load({ door, browser, link: code });
    release(); // the credential that the second tab's took the place of
    await first.clock.settle();
    expect([first.state().status, second.state().status]).toEqual(["live", "live"]);
    expect([(await load({ door, browser })).state().status, door.devices]).toEqual(["live", 1]);
  });

  it("does not say that it got in when the browser keeps no cookie, nor asks for one for ever", async () => {
    const door = new MockDoor();
    door.link();
    const asked: MockBrowser["asked"][number][] = [];
    const forgets: MockBrowser = {
      asked,
      holdsCookie: false,
      post: (path, body, signal) => {
        asked.push({ path, body });
        return door.browser().post(path, body, signal);
      },
    };
    const page = await load({ door, browser: forgets, link: link() });
    await page.clock.advance(10 * RECONNECT_MAX_MS);
    expect([page.steps, page.sockets(), door.devices]).toEqual([["naming", "pairing", 'refused "notKept"'], 0, 1]);
    expect(asked.length).toBeLessThan(12);
  });

  it("and does not hear whether it is in keeps the link, and asks again", async () => {
    const door = new MockDoor();
    const browser = door.browser();
    door.link();
    const release = door.holdNext("/pair");
    const page = await load({ door, browser, link: link() });
    door.answersOnly(null);
    release();
    await page.clock.settle();
    expect(page.state()).toMatchObject({ status: "offline", entry: null });
    door.answersOnly();
    await page.clock.advance(RECONNECT_FIRST_MS);
    expect([page.steps, page.state().status, door.devices]).toEqual([["naming", "pairing", "", "paired"], "live", 1]);
  });

  it("and removed at once says so, and does not try the link again", async () => {
    const door = new MockDoor();
    door.link();
    const browser = door.browser();
    const release = door.holdNext("/pair");
    const page = await load({ door, browser, link: link() });
    door.leave("deviceRemoved");
    release();
    await page.clock.settle();
    expect([page.state(), page.paths()]).toEqual([refusal("deviceRemoved"), ["/session", "/session", "/pair", "/session"]]);
  });

  it("is asked nothing after it was stopped in its turn", async () => {
    const door = new MockDoor();
    const { promise, resolve } = Promise.withResolvers<undefined>();
    const page = await load({ door, link: link(door.link()), inTurn: async (run) => (await promise, run()) });
    page.client.stop();
    resolve(undefined);
    await page.clock.settle();
    expect(page.paths()).toEqual([]);
  });
});

/** All the text a value holds, private fields apart. */
function textOf(value: unknown): string {
  return JSON.stringify(value, (_, v: unknown) => (v instanceof Map || v instanceof Set ? [...v] : typeof v === "bigint" ? String(v) : v));
}

describe("the code and the token", () => {
  const said: unknown[] = [];
  beforeEach(() => {
    said.length = 0;
    for (const method of ["log", "info", "warn", "error", "debug"] as const) vi.spyOn(console, method).mockImplementation((...args: unknown[]) => void said.push(args));
  });

  /** Where `secret` is, of all the places a page can leave it. */
  const found = (secret: string, states: readonly ClientState[], asked: MockBrowser["asked"]) => ({
    address: window.location.href.includes(secret),
    history: textOf(window.history.state).includes(secret),
    localStorage: textOf(Object.entries(window.localStorage)).includes(secret),
    sessionStorage: textOf(Object.entries(window.sessionStorage)).includes(secret),
    model: textOf(states).includes(secret),
    logs: textOf(said).includes(secret),
    requests: asked.filter((a) => a.body.includes(secret)).map((a) => a.path),
  });
  const nowhere = { address: false, history: false, localStorage: false, sessionStorage: false, model: false, logs: false };

  it("are found by this search where they are", () => {
    window.history.replaceState({ a: MOCK_CODE }, "", `/pair#${MOCK_CODE}`);
    window.localStorage.setItem("a", MOCK_CODE);
    window.sessionStorage.setItem(MOCK_CODE, "a");
    console.warn("a", { b: MOCK_CODE });
    const holds = { ...initialState, entry: { step: "paired", name: MOCK_CODE } } as const;
    const inMap = { ...initialState, faded: new Map([[DM, [{ text: MOCK_CODE }]]]) } as unknown as ClientState;
    for (const state of [holds, inMap]) {
      expect(found(MOCK_CODE, [state], [{ path: "/session", body: MOCK_CODE }])).toEqual({ address: true, history: true, localStorage: true, sessionStorage: true, model: true, logs: true, requests: ["/session"] });
    }
  });

  it.each([
    ["let in", 1, (door: MockDoor) => void door.link()],
    ["refused", 1, () => {}],
    [
      "answered late",
      2,
      (door: MockDoor) => {
        door.link();
        door.loseNext("/pair");
      },
    ],
    ["in already", 0, (door: MockDoor) => void door.link()],
    ["not understood", 1, (door: MockDoor) => void door.link()],
  ])("are nowhere but in POST /pair, for a device that is %s", async (how, times, before) => {
    const door = new MockDoor();
    before(door);
    const browser = door.browser(how === "in already" ? KEY : undefined);
    if (how === "not understood") {
      const post = browser.post.bind(browser);
      // A service that gives a page the token it should not.
      Object.assign(browser, { post: async (...args: Parameters<typeof post>) => ({ ...(await post(...args)), ...(args[0] === "/pair" && { status: 200, body: JSON.stringify({ clientId: "client_1", token: "T".repeat(43) }) }) }) });
    }
    window.history.replaceState(null, "", `/pair#${MOCK_CODE}`);
    const taken = takeLink(window.location, window.history);
    const page = await load({ door, browser, link: taken });
    const states = [page.state()];
    page.client.subscribe(() => states.push(page.state()));
    await page.clock.advance(ENTRY_SAID_MS + RECONNECT_MAX_MS);
    expect(found(MOCK_CODE, states, browser.asked)).toEqual({ ...nowhere, requests: Array.from({ length: times }, () => "/pair") });
    for (const token of ["cookie-", "T".repeat(43)]) expect(found(token, states, browser.asked)).toEqual({ ...nowhere, requests: [] });
  });
});

describe("the door of a real service", () => {
  const servers: DoorServer[] = [];
  afterEach(() => Promise.all(servers.splice(0).map((server) => server.close())));
  const serve = async (...answer: Parameters<typeof serveDoor>) => {
    const server = await serveDoor(...answer);
    servers.push(server);
    return server;
  };
  beforeEach(() => {
    // The page's own fetch would not take jsdom's signal, and asks another origin first.
    const { fetch } = globalThis;
    vi.stubGlobal("fetch", (url: URL, init: RequestInit) => fetch(url, { ...init, signal: null }));
  });
  afterEach(() => vi.unstubAllGlobals());
  const post = (address: string, path: "/session" | "/pair", body: string) => httpDoor(address).post(path, body, new AbortController().signal);

  it("is on the host of its socket, and is asked by POST", async () => {
    const { heard, address } = await serve(410, {}, refused("linkUsed"));
    expect(await post(address, "/pair", "a body")).toEqual({ status: 410, body: refused("linkUsed") });
    expect(heard).toEqual([{ method: "POST", path: "/pair", type: "application/json", body: "a body" }]);
  });

  it("is not followed to another place, which would get the code", async () => {
    const other = await serve(200);
    const { address } = await serve(307, { location: other.address.replace("ws", "http") });
    await expect(post(address, "/pair", MOCK_CODE)).rejects.toThrow();
    expect(other.heard).toEqual([]);
  });
});
