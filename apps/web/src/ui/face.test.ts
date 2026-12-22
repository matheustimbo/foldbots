import { decodeServiceFrame, Timestamp, type Bot, type BotActivity, type Look } from "@foldbots/client-contract";
import { cheeks, eyeStyles, mouths, paints, parseLook, shapes, temperaments } from "@foldbots/foldies/description";
import { describe, expect, it } from "vitest";
import { BENTO } from "../../mock/scenario.ts";
import { faceOf, lookOf } from "./face.ts";

const look: Look = { shape: "cat", color: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" };

/** A bot as it arrives in a frame. */
const arrived = (raw: Record<string, unknown>): Bot => {
  const text = JSON.stringify({ seq: "1", at: Timestamp("2026-12-21T10:00:00Z"), event: { type: "botChanged", bot: { botId: BENTO, name: "Bento", role: "", look, pinned: false, activity: "idle", ...raw } } });
  const frame = decodeServiceFrame(text);
  if (!("event" in frame) || frame.event.type !== "botChanged") throw new Error("a botChanged event");
  return frame.event.bot;
};

describe("a bot's look", () => {
  it("is the one the contract sends, part by part", () => {
    expect(lookOf(look)).toEqual({ version: 1, shape: "cat", paint: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" });
  });

  it("draws every part of the package's lists that the contract can send", () => {
    const parts = { shape: shapes, color: paints, eyes: eyeStyles, mouth: mouths, cheek: cheeks, temperament: temperaments };
    for (const [part, values] of Object.entries(parts)) {
      for (const value of values) {
        const drawn = lookOf(arrived({ look: { ...look, [part]: value } }).look);
        expect(drawn[part === "color" ? "paint" : (part as "shape")], `${part} ${value}`).toBe(value);
        expect(parseLook(drawn).ok).toBe(true);
      }
    }
  });

  it("shows a part it does not know as the plain one, a valid look and the same for every bot", () => {
    const unknown = { shape: "star", color: "gold", eyes: "laser", mouth: "beak", cheek: "scar", temperament: "wild" };
    const drawn = lookOf(arrived({ look: unknown }).look);
    expect(parseLook(drawn)).toEqual({ ok: true, look: drawn });
    expect(lookOf(arrived({ look: unknown, botId: "bot-other" }).look)).toEqual(drawn);
  });

  it("is the same object while the look is", () => {
    expect(lookOf(look)).toBe(lookOf(look));
  });
});

describe("a bot's activity", () => {
  it("has its own face, one per activity", () => {
    const activities = ["idle", "thinking", "working", "writing", "awaitingApproval", "asking", "done", "paused", "error", "rateLimited"] satisfies BotActivity[];
    expect(activities.map(faceOf)).toEqual(activities);
  });

  it("never shows as idle when this build cannot name it", () => {
    const { activity } = arrived({ activity: "dancing" });
    expect(activity).toEqual({ raw: "dancing" });
    expect(faceOf(activity)).toBe("working");
  });
});

