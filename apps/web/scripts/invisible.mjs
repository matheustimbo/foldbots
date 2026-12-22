#!/usr/bin/env node
// Writes src/ui/invisible.ts, the characters a reader may not see. The ranges are the ones
// crates/gitferry/src/fold/table.py wrote into crates/broker/src/git/masked.rs from the Unicode
// Character Database, which `mise run unicode-tables` holds to its source. To them this adds the
// assigned characters outside those categories that are drawn as nothing or as empty space.
// Usage: node scripts/invisible.mjs [--check]
// With --check it writes nothing and fails when the file differs from what it would write.
import { readFileSync, writeFileSync } from "node:fs";

const source = "crates/broker/src/git/masked.rs";
const out = new URL("../src/ui/invisible.ts", import.meta.url);
const rust = readFileSync(new URL(`../../../${source}`, import.meta.url), "utf8");

/** Found by their names in UnicodeData.txt 16.0.0. */
const BLANK = [
  [0x2800, "BRAILLE PATTERN BLANK"],
  [0x13441, "EGYPTIAN HIEROGLYPH FULL BLANK"],
  [0x13442, "EGYPTIAN HIEROGLYPH HALF BLANK"],
  [0x16fe4, "KHITAN SMALL SCRIPT FILLER"],
  [0x1d159, "MUSICAL SYMBOL NULL NOTEHEAD"],
];

const version = /UNICODE_VERSION: &str = "([\d.]+)"/.exec(rust)?.[1];
const count = Number(/MASKED_COUNT: u32 = (\d+)/.exec(rust)?.[1]);
const masked = [...rust.matchAll(/\('\\u\{([\da-f]+)\}', '\\u\{([\da-f]+)\}'\)/g)].map(([, a, b]) => [parseInt(a, 16), parseInt(b, 16)]);
const total = masked.reduce((sum, [a, b]) => sum + b - a + 1, 0);
if (version === undefined || total !== count) throw new Error(`${source} does not read as expected: ${total} code points of ${count}, Unicode ${version}`);

const ranges = [...masked];
for (const [point] of BLANK) {
  if (masked.some(([a, b]) => point >= a && point <= b)) throw new Error(`U+${point.toString(16)} is in ${source} already`);
  const last = ranges.at(-1);
  if (last !== undefined && last[1] === point - 1 && !masked.includes(last)) last[1] = point;
  else ranges.push([point, point]);
}
ranges.sort((a, b) => a[0] - b[0]);
const hex = (point) => `\\\\u{${point.toString(16).toUpperCase()}}`;
const pieces = ranges.map(([a, b]) => (a === b ? hex(a) : `${hex(a)}-${hex(b)}`));
const lines = [];
for (let i = 0; i < pieces.length; i += 5) lines.push(`  "${pieces.slice(i, i + 5).join("")}"`);

const text = `// Written by scripts/invisible.mjs from ${source}, Unicode Character
// Database ${version}. Do not edit.

/**
 * The characters a reader may not see, as the inside of a regular expression's class: general
 * categories Cc, Cf, Zl, Zp, Zs but for U+0020, every Default_Ignorable_Code_Point, and
 * ${BLANK.map(([point]) => `U+${point.toString(16).toUpperCase()}`).join(", ")}, which are drawn blank. ${total + BLANK.length} code points.
 */
export const INVISIBLE =
${lines.join(" +\n")};
`;
if (!process.argv.includes("--check")) writeFileSync(out, text);
else if (readFileSync(out, "utf8") !== text) {
  console.error("src/ui/invisible.ts is not what scripts/invisible.mjs writes: run node scripts/invisible.mjs");
  process.exit(1);
}
