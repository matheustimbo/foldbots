// @vitest-environment node
import { decodeAbility, decodeCommand } from "@foldbots/client-contract";
import { expect, it } from "vitest";
import cases from "../../../../crates/client-contract/cases.json";
import { initialState, type KnownAbility } from "./model.ts";
import { takes } from "./offers.ts";

it.each(cases.offers)("$about", ({ version, abilities = [], command, offered }: { version: number; abilities?: string[]; command: unknown; offered: boolean }) => {
  const known = abilities.map((a) => decodeAbility(a)).filter((a): a is KnownAbility => typeof a === "string");
  expect(takes({ ...initialState, serviceVersion: version, abilities: new Set(known) }, decodeCommand(command))).toBe(offered);
});
