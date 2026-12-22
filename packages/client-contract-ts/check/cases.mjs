// The rules no frame carries, against cases.json: which texts are blank, which close reasons this
// build knows, which devices leave when one is removed, and what a client does with the answer to
// `makeDeviceLink`. The last two read their devices and replies with the generated decoder.
//
//   node check/cases.mjs <cases.json>

import assert from "node:assert/strict";
import fs from "node:fs";
import { decodeCloseReason, decodeServiceFrame, isBlank } from "../src/index.ts";

const [file] = process.argv.slice(2);
if (!file) {
  console.error("usage: node check/cases.mjs <cases.json>");
  process.exit(2);
}
const { blank, closeReasons, removals, linkAnswers } = JSON.parse(fs.readFileSync(file, "utf8"));
assert.ok(blank.length > 0 && closeReasons.known.length > 0);
for (const { text, blank: want } of blank) assert.equal(isBlank(text), want, JSON.stringify(text));
for (const { reason } of closeReasons.known) assert.equal(decodeCloseReason(reason), reason);
for (const reason of closeReasons.unknown) assert.deepEqual(decodeCloseReason(reason), { raw: reason });

const at = "2026-12-22T10:00:00Z";
const devicesOf = (devices) =>
  decodeServiceFrame(JSON.stringify({ seq: "1", at, event: { type: "devicesChanged", devices } })).event.devices;
const replyOf = (reply) => decodeServiceFrame(JSON.stringify({ commandId: "cmd_1", at, reply })).reply;

// Who leaves when `named` is removed: it, then its chain in the order of the list. A pass that
// finds nobody new ends it, so a loop does too.
const leaving = (devices, named) => {
  const gone = new Set([named]);
  for (let before = 0; before !== gone.size; ) {
    before = gone.size;
    for (const d of devices) if (d.addedBy !== undefined && gone.has(d.addedBy)) gone.add(d.clientId);
  }
  return [named, ...devices.map((d) => d.clientId).filter((id) => id !== named && gone.has(id))];
};
assert.ok(removals.length > 0 && linkAnswers.length > 0);
for (const { about, devices, remove, leave, unknownAuthor } of removals) {
  const held = devicesOf(devices);
  const ids = new Set(held.map((d) => d.clientId));
  assert.deepEqual(leaving(held, remove), leave, about);
  assert.deepEqual(held.filter((d) => d.addedBy !== undefined && !ids.has(d.addedBy)).map((d) => d.clientId), unknownAuthor, about);
}

const next = (reply, waiting) => {
  if (reply.type === "deviceLinkMade") return waiting ? "show" : "endLink";
  if (!waiting) return "nothing";
  if (reply.type === "commandAccepted") return "makeAnother";
  return reply.type === "commandRejected" && reply.reason === "busy" ? "sendAgain" : "sayWhy";
};
for (const { about, reply, waiting, then } of linkAnswers) assert.equal(next(replyOf(reply), waiting), then, about);
console.log(
  `   ok: ts agrees on ${blank.length} texts, ${closeReasons.known.length} close reasons, ${removals.length} removals, and ${linkAnswers.length} answers to makeDeviceLink`,
);
