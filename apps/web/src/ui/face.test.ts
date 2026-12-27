// @vitest-environment node
import { decodeServiceFrame, Timestamp, type Bot, type BotActivity, type Look } from "@foldbots/client-contract";
import { parseLook } from "@foldbots/foldies/description";
import { describe, expect, it } from "vitest";
import { BENTO } from "../../mock/scenario.ts";
import { faceOf, lookOf, smallLookOf } from "./face.ts";

const look: Look = { shape: "cat", color: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" };

/** A bot as it arrives in a frame. */
const arrived = (raw: Record<string, unknown>): Bot => {
  const text = JSON.stringify({ seq: "1", at: Timestamp("2026-12-21T10:00:00Z"), event: { type: "botChanged", bot: { botId: BENTO, name: "Bento", role: "", look, pinned: false, activity: "idle", ...raw } } });
  const frame = decodeServiceFrame(text);
  if (!("event" in frame) || frame.event.type !== "botChanged") throw new Error("a botChanged event");
  return frame.event.bot;
};

describe("a bot's look", () => {
  it("is what each part the contract sends draws as now", () => {
    expect(lookOf(look)).toEqual({ version: 2, shape: "ears", paint: "peach", eyes: "round", mouth: "smile", cheek: "spot", temperament: "calm" });
  });

  it("draws every part the contract can send, and keeps shapes and colours apart", () => {
    const parts = {
      shape: ["sprout", "cat", "wave", "flame", "clover", "bolt", "curl"],
      color: ["iris", "peach", "mint", "sky", "leaf", "sun", "pitanga", "sand", "grape", "ice"],
      eyes: ["sparkle", "moon", "star", "seed"],
      mouth: ["smile", "double", "dot", "none"],
      cheek: ["dashes", "freckles", "spot", "heart", "plain"],
      temperament: ["calm", "shy", "lively", "curious"],
    } satisfies { [P in keyof Look]: Extract<Look[P], string>[] };
    const drawn = (part: string, value: string) => lookOf(arrived({ look: { ...look, [part]: value } }).look);
    for (const [part, values] of Object.entries(parts)) {
      for (const value of values) {
        const now = drawn(part, value);
        expect(parseLook(now), `${part} ${value}`).toEqual({ ok: true, look: now });
      }
    }
    expect(new Set(parts.shape.map((s) => drawn("shape", s).shape)).size).toBe(parts.shape.length);
    expect(parts.color.map((c) => drawn("color", c).paint)).toEqual(parts.color);
  });

  it("shows a part it does not know as the plain one, a valid look and the same for every bot", () => {
    const unknown = { shape: "star", color: "gold", eyes: "laser", mouth: "beak", cheek: "scar", temperament: "wild" };
    const drawn = lookOf(arrived({ look: unknown }).look);
    expect(parseLook(drawn)).toEqual({ ok: true, look: drawn });
    expect(lookOf(arrived({ look: unknown, botId: "bot-other" }).look)).toEqual(drawn);
  });

  it("is the same bot without its mouth where it is small", () => {
    expect(smallLookOf(look)).toEqual({ ...lookOf(look), mouth: "none" });
    expect(parseLook(smallLookOf(look))).toEqual({ ok: true, look: smallLookOf(look) });
  });

  it("is the same object while the look is", () => {
    expect(lookOf(look)).toBe(lookOf(look));
    expect(smallLookOf(look)).toBe(smallLookOf(look));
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

