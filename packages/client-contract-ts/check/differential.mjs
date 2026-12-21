// Reads every frame of the differential set with the generated TypeScript and writes whether each
// was taken, for `client-contract differential` to compare with the rule and with Rust.
//
//   node check/differential.mjs <cases.json> <out.json>

import fs from "node:fs";
import * as contract from "../src/index.ts";

const [from, out] = process.argv.slice(2);
if (!from || !out) {
  console.error("usage: node check/differential.mjs <cases.json> <out.json>");
  process.exit(2);
}
const decode = { command: contract.decodeCommandEnvelope, event: contract.decodeServiceFrame, reply: contract.decodeServiceFrame };
const results = {};
for (const { name, envelope, text } of JSON.parse(fs.readFileSync(from, "utf8")).cases) {
  try {
    decode[envelope](text);
    results[name] = "accepted";
  } catch (e) {
    // Only a refusal counts. Any other error is a bug in the decoder and stops the run.
    if (!(e instanceof contract.ContractDecodeError)) throw e;
    results[name] = "rejected";
  }
}
fs.writeFileSync(out, JSON.stringify(results));
