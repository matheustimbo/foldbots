// Writes the differential set of the client contract: frames that differ from a valid one only in
// how a number, a key, or an escape is written, in their size or depth, or in a string that has a
// shape, each with what the scan in crates/client-contract/README.md ("The scan") and the shape
// say of it. Rust, TypeScript, and Dart then read
// every frame, and `client-contract differential` fails unless all three agree with the rule.
//
//   node scripts/client-contract-differential.mjs <cases.json>
//
// The set is the same on every run: its random choices come from a fixed seed.

import fs from "node:fs";
import path from "node:path";

const [out] = process.argv.slice(2);
if (!out) {
  console.error("usage: node scripts/client-contract-differential.mjs <cases.json>");
  process.exit(2);
}

// A small seeded generator (mulberry32), so the set never changes between runs.
let seed = 0x5eed2026;
const random = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (list) => list[Math.floor(random() * list.length)];
const digits = (n, first = "0123456789") => pick([...first]) + Array.from({ length: n - 1 }, () => pick([..."0123456789"])).join("");

const at = `"at":"2026-12-19T10:00:00Z"`;
const FRAME_BYTES_MAX = 2_097_152;
const FRAME_DEPTH_MAX = 32;
const SAFE = 2n ** 53n - 1n;
const U32 = 2n ** 32n - 1n;
const cases = [];
const add = (family, envelope, text, takes) => cases.push({ name: `${family}_${cases.length}`, family, envelope, text, takes });

// ---------- numbers ----------

// What the rule takes: an integer without a fraction or an exponent, not -0, within ±(2^53 - 1).
const integer = (spelling) => {
  if (!/^-?(0|[1-9][0-9]*)$/.test(spelling) || spelling === "-0") return null;
  const value = BigInt(spelling);
  return value <= SAFE && value >= -SAFE ? value : null;
};

const spellings = new Set();
const boundaries = [0n, 1n, 9n, 10n, 2n ** 31n - 1n, 2n ** 31n, U32 - 1n, U32, U32 + 1n, SAFE - 1n, SAFE, SAFE + 1n, SAFE + 2n, 10n ** 15n, 10n ** 16n - 1n, 10n ** 16n, 2n ** 63n, 2n ** 64n];
for (const b of boundaries) for (const sign of ["", "-"]) spellings.add(`${sign}${b}`);
for (const s of [
  "100.99999999999999", "9007199254740991.4999999999999999999999", "9.00719925474099149999e15", "1.0", "0.0", "-0.0", "1e0", "1E0",
  "1e+0", "1e-0", "0e0", "-0e0", "2e3", "1e400", "-1e400", "1e-400", "4294967295.0", "4294967295.5", "42949672.95e2", "9007199254740991.0",
  "9007199254740990.9999999999999999", "0.5e1", "5e-1", "1.", ".5", "-.5", "+1", "+0", "01", "-01", "00", "1e", "1e+", "1E-", "--1", "-",
  "0x10", "1_000", "Infinity", "-Infinity", "NaN", "1.2.3", "1ee2", "١",
]) spellings.add(s);
while (spellings.size < 1100) {
  const length = 1 + Math.floor(random() * 20);
  const int = length === 1 ? digits(1) : digits(length, "123456789");
  const sign = random() < 0.3 ? "-" : "";
  switch (Math.floor(random() * 6)) {
    case 0:
    case 1:
      spellings.add(`${sign}${int}`);
      break;
    case 2:
      spellings.add(`${sign}${int}.${digits(1 + Math.floor(random() * 24))}`);
      break;
    case 3:
      spellings.add(`${sign}${int}${pick(["e", "E"])}${pick(["", "+", "-"])}${digits(1 + Math.floor(random() * 3))}`);
      break;
    case 4:
      spellings.add(`${sign}${int}.${digits(1 + Math.floor(random() * 6))}${pick(["e", "E"])}${pick(["", "+", "-"])}${digits(1 + Math.floor(random() * 2))}`);
      break;
    case 5:
      spellings.add(`${sign}${pick(["0", "00", "+", ".", "0."])}${int}`);
      break;
  }
}
for (const spelling of spellings) {
  const value = integer(spelling);
  add("number", "event", `{"seq":"1",${at},"event":{"type":"unreadChanged","channelId":"ch_1","unread":${spelling},"readUpTo":null}}`, value !== null && value >= 0n && value <= U32);
  add("number", "event", `{"seq":"1",${at},"event":{"type":"x-unknown-event","a":${spelling}}}`, value !== null);
}

// ---------- keys and escapes ----------

// Pieces of a string as JSON text, with what they read as, or null when the scan refuses them.
const atoms = [
  ["a", "a"], ["\\u0061", "a"], ["A", "A"], ["\\u0041", "A"], ["b", "b"], ["\\/", "/"], ["/", "/"], ["\\\\", "\\"], ['\\"', '"'],
  ["\\n", "\n"], ["\\u000a", "\n"], ["\\u0000", "\u0000"], ["é", "é"], ["\\u00e9", "é"], ["\\u00E9", "é"], ["😀", "😀"],
  ["\\ud83d\\ude00", "😀"], ["\\uD83D\\uDE00", "😀"], ["x\\ud800\\udc00y", "x\u{10000}y"], ["\\ud800", null], ["\\udc00", null],
  ["\\uDBFF", null], ["\\ud800\\u0041", null], ["\\ud800a", null], ["a\\ud800", null], ["\\udc00\\ud800", null],
  ["\\ud83d\\ud83d\\ude00", null], ["\\ud83d\\ude00\\ude00", null], ["\\u12", null], ["\\x41", null], ["\\u", null],
];
const unknownEvent = (members) => `{"seq":"1",${at},"event":{"type":"x-unknown-event",${members}}}`;
for (const [text, read] of atoms) {
  add("escape", "event", unknownEvent(`"v":"${text}"`), read !== null);
  add("escape", "event", unknownEvent(`"${text}":1`), read !== null);
  add("escape", "event", unknownEvent(`"v":"${text}","v":1`), false);
  add("escape", "event", unknownEvent(`"v":{"${text}":[1,"${text}"]}`), read !== null);
  add("escape", "command", `{"commandId":"cmd_diff-0f3a9c2e7b5d0f3a9c","command":{"type":"renameBot","botId":"bot_1","name":"${text}"}}`, read !== null);
}
for (const [a, readA] of atoms) {
  for (const [b, readB] of atoms) {
    add("key", "event", unknownEvent(`"${a}":1,"${b}":2`), readA !== null && readB !== null && readA !== readB);
  }
}

// ---------- shapes ----------

// A string the contract holds to a shape, written as JSON text, with what it reads as, or null
// when the JSON itself is refused. Rust checks each shape by hand, TypeScript and Dart with the
// schema's pattern.
const BASE64URL = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const outside = [["+", "+"], ["/", "/"], ["=", "="], [" ", " "], ["é", "é"], ["😀", "😀"], ["\\n", "\n"], ["\\u0000", "\u0000"], [".", "."], ["~", "~"]];
const tokens = new Map();
for (const length of [0, 1, 21, 22, 23, 64, 127, 128, 129, 200]) {
  tokens.set(Array.from({ length }, () => pick([...BASE64URL])).join(""), null);
}
while (tokens.size < 400) {
  const length = 18 + Math.floor(random() * 116);
  const chars = Array.from({ length }, () => {
    const c = pick([...BASE64URL]);
    return [c, c];
  });
  const roll = random();
  // An escaped letter reads as the letter: the shape is of what the string reads as.
  if (roll < 0.2) chars[Math.floor(random() * length)] = ["\\u0041", "A"];
  else if (roll < 0.55) chars[Math.floor(random() * length)] = pick(outside);
  tokens.set(chars.map(([t]) => t).join(""), chars.map(([, r]) => r).join(""));
}
const tokenTakes = (read) => {
  const n = [...read].length;
  return n >= 22 && n <= 128 && [...read].every((c) => BASE64URL.includes(c));
};
for (const [text, read] of tokens) {
  const value = read ?? text;
  add("shape", "command", `{"commandId":"cmd_diff-0f3a9c2e7b5d0f3a9c","command":{"type":"answerBotRequest","requestId":"req_1","reply":{"answer":"approveOnce","approvalToken":"${text}"}}}`, tokenTakes(value));
}

// Timestamps: each field of the shape at, inside, and past its range, a fraction of 0 to 10
// digits, and one change of separator, zone, or character at a time.
const TIMESTAMP = /^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{1,9})?Z$/;
const pad = (n, width) => String(n).padStart(width, "0");
const stamps = new Map();
const stamp = (y, mo, d, h, mi, s, rest = "Z") => `${pad(y, 4)}-${pad(mo, 2)}-${pad(d, 2)}T${pad(h, 2)}:${pad(mi, 2)}:${pad(s, 2)}${rest}`;
for (const y of [0, 1970, 2026, 9999]) for (const mo of [0, 1, 9, 10, 12, 13, 19, 20, 99]) stamps.set(stamp(y, mo, 15, 10, 0, 0), null);
for (const d of [0, 1, 9, 10, 19, 20, 29, 30, 31, 32, 39, 40, 99]) stamps.set(stamp(2026, 2, d, 10, 0, 0), null);
for (const h of [0, 9, 10, 19, 20, 23, 24, 29, 30, 99]) stamps.set(stamp(2026, 12, 19, h, 0, 0), null);
for (const m of [0, 9, 10, 59, 60, 61, 99]) {
  stamps.set(stamp(2026, 12, 19, 10, m, 0), null);
  stamps.set(stamp(2026, 12, 19, 10, 0, m), null);
}
for (let n = 0; n <= 10; n++) stamps.set(stamp(2026, 12, 19, 10, 0, 0, `${n ? "." : ""}${"7".repeat(n)}Z`), null);
stamps.set(stamp(2026, 12, 19, 10, 0, 0, ".Z"), null);
const base = stamp(2026, 12, 19, 10, 0, 0, ".250Z");
const swaps = ["", "t", "z", " ", "+", "-", ":", ".", ",", "0", "9", "Z", "T", "٢", "é", "\\n", "\\u0030"];
for (let i = 0; i <= base.length; i++) {
  for (const swap of swaps) {
    // Each position either takes a different character or gains one before it.
    stamps.set(base.slice(0, i) + swap + base.slice(i + 1), null);
    stamps.set(base.slice(0, i) + swap + base.slice(i), null);
  }
}
for (const zone of ["+00:00", "-03:00", "+0000", "UTC", "", "ZZ", "Z "]) stamps.set(stamp(2026, 12, 19, 10, 0, 0, zone), null);
for (const [text] of stamps) {
  const read = JSON.parse(`"${text}"`);
  add("shape", "event", `{"seq":"1","at":"${text}","event":{"type":"unreadChanged","channelId":"ch_1","unread":1,"readUpTo":null}}`, TIMESTAMP.test(read));
}

// The names of folders: every string of up to 5 pieces, so that each place of a `/` and a `.` is
// met, at the start, between two, and at the end.
const pieces = [["/", "/"], [".", "."], ["a", "a"], ["\\u002f", "/"], ["😀", "😀"], ["\\n", "\n"], ["\\u0000", "\0"]];
const isName = (s) => s !== "" && s !== "." && s !== ".." && !/[/\0]/.test(s);
let folders = [["", ""]];
for (let length = 0; length <= 5; length++) {
  for (const [text, read] of folders) {
    const readFolders = (field) => `{"commandId":"cmd_diff-0f3a9c2e7b5d0f3a9c","command":{"type":"readFolders","${field}":"${text}"}}`;
    add("shape", "command", readFolders("path"), read.split("/").every(isName));
    // The longest are left to the path, whose shape holds the name's.
    if (length < 5) add("shape", "command", readFolders("after"), isName(read));
  }
  // The last length takes the first three pieces alone: the others say nothing new there.
  const next = length === 4 ? pieces.slice(0, 3) : pieces;
  if (length === 4) folders = folders.filter(([text]) => /^[/.a]*$/.test(text));
  folders = folders.flatMap(([text, read]) => next.map(([t, r]) => [text + t, read + r]));
}

// ---------- a field left out ----------

// Each frame that a version from 5 on recorded and the one before did not, with each member of its
// command, event, or reply left out once. It is refused, but for the members written here, which may be absent.
const MAY_BE_ABSENT = [
  /^postMessage\.to$/,
  /^makeBot\.role$/,
  /^editBot\.(name|job|look|folder|acts|publishes|strength)$/,
  /^editChannel\.(name|botIds)$/,
  /^readFolders\.(path|after)$/,
  /^(readRemovedBots|readRemovedBotNotices)\.before$/,
  /^(botChanged\.bot|stateRead\.bots\[\])\.(job|spaceId|paused|madeInFile|trouble|folderNotice)$/,
  /^(botRemoved\.bot|(removedBotsRead|stateRead)\.removedBots\[\])\.(job|folderNotice)$/,
  /^(removedBotNoticesRead\.notices|stateRead\.removedBotNotices)\[\]\.bot\.job$/,
  /^(messagesRead|endedRequestsRead|tasksRead|taskRead|routinesRead|routineRunsRead)\.removedBots(\[\]\.job)?$/,
  /^endedRequestsRead\.requests\[\]\.request\.(kind|place)$/,
  /^(channelChanged\.channel|stateRead\.channels\[\])\.spaceId$/,
  /^stateRead\.(spaceFull|spaces|removedBots|olderRemovedBots|removedBotNotices|olderRemovedBotNotices|hadBots|computer|abilities|update)$/,
  /^devicesChanged\.devices\[\]\.(addedBy|authorRemoved)$/,
  /^commandRejected\.(folderProblem|botId)$/,
  /^foldersRead\.folders\[\]\.botId$/,
  /^(updateChanged|stateRead)\.update\.(run|look|offer|last|left|offer\.needsComputer|last\.problem|left\.by|(run|last\.run|left\.run)\.by)$/,
  /^readTasks\.(botId|before)$/,
  /^(readRoutines\.(botId|before)|readRoutineRuns\.before)$/,
  /^(routineChanged\.routine|routinesRead\.routines\[\])\.(nextAt|lastRun|openRun)$/,
  /^(routineRunChanged\.run|routineRunsRead\.runs\[\]|(routineChanged\.routine|routinesRead\.routines\[\])\.(lastRun|openRun))\.progress\.(lateWhy|outcome|outcome\.saidWhy|endedAt|workedSeconds|steps|result)$/,
  /^messageCreated\.message\.(fileCount|routine|routine\.lateWhy)$/,
  /^(messageFilesChanged|messageFilesRead)\.files\[\]\.(picture|missing)$/,
  /^(taskChanged\.task|taskRead\.task|tasksRead\.tasks\[\])\.(resumedAt|outcome|outcome\.saidWhy|steps\[\]\.doneAt)$/,
];
const golden = path.join(import.meta.dirname, "../crates/client-contract/golden");
const framesOf = (version) => fs.readdirSync(path.join(golden, version)).filter((f) => /^(cmd|evt|rpl)_/.test(f));
const membersOf = (value, at, keys = []) =>
  value === null || typeof value !== "object"
    ? []
    : Object.keys(value).flatMap((key) => {
        const here = Array.isArray(value) ? `${at}[]` : `${at}.${key}`;
        const inside = membersOf(value[key], here, [...keys, key]);
        return Array.isArray(value) ? inside : [{ at: here, keys: [...keys, key] }, ...inside];
      });
for (const [version, before] of [["v5", "v4"], ["v6", "v5"], ["v7", "v6"], ["v8", "v7"]]) {
  const older = new Set(framesOf(before));
  for (const file of framesOf(version)) {
    // The frames at their bounds have the same members, and an unknown member is kept as it comes.
    if (older.has(file) || /_(bounds|unknown)/.test(file)) continue;
    const text = fs.readFileSync(path.join(golden, version, file), "utf8");
    const envelope = { cmd: "command", evt: "event", rpl: "reply" }[file.slice(0, 3)];
    const { [envelope]: body } = JSON.parse(text);
    for (const { at, keys } of membersOf(body, body.type)) {
      const frame = JSON.parse(text);
      const holder = keys.slice(0, -1).reduce((value, key) => value[key], frame[envelope]);
      delete holder[keys.at(-1)];
      add("left out", envelope, JSON.stringify(frame), MAY_BE_ABSENT.some((shape) => shape.test(at)));
    }
  }
}

// ---------- size and depth ----------

// An unread count with a field no one reads, its text `fill` repeated until the frame takes
// `bytes` bytes or as close below as the fill's width allows.
const sized = (bytes, fill, width) => {
  const head = `{"seq":"1",${at},"event":{"type":"unreadChanged","channelId":"ch_1","unread":1,"readUpTo":null,"x-unknown-field":"`;
  const tail = `"}}`;
  const room = bytes - Buffer.byteLength(head + tail);
  return head + fill.repeat(Math.floor(room / width)) + tail;
};
for (const [fill, width] of [["a", 1], ["é", 2], ["€", 3], ["😀", 4], ["\\u0001", 6]]) {
  const atBound = sized(FRAME_BYTES_MAX, fill, width);
  add("size", "event", atBound, true);
  add("size", "event", sized(FRAME_BYTES_MAX + width, fill, width), false);
}
const spaced = (bytes) => `{"seq":"1",${at},"event":{"type":"x-unknown-event"}}`.padEnd(bytes, " ");
add("size", "event", spaced(FRAME_BYTES_MAX), true);
add("size", "event", spaced(FRAME_BYTES_MAX + 1), false);
// The envelope is level 1 and the event level 2, so a field's n arrays reach level 2 + n.
for (const n of [FRAME_DEPTH_MAX - 2, FRAME_DEPTH_MAX - 1]) {
  add("depth", "event", `{"seq":"1",${at},"event":{"type":"unreadChanged","channelId":"ch_1","unread":1,"readUpTo":null,"x-unknown-field":${"[".repeat(n)}${"]".repeat(n)}}}`, n <= FRAME_DEPTH_MAX - 2);
}

fs.writeFileSync(out, JSON.stringify({ cases }));
const count = (family) => cases.filter((c) => c.family === family).length;
console.log(`differential set: ${cases.length} frames: ${count("number")} number spellings, ${count("escape") + count("key")} key and escape arrangements, ${count("shape")} shaped strings, ${count("left out")} with a field left out, ${count("size") + count("depth")} of size and depth`);
