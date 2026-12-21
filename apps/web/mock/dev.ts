// The development entry of the mock. `?scenario=ordinary` picks the ordinary return home,
// `?scenario=hostile` the bots that choose hostile text; the default is the return after time
// away. `?refuse=<reason>` makes the service refuse the owner's first command with that reason.
import type { CommandRefusal } from "../src/core/gaps.ts";
import type { Transport } from "../src/core/transport.ts";
import { hostileScenario, scenario } from "./scenario.ts";
import { MockService } from "./service.ts";

const refusals: readonly CommandRefusal[] = ["alreadyResolved", "notFound", "invalid", "notAllowed", "busy"];

export function mockTransport(params: URLSearchParams): Transport {
  const name = params.get("scenario");
  const service = new MockService(name === "hostile" ? hostileScenario() : scenario(name === "ordinary" ? "ordinary" : "away"));
  const refuse = refusals.find((r) => r === params.get("refuse"));
  if (refuse !== undefined) service.refuseNext(refuse);
  return service.transport;
}
