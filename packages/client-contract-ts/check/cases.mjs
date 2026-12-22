// The rules no frame carries, against cases.json: which texts are blank, which close reasons this
// build knows, which devices are left when one is removed, which have an author the list does not
// hold, and what a client does with the answer to `makeDeviceLink`. The last three read their
// devices and replies with the generated decoder.
//
//   node check/cases.mjs <cases.json>

import assert from "node:assert/strict";
import fs from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { decodeCloseReason, decodeServiceFrame, isBlank } from "../src/index.ts";

const [file] = process.argv.slice(2);
if (!file) {
  console.error("usage: node check/cases.mjs <cases.json>");
  process.exit(2);
}
const { blank, closeReasons, removals, authors, linkAnswers } = JSON.parse(fs.readFileSync(file, "utf8"));
assert.ok(blank.length > 0 && closeReasons.known.length > 0);
for (const { text, blank: want } of blank) assert.equal(isBlank(text), want, JSON.stringify(text));
for (const { reason } of closeReasons.known) assert.equal(decodeCloseReason(reason), reason);
for (const reason of closeReasons.unknown) assert.deepEqual(decodeCloseReason(reason), { raw: reason });

const at = "2026-12-22T10:00:00Z";
const devicesOf = (devices) =>
  decodeServiceFrame(JSON.stringify({ seq: "1", at, event: { type: "devicesChanged", devices } })).event.devices;
const replyOf = (reply) => decodeServiceFrame(JSON.stringify({ commandId: "cmd_1", at, reply })).reply;

// The list after `named` is removed: without it, and what it authorised under its own author.
const left = (devices, named) => {
  const author = devices.find((d) => d.clientId === named)?.addedBy;
  return devices
    .filter((d) => d.clientId !== named)
    .map(({ addedBy, ...d }) => {
      const by = addedBy === named ? author : addedBy;
      return by === undefined ? d : { ...d, addedBy: by };
    });
};
assert.ok(removals.length > 0 && authors.length > 0 && linkAnswers.length > 0);
const wrong = removals.filter((c) => !isDeepStrictEqual(left(devicesOf(c.devices), c.remove), devicesOf(c.left)));
assert.deepEqual(wrong.map((c) => c.about), [], "removals");
for (const { about, devices, unknownAuthor } of authors) {
  const held = devicesOf(devices);
  const ids = new Set(held.map((d) => d.clientId));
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
  `   ok: ts agrees on ${blank.length} texts, ${closeReasons.known.length} close reasons, ${removals.length} removals, ${authors.length} lists of authors, and ${linkAnswers.length} answers to makeDeviceLink`,
);
