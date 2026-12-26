// @vitest-environment node
import { describe, expect, it } from "vitest";
import { abilitiesOf } from "../mock/dev.ts";
import { BOT_ABILITIES } from "../mock/service.ts";

const of = (query: string) => abilitiesOf(new URLSearchParams(query));

describe("the abilities of the service of development", () => {
  it("updates when it is asked for an update, and does all that has a page about bots", () => {
    expect(of("scenario=busy&update=offer")).toEqual([...BOT_ABILITIES, "updates"]);
  });

  it("does not update when no update is asked for", () => {
    expect(of("scenario=busy")).toEqual(BOT_ABILITIES);
  });

  it("does only what is named, with an update or without", () => {
    expect(of("update=offer&abilities=makeBots")).toEqual(["makeBots"]);
    expect(of("abilities=makeBots,updates")).toEqual(["makeBots", "updates"]);
  });
});
