// The development entry of the mock. `?scenario=<name>` picks one of scenario.ts; the default is
// the return after time away. `?refuse=<reason>` makes the service reject the owner's first
// message or answer with that reason. `?full` starts with the space full. `?offline` loses the connection
// a moment after the page has the space. `?brief` makes the notice of what happened as short as it gets.
// The page's console has the service as `mock`, and `request` makes a request for it:
// `mock.service.ask(mock.request(...))`.
import { decodeCommandRejection } from "@foldbots/client-contract";
import type { Transport } from "../src/core/transport.ts";
import { request, scenario, scenarioNames } from "./scenario.ts";
import { MockService } from "./service.ts";

export function mockTransport(params: URLSearchParams): Transport {
  const seed = scenario(scenarioNames.find((n) => n === params.get("scenario")) ?? "away");
  const away = seed.away && params.has("brief") ? { ...seed.away, counts: [{ kind: "failures", count: 1 } as const] } : seed.away;
  const service = new MockService({ ...seed, away });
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
  Object.assign(window, { mock: { service, request } });
  return service.transport;
}
