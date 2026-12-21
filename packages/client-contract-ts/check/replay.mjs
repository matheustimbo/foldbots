// Replays every recorded sequence with the generated TypeScript and the client rules in
// replay.ts, and fails unless each ends in the state the sequence expects.
//
//   node check/replay.mjs <sequences-dir>

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { replay } from "./replay.ts";

const [dir] = process.argv.slice(2);
if (!dir) {
  console.error("usage: node check/replay.mjs <sequences-dir>");
  process.exit(2);
}
let failed = 0;
for (const file of fs.readdirSync(dir).filter((f) => f.endsWith(".json")).sort()) {
  const { steps, expected } = JSON.parse(fs.readFileSync(path.join(dir, file), "utf8"));
  try {
    assert.deepStrictEqual(JSON.parse(JSON.stringify(replay(steps))), expected);
    console.log(`   ok: ts replays ${file}`);
  } catch (e) {
    failed++;
    console.error(`FAIL ts ${file}: ${e.message}`);
  }
}
process.exit(failed ? 1 : 0);
