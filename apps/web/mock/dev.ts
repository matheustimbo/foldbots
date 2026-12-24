// The development entry of the mock. `?scenario=<name>` picks one of scenario.ts; the default is
// the return after time away. `?refuse=<reason>` makes the service reject the owner's first
// message or answer with that reason. `?full` starts with the space full. `?offline` loses the connection
// a moment after the page has the space. `?brief` makes the notice of what happened as short as it gets.
// `?entry=<name>` is how this device stands at the door, one of `ENTRIES` below. Those of a link go with the
// address of one, `/pair?entry=<name>#CCCCCCCCCCCCCCCCCCCCCC`: 22 times the letter C.
// `?devices=<name>` is one of the sets of devices.ts, `&this=<device>` says which of them this browser is, and
// `&lasts=<seconds>` how long a link for another one is open. `&address=<url>` is the address the service names for it.
// `?placed=<1 to 3>` has as many bots that another device put in folders of the owner's, and `&moved=<1 or 2>` the first
// one in as many more. `?filled=<bots|conversations>` has
// as many as there can be, and `?long` calls bots by the longest names. `?version=<n>` is the contract version of the
// service, and `?abilities=<one>,<another>` what it does of version 5 and on: without it, all that has a page about bots,
// and updates when `?update` is there.
// Each of the next takes bots by the names of their ids, as `?paused=nilo,vega`: `?paused`, `?removed`, `?folderGone`,
// `?inFile` for those written in a file, `?idle`, and `?waiting` for those with as many messages waiting as there can be.
// `?computerAway` has the computer off, and `?asked=<minutes>` a bot that did not answer the owner since then.
// `?update=<name>` is what a service of version 6 says of updates, one of `updateNames` in update.ts, and `&pace=<ms>` how long
// each part of one takes: without it `mock.service.updater` moves it on. The version that came runs after the page loads again.
// The page's console has the service as `mock`, and `request` makes a request for it:
// `mock.service.ask(mock.request(...))`.
import { BotId, decodeAbility, decodeCommandRejection, type Ability } from "@foldbots/client-contract";
import type { Door } from "../src/core/entry.ts";
import type { BrowserKey } from "../src/core/key.ts";
import type { Transport } from "../src/core/transport.ts";
import { devicesOf, isDeviceSet } from "./devices.ts";
import { asked, filled, having, longNames, withPlaced } from "./making.ts";
import { MOCK_CODE, MockDoor, type MockBrowser } from "./door.ts";
import { request, scenario, scenarioNames } from "./scenario.ts";
import { BOT_ABILITIES, MockService, THIS_CLIENT, type MockOptions } from "./service.ts";
import { ELSEWHERE, PHONE, isUpdateName, updateOf, type UpdateSeed } from "./update.ts";

/** How each one readies the door, and the browser when it is not one that is in. */
const ENTRIES: Readonly<Record<string, (door: MockDoor, key: string, service: MockService) => MockBrowser | undefined>> = {
  notPaired: (door) => door.browser(),
  /** With a browser that keeps nothing. */
  notKept: (door) => door.browser(),
  deviceExpired: (door, key) => left(door, key, "deviceExpired"),
  deviceRemoved: (door, key) => left(door, key, "deviceRemoved"),
  /** A moment after the page has the space. */
  removedLater: (door, _, service) => {
    setTimeout(() => {
      door.leave("deviceRemoved");
      service.dropConnections("deviceRemoved");
    }, 1500);
    return undefined;
  },
  link: (door) => {
    door.link();
    return door.browser();
  },
  /** The service never answers it. */
  linkPending: (door) => {
    door.link();
    door.holdNext("/pair");
    return door.browser();
  },
  alreadyIn: (door) => {
    door.link();
    return undefined;
  },
  linkUnknown: (door) => door.browser(),
  linkExpired: (door) => {
    door.link();
    door.endLinks();
    return door.browser();
  },
  linkUsed: (door) => {
    door.link();
    void door.browser().post("/pair", JSON.stringify({ code: MOCK_CODE, name: "Outro aparelho", key: "o".repeat(22) }), new AbortController().signal);
    return door.browser();
  },
  tooManyDevices: (door) => {
    door.link();
    door.full = true;
    return door.browser();
  },
  tooManyAttempts: (door) => {
    door.guessed = true;
    return door.browser();
  },
  /** A service with no door, as one before version 4. */
  older: (door) => {
    door.answersOnly({ status: 404, body: "" });
    return undefined;
  },
  unreachable: (door, _, service) => {
    service.refuseConnections(true);
    door.answersOnly(null);
    return undefined;
  },
};

function left(door: MockDoor, key: string, why: "deviceRemoved" | "deviceExpired"): MockBrowser {
  const browser = door.browser(key);
  door.leave(why);
  return browser;
}

/** From this width on, in px, the example is seen from a notebook. */
const NOTEBOOK = 840;
const ADDRESS = "https://lume.example";

const UPDATED = "foldbots.mock.updated";

/** What it says of updates: as named, or as it was when the page left to load the version that came. */
function updateSeed(name: string | null, me: string): UpdateSeed | null {
  if (!isUpdateName(name)) return null;
  const kept = sessionStorage.getItem(UPDATED);
  sessionStorage.removeItem(UPDATED);
  return kept === null ? updateOf(name, new Date(), me === "note" ? PHONE : ELSEWHERE) : (JSON.parse(kept) as UpdateSeed);
}

function keepVersion({ updater }: MockService, { running }: UpdateSeed): void {
  window.addEventListener("pagehide", () => {
    if (updater.update.running.versionId !== running.versionId) sessionStorage.setItem(UPDATED, JSON.stringify(updater.update));
  });
}

/** What the service does of version 5 and on. One that is asked for an update is one that updates, unless its abilities are named. */
export function abilitiesOf(params: URLSearchParams): readonly Ability[] {
  return params.get("abilities")?.split(",").map((ability) => decodeAbility(ability)) ?? [...BOT_ABILITIES, ...(params.has("update") ? [decodeAbility("updates")] : [])];
}

export function mockService(params: URLSearchParams, { key, kept }: BrowserKey): { transport: Transport; door: Door; own: BrowserKey; origin: string } {
  const named = scenario(scenarioNames.find((n) => n === params.get("scenario")) ?? "away");
  const full = params.get("filled");
  const more = full === "bots" || full === "conversations" ? filled(named, full) : params.has("long") ? longNames(named) : named;
  const placed = params.has("placed") ? withPlaced(more, Number(params.get("placed")), Number(params.get("moved")), params.get("this") === "blue" ? THIS_CLIENT : undefined) : more;
  const those = (name: string) => (params.get(name)?.split(",") ?? []).map((bot) => BotId(`bot-${bot}`));
  const stood = having(having(placed, those("idle"), { activity: "idle" }), those("inFile"), { madeInFile: true });
  const seed = params.has("asked") ? asked(stood, Number(params.get("asked"))) : stood;
  const version = [2, 3, 4, 5, 6].find((v) => String(v) === params.get("version")) as MockOptions["version"];
  const abilities = abilitiesOf(params);
  const away = seed.away && params.has("brief") ? { ...seed.away, counts: [{ kind: "failures", count: 1 } as const] } : seed.away;
  const set = params.get("devices");
  const me = params.get("this") ?? (window.innerWidth < NOTEBOOK ? "cel" : "note");
  const devices = devicesOf(isDeviceSet(set) ? set : "four", me);
  const lasts = params.get("lasts");
  const address = params.get("address") ?? ADDRESS;
  const door = new MockDoor();
  const updateName = params.get("update");
  const update = updateSeed(updateName, me);
  const pace = params.has("pace") ? Number(params.get("pace")) : null;
  const service = new MockService({ ...seed, away, devices }, { address, onRemoved: () => door.leave("deviceRemoved"), ...(version === undefined ? {} : { version }), abilities, ...(lasts === null ? {} : { linkLastsMs: Number(lasts) * 1000 }), ...(update && { update }), ...(pace !== null && { updatePace: { looking: pace, fetching: pace, building: pace, leaving: pace, changing: pace } }) });
  if (update !== null) keepVersion(service, update);
  const refuse = params.get("refuse");
  // A busy service stays busy past the client's own tries.
  if (refuse !== null) for (let i = 0; i < (refuse === "busy" ? 5 : 1); i++) service.refuseNext(decodeCommandRejection(refuse));
  if (params.has("full")) service.fill(true);
  for (const botId of those("paused")) service.setPaused(botId, true);
  for (const botId of those("removed")) service.removeBot(botId);
  for (const botId of those("folderGone")) service.loseFolder(botId);
  for (const botId of those("waiting")) service.fillQueue(botId);
  if (params.has("computerAway")) service.loseComputer(true);
  if (params.has("offline") || updateName === "changingAway" || updateName === "lateAway") {
    setTimeout(() => {
      service.refuseConnections(true);
      service.dropConnections();
    }, 400);
  }
  const entry = params.get("entry") ?? "";
  const browser = ENTRIES[entry]?.(door, key, service) ?? door.browser(key);
  Object.assign(window, { mock: { service, door, request } });
  return { transport: service.transport, door: browser, own: { key, kept: kept && entry !== "notKept" }, origin: address };
}
