// Decodes every recorded fixture with the generated TypeScript, encodes it again, and writes the
// result and the kinds it decoded to, for `client-contract verify` to compare with Rust. Then
// decodes every input of the must-reject corpus and writes whether it was refused.
//
//   node check/roundtrip.mjs <golden-dir> <must-reject-dir> <out-dir>

import fs from "node:fs";
import path from "node:path";
import * as contract from "../src/index.ts";
import { describeCommand, describeEvent } from "./describe.ts";

const [golden, mustReject, out] = process.argv.slice(2);
if (!golden || !mustReject || !out) {
  console.error("usage: node check/roundtrip.mjs <golden-dir> <must-reject-dir> <out-dir>");
  process.exit(2);
}

const envelopes = {
  command: { decode: contract.decodeCommandEnvelope, encode: contract.encodeCommandEnvelope, describe: describeCommand },
  event: { decode: contract.decodeEventEnvelope, encode: contract.encodeEventEnvelope, describe: describeEvent },
};

for (const version of fs.readdirSync(golden).filter((d) => /^v\d+$/.test(d))) {
  const dir = path.join(golden, version);
  const into = path.join(out, version);
  fs.mkdirSync(into, { recursive: true });
  const { fixtures } = JSON.parse(fs.readFileSync(path.join(dir, "manifest.json"), "utf8"));
  const labels = {};
  for (const [name, { envelope }] of Object.entries(fixtures)) {
    const { decode, encode, describe } = envelopes[envelope];
    try {
      const value = decode(JSON.parse(fs.readFileSync(path.join(dir, `${name}.json`), "utf8")));
      labels[name] = describe(value);
      fs.writeFileSync(path.join(into, `${name}.json`), JSON.stringify(encode(value)));
    } catch (e) {
      labels[name] = `error: ${e.message}`;
    }
  }
  fs.writeFileSync(path.join(into, "labels.json"), JSON.stringify(labels));
}

const { cases } = JSON.parse(fs.readFileSync(path.join(mustReject, "manifest.json"), "utf8"));
const results = {};
for (const [name, { envelope }] of Object.entries(cases)) {
  const { decode, describe } = envelopes[envelope];
  try {
    results[name] = `accepted: ${describe(decode(JSON.parse(fs.readFileSync(path.join(mustReject, `${name}.json`), "utf8"))))}`;
  } catch (e) {
    // Only a refusal counts. Any other error is a bug in the decoder and stops the run.
    if (!(e instanceof contract.ContractDecodeError || e instanceof SyntaxError)) throw e;
    results[name] = `rejected: ${e.message}`;
  }
}
fs.writeFileSync(path.join(out, "must-reject.json"), JSON.stringify(results));
