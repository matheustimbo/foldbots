// The rules no frame carries, against cases.json: which texts are blank, which close reasons this
// build knows, which devices are left when one is removed, which have an author the list does not
// hold, what a client says of a link that ended while it was away, what it does with the answer to
// `makeDeviceLink`, which commands it may send to a service, which bots answer a message, which folders
// a page holds, what the page of updates offers, and how many bots are at work. The devices, the
// replies, the commands, and the updates are read with the generated decoder.
//
//   node check/cases.mjs <cases.json>

import assert from "node:assert/strict";
import fs from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { decodeCloseReason, decodeCommandEnvelope, decodeServiceFrame, isBlank } from "../src/index.ts";

const [file] = process.argv.slice(2);
if (!file) {
  console.error("usage: node check/cases.mjs <cases.json>");
  process.exit(2);
}
const { blank, closeReasons, removals, authors, openLinks, linkAnswers, offers, hearers, folderPages, updatePages, botsAtWork } = JSON.parse(fs.readFileSync(file, "utf8"));
assert.ok(blank.length > 0 && closeReasons.known.length > 0);
for (const { text, blank: want } of blank) assert.equal(isBlank(text), want, JSON.stringify(text));
for (const { reason } of closeReasons.known) assert.equal(decodeCloseReason(reason), reason);
for (const reason of closeReasons.unknown) assert.deepEqual(decodeCloseReason(reason), { raw: reason });

const at = "2026-12-22T10:00:00Z";
const devicesOf = (devices) =>
  decodeServiceFrame(JSON.stringify({ seq: "1", at, event: { type: "devicesChanged", devices } })).event.devices;
const replyOf = (reply) => decodeServiceFrame(JSON.stringify({ commandId: "cmd_1", at, reply })).reply;

// The list after `named` is removed: without it, and what it authorised under its own author, which
// says so in a list that tells (version 5).
const left = (devices, named) => {
  const author = devices.find((d) => d.clientId === named)?.addedBy;
  return devices
    .filter((d) => d.clientId !== named)
    .map((d) => {
      if (d.addedBy !== named) return d;
      const { addedBy: _, ...passed } = d;
      if (author !== undefined) passed.addedBy = author;
      if (d.authorRemoved !== undefined) passed.authorRemoved = true;
      return passed;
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

// What a command takes of the service, or null when one older than version 5 does it too.
const takes = (command) => {
  const chosen = ({ folder, acts, publishes }) => [
    ...(folder?.kind === "use" ? ["existingFolders"] : []),
    ...(acts === "asksFirst" ? ["asksFirst"] : []),
    ...(publishes === "onItsOwn" ? ["publishOnItsOwn"] : []),
  ];
  switch (command.type) {
    case "readFolders":
    case "readBotSettings":
      return ["makeBots"];
    case "makeBot":
      return ["makeBots", ...chosen(command)];
    case "editBot": {
      const { type: _, botId: __, folder, ...rest } = command;
      return [...(Object.keys(rest).length > 0 ? ["editBots"] : []), ...(folder ? ["changeFolder"] : []), ...chosen(command)];
    }
    case "pauseBot":
    case "resumeBot":
      return ["pauseBots"];
    case "removeBot":
    case "readRemovedBots":
      return ["removeBots"];
    case "makeChannel":
    case "editChannel":
    case "removeChannel":
      return ["channels"];
    case "makeSpace":
    case "renameSpace":
    case "removeSpace":
      return ["spaces"];
    case "noticeBots":
    case "readFolderNotices":
    case "readRemovedBotNotices":
    case "dismissUpdateNotice":
      return [];
    case "lookForUpdate":
    case "startUpdate":
    case "leaveUpdate":
      return ["updates"];
    case "readTasks":
    case "readTask":
    case "cancelTask":
      return ["tasks"];
    case "readRoutines":
    case "readRoutineRuns":
    case "createRoutine":
    case "changeRoutine":
    case "pauseRoutine":
    case "resumeRoutine":
    case "runRoutine":
    case "removeRoutine":
    case "dismissRoutineNotice":
      return ["routines"];
    case "postMessage":
      if (command.attachments.length > 0) return ["attachments"];
      return command.to?.length > 0 ? [] : null;
    default:
      return null;
  }
};
// The version that brought a command that takes something.
const since = ({ type }) => (/Routine/.test(type) ? 8 : /Task/.test(type) ? 7 : /Update/.test(type) ? 6 : 5);
const hearing = (botIds, to = []) => {
  if (botIds.length === 0) return "notFound";
  if (new Set(to).size < to.length || to.some((b) => !botIds.includes(b))) return "invalid";
  return to.length === 0 ? botIds : botIds.filter((b) => to.includes(b));
};
assert.ok(offers.length > 0 && hearers.length > 0);
for (const { about, version, abilities = [], command, offered } of offers) {
  const read = decodeCommandEnvelope(JSON.stringify({ commandId: "cmd_1", command })).command;
  const taken = takes(read);
  assert.equal(taken === null || (version >= since(read) && taken.every((a) => abilities.includes(a))), offered, about);
}
for (const { about, botIds, to, then } of hearers) assert.deepEqual(hearing(botIds, to), then, about);

// A page of the folders inside one whose folders are `names`.
const folderPage = ({ names, home, after, size }) => {
  const others = names.filter((n) => !home || n !== "FoldBots");
  const list = after !== undefined ? others.slice(others.indexOf(after) + 1) : home ? ["FoldBots", ...others] : others;
  return { then: list.slice(0, size), more: list.length > size };
};
assert.ok(folderPages.length > 0);
for (const { about, then, more, ...asked } of folderPages) assert.deepEqual(folderPage(asked), { then, more }, about);

// What the owner can press on the page of updates.
const presses = ({ abilities, update }) => {
  if (update === undefined || !abilities.includes("updates")) return [];
  const { phase, offer } = update;
  if (phase === "idle") return offer && !offer.needsComputer ? ["look", "start"] : ["look"];
  return phase === "fetching" || phase === "building" ? ["leave"] : [];
};
const stateOf = (more) =>
  replyOf({ type: "stateRead", position: "1", space: { name: "Lume" }, owner: "p_1", bots: [], channels: [], requests: [], away: null, ...more });
assert.ok(updatePages.length > 0 && botsAtWork.length > 0);
for (const { about, then, ...state } of updatePages) assert.deepEqual(presses(stateOf(state)), then, about);

// The bots that a change now stops in the middle: those at work, and apart from them those that wait for the owner.
const atRest = ["idle", "done", "paused", "error", "rateLimited"];
const waits = ["awaitingApproval", "asking"];
const stopped = (activities) => ({
  working: activities.filter((a) => !atRest.includes(a) && !waits.includes(a)).length,
  waiting: activities.filter((a) => waits.includes(a)).length,
});
const activityOf = (activity) =>
  decodeServiceFrame(JSON.stringify({ seq: "1", at, event: { type: "botActivityChanged", botId: "bot_1", activity } })).event.activity;
for (const { about, activities, then } of botsAtWork) assert.deepEqual(stopped(activities.map(activityOf)), then, about);
console.log(
  `   ok: ts agrees on ${blank.length} texts, ${closeReasons.known.length} close reasons, ${removals.length} removals, ${authors.length} lists of authors, ${openLinks.length} links that ended, ${linkAnswers.length} answers to makeDeviceLink, ${offers.length} commands offered or not, ${hearers.length} lists of who answers, ${folderPages.length} pages of folders, ${updatePages.length} pages of updates, and ${botsAtWork.length} counts of bots at work`,
);
