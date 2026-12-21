import { BotId } from "@foldbots/client-contract";
import { lookToJson, parseLook } from "@foldbots/foldies/description";
import { describe, expect, it } from "vitest";
import type { BotColor } from "../core/gaps.ts";
import { lookOf } from "./face.ts";

describe("a bot's look", () => {
  it("is a valid look in the bot's colour", () => {
    for (const color of ["iris", "peach", "mint", "sky", "leaf", "sun", "pitanga", "sand", "grape", "ice"] satisfies BotColor[]) {
      const look = lookOf(BotId("bot-nilo"), color);
      expect(parseLook(look)).toEqual({ ok: true, look });
      expect(look.paint).toBe(color);
    }
  });

  it("never changes for one bot", () => {
    expect(lookToJson(lookOf(BotId("bot-nilo"), "peach"))).toBe(lookToJson(lookOf(BotId("bot-nilo"), "peach")));
  });

  it("tells bots of one colour apart", () => {
    const looks = new Set(Array.from({ length: 200 }, (_, i) => lookToJson(lookOf(BotId(`bot-${i}`), "mint"))));
    // 2,240 looks per colour: 200 bots drawn at random would share about 9 of them.
    expect(looks.size).toBeGreaterThan(180);
    expect(lookOf(BotId("bot-nilo"), "mint")).not.toEqual(lookOf(BotId("bot-lola"), "mint"));
  });
});
