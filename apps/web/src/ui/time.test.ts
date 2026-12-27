// @vitest-environment node
import { Timestamp } from "@foldbots/client-contract";
import { expect, it } from "vitest";
import { addedAt, agoTime, cameIn, cameInAt, dayAdded, dayLabel, lastSeen, minutesLeft, since } from "./time.ts";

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

const local = (month: number, day: number, hour: number, minute = 0, year = 2026) => Timestamp(new Date(year, month - 1, day, hour, minute).toISOString());

it("says when a device came in: the hour today, and then the day", () => {
  expect([local(12, 22, 10, 26), local(11, 5, 14, 10), local(11, 5, 14, 10, 2025)].map((at) => [addedAt(at, now), cameIn(at, now), cameInAt(at, now), dayAdded(at, now)])).toEqual([
    ["hoje, 10:26", "hoje, 10:26", "Às 10:26", "hoje"],
    ["5\u00a0nov, 14:10", "em\u00a05\u00a0nov", "Em 5\u00a0nov, 14:10", "5\u00a0nov"],
    ["5\u00a0nov\u00a02025, 14:10", "em\u00a05\u00a0nov\u00a02025", "Em 5\u00a0nov\u00a02025, 14:10", "5\u00a0nov\u00a02025"],
  ]);
});

it("says when a device was last seen: in use, the hour, the day of the week, the date", () => {
  expect([local(12, 22, 14, 1), local(12, 22, 14), local(12, 22, 9, 40), local(12, 21, 23), local(12, 19, 9), local(12, 18, 9), local(12, 15, 9)].map((at) => lastSeen(at, now))).toEqual([
    null,
    "hoje, 14h",
    "hoje, 9h",
    "ontem",
    "sábado",
    "sexta",
    "15\u00a0dez",
  ]);
});

it("counts what is left in minutes and seconds", () => {
  expect([292, 60, 42, 5, 0].map(minutesLeft)).toEqual(["4:52", "1:00", "0:42", "0:05", "0:00"]);
});
