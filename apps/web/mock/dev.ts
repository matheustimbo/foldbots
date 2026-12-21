// The development entry of the mock. `?scenario=<name>` picks one of scenario.ts; the default is
// the return after time away. `?refuse=<reason>` makes the service reject the owner's first
// message or answer with that reason.
import { decodeCommandRejection } from "@foldbots/client-contract";
import type { Transport } from "../src/core/transport.ts";
import { scenario, scenarioNames } from "./scenario.ts";
import { MockService } from "./service.ts";

export function mockTransport(params: URLSearchParams): Transport {
  const service = new MockService(scenario(scenarioNames.find((n) => n === params.get("scenario")) ?? "away"));
  const refuse = params.get("refuse");
  // A busy service stays busy past the client's own tries.
  if (refuse !== null) for (let i = 0; i < (refuse === "busy" ? 5 : 1); i++) service.refuseNext(decodeCommandRejection(refuse));
  return service.transport;
}
