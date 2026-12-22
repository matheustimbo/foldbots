import { Timestamp } from "@foldbots/client-contract";
import { expect, it } from "vitest";
import { agoTime, dayLabel, since } from "./time.ts";

const now = new Date(2026, 11, 22, 15, 0);
const at = (minutes: number) => Timestamp(new Date(now.getTime() - minutes * 60_000).toISOString());

it("counts the minutes of the last hour, and then says when", () => {
  expect([0, 0.9, 1, 4.8, 59.9, 60, 15 * 60 + 1, 3 * 24 * 60].map((m) => agoTime(at(m), now))).toEqual(["agora", "agora", "há 1 min", "há 4 min", "há 59 min", "14:00", "ontem", "19/12"]);
  // A clock ahead of this one.
  expect(agoTime(at(-5), now)).toBe("agora");
});

it("says how long a wait is in a sentence", () => {
  expect([0, 4, 60, 15 * 60 + 1].map((m) => since(at(m), now))).toEqual(["Espera sua resposta", "Espera sua resposta há 4 min", "Espera sua resposta desde 14:00", "Espera sua resposta desde ontem"]);
});

it("names today and yesterday, and dates the days before", () => {
  expect([0, 15 * 60 + 1, 3 * 24 * 60].map((m) => dayLabel(at(m), now))).toEqual(["Hoje", "Ontem", "19/12"]);
});
