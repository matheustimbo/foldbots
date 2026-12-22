// The rules no frame carries, against cases.json: which texts are blank, which close reasons this
// build knows, which devices are left when one is removed, which have an author the list does not
// hold, what a client says of a link that ended while it was away, and what it does with the answer
// to `makeDeviceLink`. The last four read their devices and replies with the generated decoder.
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
const { blank, closeReasons, removals, authors, openLinks, linkAnswers } = JSON.parse(fs.readFileSync(file, "utf8"));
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

const ofUnknownAuthor = (devices) => {
  const ids = new Set(devices.map((d) => d.clientId));
  return devices.filter((d) => d.addedBy !== undefined && !ids.has(d.addedBy)).map((d) => d.clientId);
};

// Every device under its author, as a view draws the list: an author before those it authorised,
// and each device once.
const view = (devices) => {
  const unknown = ofUnknownAuthor(devices);
  const shown = new Set();
  const walk = (id) => {
    if (shown.has(id)) return;
    shown.add(id);
    for (const d of devices) if (d.addedBy === id) walk(d.clientId);
  };
  for (const d of devices) if (d.addedBy === undefined || unknown.includes(d.clientId)) walk(d.clientId);
  for (const d of devices) walk(d.clientId); // What no top leads to: a loop.
  return [...shown];
};

// What the client `me` says of a link that ended while it was away: it held the list `before` when
// it made the link, and reads the list `after`.
const ofEndedLink = (me, before, after) => {
  const mine = (devices) => devices.filter((d) => d.addedBy === me).map((d) => d.clientId);
  const listed = before.map((d) => d.clientId);
  const added = mine(after).some((id) => !listed.includes(id));
  const kept = mine(before).every((id) => mine(after).includes(id));
  return added && kept ? "used" : "over";
};

assert.ok(removals.length > 0 && authors.length > 0 && openLinks.length > 0 && linkAnswers.length > 0);
const wrong = removals.filter((c) => !isDeepStrictEqual(left(devicesOf(c.devices), c.remove), devicesOf(c.left)));
assert.deepEqual(wrong.map((c) => c.about), [], "removals");
for (const { about, devices, unknownAuthor } of authors) {
  const held = devicesOf(devices);
  assert.deepEqual(ofUnknownAuthor(held), unknownAuthor, about);
  assert.deepEqual(view(held).sort(), held.map((d) => d.clientId).sort(), about);
}
const misread = openLinks.filter((c) => ofEndedLink(c.me, devicesOf(c.before), devicesOf(c.after)) !== c.then);
assert.deepEqual(misread.map((c) => c.about), [], "openLinks");

const next = (reply, waiting) => {
  if (reply.type === "deviceLinkMade") return waiting ? "show" : "endLink";
  if (!waiting) return "nothing";
  if (reply.type === "commandAccepted") return "makeAnother";
  return reply.type === "commandRejected" && reply.reason === "busy" ? "sendAgain" : "sayWhy";
};
for (const { about, reply, waiting, then } of linkAnswers) assert.equal(next(replyOf(reply), waiting), then, about);
console.log(
  `   ok: ts agrees on ${blank.length} texts, ${closeReasons.known.length} close reasons, ${removals.length} removals, ${authors.length} lists of authors, ${openLinks.length} links that ended, and ${linkAnswers.length} answers to makeDeviceLink`,
);
