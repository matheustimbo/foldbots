#!/usr/bin/env node
// Writes lib/text/plain.g.dart: the characters that Unicode takes for a plain letter, digit, point, colon or slash
// (NFKC), such as a full-width "h". Dart's core does not normalize text, and this is all of it that a link's words
// need. Usage: node tool/plain.mjs
import { writeFileSync } from "node:fs";

const alone = [];
const joined = [];
for (let code = 0x80; code < 0x110000; code++) {
  if (code >= 0xd800 && code < 0xe000) continue;
  const letter = String.fromCodePoint(code);
  const plain = letter.normalize("NFKC");
  if (plain === letter.normalize("NFC") || !/[A-Za-z0-9:/.]/.test(plain)) continue;
  if (plain.length > 1) {
    joined.push([code, plain]);
    continue;
  }
  const last = alone.at(-1);
  const to = plain.charCodeAt(0);
  if (last !== undefined && last.from + last.count === code && last.to + last.count === to) last.count++;
  else alone.push({ from: code, count: 1, to });
}
const hex = (n) => `0x${n.toString(16)}`;
const rows = (items) => (items.join(", ").match(/.{1,110}(?:,|$) ?/g) ?? []).map((row) => `  ${row.trim()}`).join("\n");
const text = (plain) => `'${[...plain].map((c) => (/[ -~]/.test(c) && !"'\\$".includes(c) ? c : `\\u{${c.codePointAt(0).toString(16)}}`)).join("")}'`;
writeFileSync(
  new URL("../lib/text/plain.g.dart", import.meta.url),
  `// Written by tool/plain.mjs from Unicode ${process.versions.unicode}. Do not edit.
// dart format off

/// Runs of characters that are each one plain character: the first, how many, and what the first is.
const plainRuns = [
${rows(alone.map(({ from, count, to }) => `${hex(from)}, ${count}, ${hex(to)}`))},
];

/// Characters that are several plain ones.
const plainJoined = {
${rows(joined.map(([code, plain]) => `${hex(code)}: ${text(plain)}`))},
};
`,
);
console.log(`${alone.length} runs, ${joined.length} that are several`);
