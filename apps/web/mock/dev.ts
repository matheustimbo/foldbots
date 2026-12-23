// The development entry of the mock. `?scenario=<name>` picks one of scenario.ts; the default is
// the return after time away. `?refuse=<reason>` makes the service reject the owner's first
// message or answer with that reason. `?full` starts with the space full. `?offline` loses the connection
// a moment after the page has the space. `?brief` makes the notice of what happened as short as it gets.
// `?entry=<name>` is how this device stands at the door, one of `ENTRIES` below. Those of a link go with the
// address of one, `/pair?entry=<name>#CCCCCCCCCCCCCCCCCCCCCC`: 22 times the letter C.
// `?devices=<name>` is one of the sets of devices.ts, `&this=<device>` says which of them this browser is, and
// `&lasts=<seconds>` how long a link for another one is open. `&address=<url>` is the address the service names for it.
// The page's console has the service as `mock`, and `request` makes a request for it:
// `mock.service.ask(mock.request(...))`.
import { decodeCommandRejection } from "@foldbots/client-contract";
import type { Door } from "../src/core/entry.ts";
import type { BrowserKey } from "../src/core/key.ts";
import type { Transport } from "../src/core/transport.ts";
import { devicesOf, isDeviceSet } from "./devices.ts";
import { MOCK_CODE, MockDoor, type MockBrowser } from "./door.ts";
import { request, scenario, scenarioNames } from "./scenario.ts";
import { MockService } from "./service.ts";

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

export function mockService(params: URLSearchParams, { key, kept }: BrowserKey): { transport: Transport; door: Door; own: BrowserKey; origin: string } {
  const seed = scenario(scenarioNames.find((n) => n === params.get("scenario")) ?? "away");
  const away = seed.away && params.has("brief") ? { ...seed.away, counts: [{ kind: "failures", count: 1 } as const] } : seed.away;
  const set = params.get("devices");
  const devices = devicesOf(isDeviceSet(set) ? set : "four", params.get("this") ?? (window.innerWidth < NOTEBOOK ? "cel" : "note"));
  const lasts = params.get("lasts");
  const address = params.get("address") ?? ADDRESS;
  const door = new MockDoor();
  const service = new MockService({ ...seed, away, devices }, { address, onRemoved: () => door.leave("deviceRemoved"), ...(lasts === null ? {} : { linkLastsMs: Number(lasts) * 1000 }) });
  const refuse = params.get("refuse");
  // A busy service stays busy past the client's own tries.
  if (refuse !== null) for (let i = 0; i < (refuse === "busy" ? 5 : 1); i++) service.refuseNext(decodeCommandRejection(refuse));
  if (params.has("full")) service.fill(true);
  if (params.has("offline")) {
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
