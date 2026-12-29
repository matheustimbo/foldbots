// Decodes every recorded fixture with the generated TypeScript, encodes it again, and writes the
// result and the kinds it decoded to, for `client-contract verify` to compare with Rust. Then
// decodes every input of the must-reject corpus and writes whether it was refused.
//
//   node check/roundtrip.mjs <golden-dir> <must-reject-dir> <out-dir>

import fs from "node:fs";
import path from "node:path";
import * as contract from "../src/index.ts";
import { describeCommand, describeEntryRefused, describeEvent, describeReply } from "./describe.ts";

const [golden, mustReject, out] = process.argv.slice(2);
if (!golden || !mustReject || !out) {
  console.error("usage: node check/roundtrip.mjs <golden-dir> <must-reject-dir> <out-dir>");
  process.exit(2);
}

// Each decoder reads a frame's text. An event or a reply is read as a client reads any frame from
// the service, and must be the envelope recorded.
const frameOf = (key, describe) => ({
  decode: (text) => {
    const frame = contract.decodeServiceFrame(text);
    if (!(key in frame)) throw new contract.ContractDecodeError("$", `expected a frame with ${key}`);
    return frame;
  },
  encode: contract.encodeServiceFrame,
  describe,
});
const envelopes = {
  command: { decode: contract.decodeCommandEnvelope, encode: contract.encodeCommandEnvelope, describe: describeCommand },
  event: frameOf("seq", describeEvent),
  reply: frameOf("commandId", describeReply),
  // The bodies a device sends and reads over HTTP. A label never holds what they carry.
  pairRequest: { decode: contract.decodePairRequest, encode: contract.encodePairRequest, describe: () => "pairRequest" },
  sessionRequest: { decode: contract.decodeSessionRequest, encode: contract.encodeSessionRequest, describe: () => "sessionRequest" },
  pairAnswer: { decode: contract.decodePairAnswer, encode: contract.encodePairAnswer, describe: () => "pairAnswer" },
  entryRefused: { decode: contract.decodeEntryRefused, encode: contract.encodeEntryRefused, describe: describeEntryRefused },
  fileRequest: { decode: contract.decodeFileRequest, encode: contract.encodeFileRequest, describe: () => "fileRequest" },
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
      const value = decode(fs.readFileSync(path.join(dir, `${name}.json`), "utf8"));
      labels[name] = describe(value);
      fs.writeFileSync(path.join(into, `${name}.json`), JSON.stringify(encode(value)));
    } catch (e) {
      labels[name] = `error: ${e.message}`;
    }
  }
  fs.writeFileSync(path.join(into, "labels.json"), JSON.stringify(labels));
}

// A frame is UTF-8 JSON text. A byte that is not UTF-8 is refused, not replaced, and a byte order
// mark stays in the text, where the scan refuses it.
const frameText = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
class NotUtf8 extends Error {}
const readFrame = (file) => {
  const bytes = fs.readFileSync(file);
  let text;
  try {
    text = frameText.decode(bytes);
  } catch {
    throw new NotUtf8("not UTF-8");
  }
  return text;
};

const { cases } = JSON.parse(fs.readFileSync(path.join(mustReject, "manifest.json"), "utf8"));
const results = {};
for (const [name, { envelope }] of Object.entries(cases)) {
  const { decode, describe } = envelopes[envelope];
  try {
    results[name] = `accepted: ${describe(decode(readFrame(path.join(mustReject, `${name}.json`))))}`;
  } catch (e) {
    // Only a refusal counts. Any other error is a bug in the decoder and stops the run.
    if (!(e instanceof contract.ContractDecodeError || e instanceof NotUtf8)) throw e;
    results[name] = `rejected: ${e.message}`;
  }
}
// A refusal names the bad part, which may hold a lone surrogate. Written as is, it would make the
// file unreadable for the Rust side, so each result is written as well-formed text.
for (const name of Object.keys(results)) results[name] = results[name].toWellFormed();
fs.writeFileSync(path.join(out, "must-reject.json"), JSON.stringify(results));
