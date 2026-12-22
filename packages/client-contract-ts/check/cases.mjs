// The rules no frame carries, against cases.json: which texts are blank, and which close reasons
// this build knows.
//
//   node check/cases.mjs <cases.json>

import assert from "node:assert/strict";
import fs from "node:fs";
import { decodeCloseReason, isBlank } from "../src/index.ts";

const [file] = process.argv.slice(2);
if (!file) {
  console.error("usage: node check/cases.mjs <cases.json>");
  process.exit(2);
}
const { blank, closeReasons } = JSON.parse(fs.readFileSync(file, "utf8"));
assert.ok(blank.length > 0 && closeReasons.known.length > 0);
for (const { text, blank: want } of blank) assert.equal(isBlank(text), want, JSON.stringify(text));
for (const { reason } of closeReasons.known) assert.equal(decodeCloseReason(reason), reason);
for (const reason of closeReasons.unknown) assert.deepEqual(decodeCloseReason(reason), { raw: reason });
console.log(`   ok: ts agrees on ${blank.length} texts and ${closeReasons.known.length} close reasons`);
