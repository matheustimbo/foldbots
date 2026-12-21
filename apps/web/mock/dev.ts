// The development entry of the mock: `?scenario=ordinary` picks the ordinary return home; the
// default is the return after time away.
import type { Transport } from "../src/core/transport.ts";
import { scenario } from "./scenario.ts";
import { MockService } from "./service.ts";

export function mockTransport(params: URLSearchParams): Transport {
  const service = new MockService(scenario(params.get("scenario") === "ordinary" ? "ordinary" : "away"));
  return service.transport;
}
