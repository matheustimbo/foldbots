// Tests of the generator on its own: what the generated code does with each shape it supports,
// and a loud failure for each shape it does not.
//
//   node --test crates/client-contract/codegen/     (with Node, Dart, and tsc in PATH, as
//                                                   `mise run client-contract-check` runs it)

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { after, before, describe, test } from "node:test";
import { UnsupportedSchema, generate } from "./schema2code.mjs";

const here = path.dirname(new URL(import.meta.url).pathname);

// Every shape the generator supports, in one small schema.
const sample = {
  "x-contract-version": 7,
  "x-roots": ["Root", "Frame", "Ping", "Pong"],
  "x-frame": { maxBytes: 4096, maxDepth: 6 },
  "x-connection": { subprotocol: "sample", clientKeyPrefix: "sample.key.", clientKeyMin: 3, clientKeyMax: 9, pingAfterMs: 100, giveUpAfterMs: 200, giveUpAfterMaxMs: 400 },
  "x-blank": [[32, 32], [133, 133], [8192, 8202]],
  $defs: {
    Id: { type: "string", maxLength: 8 },
    Token: { type: "string", minLength: 3, maxLength: 6, pattern: "^[A-Za-z0-9_-]*$" },
    Folder: { type: "string", maxLength: 9, pattern: "^([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*([/]([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*)*$" },
    Frame: {
      description: "A ping or a pong, told apart by its key.",
      oneOf: [{ $ref: "#/$defs/Ping" }, { $ref: "#/$defs/Pong" }],
      "x-keys": ["tick", "answer"],
    },
    Ping: { type: "object", properties: { tick: { $ref: "#/$defs/Big" } }, required: ["tick"] },
    Pong: { type: "object", properties: { answer: { $ref: "#/$defs/Id" } }, required: ["answer"] },
    Big: { type: "string", pattern: "^(0|[1-9][0-9]{0,19})$" },
    Color: {
      anyOf: [
        { type: "string", enum: ["red", "green"] },
        { type: "string", const: "values", description: "A name Dart reserves." },
        { type: "string", maxLength: 16 },
      ],
    },
    Point: {
      type: "object",
      properties: { x: { type: "integer", format: "int32" }, y: { type: "integer", format: "int32" } },
      required: ["x", "y"],
    },
    Circle: {
      type: "object",
      properties: { center: { $ref: "#/$defs/Point" }, radius: { type: "integer", format: "uint8", minimum: 0 } },
      required: ["center", "radius"],
    },
    Shape: {
      anyOf: [
        { $ref: "#/$defs/Circle", type: "object", properties: { shape: { type: "string", const: "circle" } }, required: ["shape"] },
        {
          type: "object",
          properties: { shape: { type: "string", const: "dot" }, at: { $ref: "#/$defs/Point" } },
          required: ["shape", "at"],
        },
        { type: "object", properties: { shape: { type: "string", const: "empty" } }, required: ["shape"] },
        {
          type: "object",
          additionalProperties: true,
          properties: { shape: { type: "string", not: { enum: ["circle", "dot", "empty"] } } },
          required: ["shape"],
          "x-maxDepth": 3,
          "x-maxWeight": 64,
        },
      ],
    },
    Root: {
      type: "object",
      properties: {
        name: { type: "string", maxLength: 4 },
        ok: { type: "boolean" },
        constructor: { type: "string", maxLength: 16 },
        size: { $ref: "#/$defs/Big" },
        owner: { anyOf: [{ $ref: "#/$defs/Id" }, { type: "null" }] },
        since: { anyOf: [{ $ref: "#/$defs/Big" }, { type: "null" }] },
        grid: { type: "array", maxItems: 3, items: { type: "array", maxItems: 3, items: { $ref: "#/$defs/Id" } } },
        nested: {
          type: "object",
          maxProperties: 2,
          propertyNames: { maxLength: 9 },
          additionalProperties: { type: "object", maxProperties: 2, propertyNames: { maxLength: 4 }, additionalProperties: { $ref: "#/$defs/Point" } },
        },
        color: { $ref: "#/$defs/Color" },
        shapes: { type: "array", maxItems: 8, items: { $ref: "#/$defs/Shape" } },
        // schemars writes a nullable primitive as a type array.
        done: { type: ["boolean", "null"] },
        note: { type: ["string", "null"], maxLength: 4 },
        // Names the generated code also uses: loop variables, an Object member in Dart, and
        // words Dart reserves only in some places.
        x0: { type: "array", maxItems: 2, items: { type: "array", maxItems: 2, items: { $ref: "#/$defs/Id" } } },
        k0: {
          type: "object",
          maxProperties: 1,
          propertyNames: { maxLength: 1 },
          additionalProperties: { type: "object", maxProperties: 1, propertyNames: { maxLength: 1 }, additionalProperties: { type: "boolean" } },
        },
        noSuchMethod: { type: "string", maxLength: 16 },
        type: { type: "string", maxLength: 16 },
        index: { type: "string", maxLength: 16 },
        default: { type: "string", maxLength: 16 },
        token: { $ref: "#/$defs/Token" },
        folder: { $ref: "#/$defs/Folder" },
      },
      required: [
        "name", "ok", "constructor", "size", "since", "grid", "nested", "color", "shapes", "note",
        "x0", "k0", "noSuchMethod", "type", "index", "default", "token", "folder",
      ],
    },
  },
};

const full = {
  name: "n",
  ok: true,
  constructor: "c",
  size: "18446744073709551615",
  owner: "id_1",
  since: null,
  grid: [["a", "b"], ["c"]],
  nested: { a: { p: { x: -1, y: 2147483647 } }, ["__proto__"]: { q: { x: 0, y: 0 } } },
  color: "values",
  shapes: [
    { shape: "circle", center: { x: 1, y: 2 }, radius: 255 },
    { shape: "dot", at: { x: 3, y: 4 } },
    { shape: "empty" },
    { shape: "hexagon", sides: 6 },
  ],
  done: false,
  note: null,
  x0: [["a"], []],
  k0: { a: { b: true } },
  noSuchMethod: "n",
  type: "t",
  index: "i",
  default: "d",
  token: "a-_Z9",
  folder: "a/.b/..c",
};

// The fewest shapes: no integer, list, map, u64, enum, or union. Its generated code needs few
// helpers, and must still compile under the strictest settings.
const minimal = {
  "x-contract-version": 1,
  "x-frame": { maxBytes: 1024, maxDepth: 2 },
  $defs: {
    Id: { type: "string", maxLength: 8 },
    Thing: {
      type: "object",
      properties: { id: { $ref: "#/$defs/Id", description: "Prose that names u64(x), int(x), _u64(x), and _list(x)." } },
      required: ["id"],
    },
  },
};

// Texts and whether the sample's x-blank calls them blank.
const blankCases = [["", true], [" ", true], ["\u0085 \u2000\u200a", true], ["\u200b", false], ["\t", false], [" a ", false], ["😀", false]];

const tool = (name) => {
  try {
    execFileSync(name, ["--version"], { stdio: "pipe" });
  } catch {
    assert.fail(`${name} is not in PATH. Run the tests through \`mise run client-contract-check\`, which installs the pinned tools.`);
  }
};

const clone = (v) => JSON.parse(JSON.stringify(v));
// Tokens the sample's Token refuses: too short, too long, off its shape, and off it by a character
// that is not ASCII.
const tokenErrors = ["ab", "", "abcdefg", "ab cd", "ab+/", "abé", "😀😀😀", "abc\n", 123];
// Paths the sample's Folder refuses: one from the root, an empty name, `.` and `..` in each place,
// one too long, and NUL in each place.
const folderErrors = ["", "/a", "a/", "a//b", ".", "..", "./a", "a/.", "a/./b", "a/..", "../a", "a/../b", "a/b/c/d/ef", "\0", "a\0b", "a/\0"];
// A root reads a frame's text.
const text = (v) => JSON.stringify(v);
const withField = (key, value) => Object.assign(clone(full), { [key]: value });
const without = (key) => {
  const v = clone(full);
  delete v[key];
  return v;
};

// Frames for the scan, by the rule in README.md ("The scan"): each is the full value with one change
// in its text, and whether the scan takes it. The sample's frame bound is 4096 bytes and its depth 6.
const withText = (extra) => `${text(full).slice(0, -1)},"ignored":${extra}}`;
const padded = (bytes, char = " ") => {
  const base = text(full);
  return base.slice(0, -1) + `,"ignored":"${char.repeat(Math.floor((bytes - Buffer.byteLength(base) - 13) / Buffer.byteLength(char)))}"}`;
};
const scanCases = {
  full: [text(full), true],
  spaces: [` \t\r\n${text(full)}\n `, true],
  safeMax: [withText("9007199254740991"), true],
  safeMin: [withText("-9007199254740991"), true],
  zero: [withText("0"), true],
  escapedPair: [withText('"\\ud83d\\ude00"'), true],
  rawPair: [withText('"\ud83d\ude00"'), true],
  nul: [withText('"\\u0000"'), true],
  sameKeyNested: [withText('{"ignored":1}'), true],
  fraction: [withText("1.0"), false],
  exponent: [withText("1e0"), false],
  upperExponent: [withText("1E0"), false],
  minusZero: [withText("-0"), false],
  aboveSafe: [withText("9007199254740992"), false],
  belowSafe: [withText("-9007199254740992"), false],
  leadingZero: [withText("01"), false],
  plus: [withText("+1"), false],
  bareFraction: [withText(".5"), false],
  infinity: [withText("Infinity"), false],
  keyTwice: [withText('1,"ignored":2'), false],
  keyTwiceByEscape: [withText('1,"\\u0069gnored":2'), false],
  keyTwiceNested: [withText('{"a":1,"a":1}'), false],
  escapedLoneHigh: [withText('"\\ud800"'), false],
  escapedLoneLow: [withText('"\\udc00"'), false],
  escapedHighThenLetter: [withText('"\\ud800\\u0041"'), false],
  escapedReversed: [withText('"\\udc00\\ud800"'), false],
  loneInOverwrittenValue: [withText('"\\ud800","ignored":1'), false],
  loneInKey: [withText('{"\\ud800":1}'), false],
  rawLoneHigh: [withText('"a\ud800"'), false],
  rawLoneLow: [withText('"\udc00"'), false],
  rawLoneInKey: [withText('{"\ud800":1}'), false],
  byteOrderMark: [`\ufeff${text(full)}`, false],
  trailing: [`${text(full)} {}`, false],
  controlCharacter: [withText('"\t"'), false],
  atDepth: [withText("[[[[[]]]]]"), true],
  pastDepth: [withText("[[[[[[]]]]]]"), false],
  atBound: [padded(4096), true],
  pastBound: [padded(4097), false],
  atBoundInTwoByteCharacters: [padded(4096, "é"), true],
  pastBoundInTwoByteCharacters: [padded(4098, "é"), false],
  pastBoundInAstralCharacters: [padded(4100, "😀"), false],
};

describe("generated TypeScript", () => {
  let C;
  let dir;
  before(async () => {
    dir = fs.mkdtempSync(path.join(os.tmpdir(), "schema2code-ts-"));
    fs.writeFileSync(path.join(dir, "sample.ts"), generate(sample).ts);
    C = await import(path.join(dir, "sample.ts"));
  });
  after(() => fs.rmSync(dir, { recursive: true, force: true }));

  const root = (value) => C.decodeRoot(text(value));
  const decodeError = (value, at) =>
    assert.throws(() => root(value), (e) => e instanceof C.ContractDecodeError && e.at === at, `expected an error at ${at}`);

  test("a full value survives decode and encode unchanged", () => {
    assert.deepEqual(C.encodeRoot(root(full)), clone(full));
  });

  test("the contract version is exported", () => assert.equal(C.CONTRACT_VERSION, 7));

  test("the connection's constants are exported", () => {
    const { SUBPROTOCOL, CLIENT_KEY_PREFIX, CLIENT_KEY_MIN, CLIENT_KEY_MAX, PING_AFTER_MS, GIVE_UP_AFTER_MS, GIVE_UP_AFTER_MAX_MS } = C;
    assert.deepEqual([SUBPROTOCOL, CLIENT_KEY_PREFIX, CLIENT_KEY_MIN, CLIENT_KEY_MAX, PING_AFTER_MS, GIVE_UP_AFTER_MS, GIVE_UP_AFTER_MAX_MS], ["sample", "sample.key.", 3, 9, 100, 200, 400]);
  });

  test("blank is what the schema lists, not what trim takes", () => {
    for (const [value, blank] of blankCases) assert.equal(C.isBlank(value), blank, JSON.stringify(value));
  });

  test("a nullable primitive written as a type array", () => {
    assert.equal(root(full).done, false);
    assert.equal("done" in root(without("done")), false);
    assert.equal(root(withField("note", "x")).note, "x");
    assert.equal(C.encodeRoot(root(full)).note, null);
    decodeError(without("note"), "$");
  });

  test("u64 is a bigint at full range, and nothing else is accepted", () => {
    assert.equal(root(full).size, 18446744073709551615n);
    decodeError(withField("size", "18446744073709551616"), "$.size");
    decodeError(withField("size", 5), "$.size");
    decodeError(withField("size", "-1"), "$.size");
    decodeError(withField("size", "01"), "$.size");
    decodeError(withField("size", "000000000000000000001"), "$.size");
    assert.equal(root(withField("size", "0")).size, 0n);
  });

  test("an optional field: absent stays absent, null reads as absent", () => {
    assert.equal("owner" in root(without("owner")), false);
    assert.equal("owner" in root(withField("owner", null)), false);
    assert.equal("owner" in C.encodeRoot(root(without("owner"))), false);
  });

  test("a nullable field must be present, and null stays null", () => {
    assert.equal(root(full).since, null);
    assert.equal(C.encodeRoot(root(full)).since, null);
    decodeError(without("since"), "$");
  });

  test("a field is read from the object itself, never from its prototype", () => {
    decodeError(without("constructor"), "$");
  });

  test("integers are checked against their format's range", () => {
    const bad = clone(full);
    bad.shapes[0].radius = 256;
    decodeError(bad, "$.shapes[0].radius");
    bad.shapes[0].radius = 1.5;
    decodeError(bad, "$");
    assert.throws(() => C.decodeCircle({ shape: "circle", center: { x: 1, y: 2 }, radius: 1.5 }), (e) => e.at === "$.radius");
  });

  test("errors carry the path through nested lists and maps", () => {
    const grid = clone(full);
    grid.grid[1][0] = 3;
    decodeError(grid, "$.grid[1][0]");
    const nested = clone(full);
    nested.nested.a.p.y = "2";
    decodeError(nested, "$.nested.a.p.y");
  });

  test("an unknown enum value keeps what arrived", () => {
    const decoded = root(withField("color", "blue"));
    assert.deepEqual(decoded.color, { raw: "blue" });
    assert.equal(C.encodeRoot(decoded).color, "blue");
    decodeError(withField("color", 1), "$.color");
    decodeError(withField("color", "x".repeat(17)), "$.color");
  });

  test("an unknown union member keeps every field that arrived", () => {
    const decoded = root(full).shapes[3];
    assert.deepEqual(decoded, { shape: "$unknown", raw: { shape: "hexagon", sides: 6 } });
  });

  test("a known member that is malformed fails, it does not become unknown", () => {
    const bad = clone(full);
    delete bad.shapes[1].at;
    decodeError(bad, "$.shapes[1]");
  });

  test("a decoded map holds only what arrived, with no prototype", () => {
    const { nested } = root(full);
    assert.equal(Object.getPrototypeOf(nested), null);
    assert.equal(Object.getPrototypeOf(nested.a), null);
    assert.equal("toString" in nested, false);
    assert.equal(nested.constructor, undefined);
    assert.deepEqual(Object.keys(nested), ["a", "__proto__"]);
    assert.deepEqual(C.encodeRoot(root(full)).nested, JSON.parse(JSON.stringify(full)).nested);
  });

  test("a member's own decoder refuses another member's tag", () => {
    const circle = { shape: "circle", center: { x: 1, y: 2 }, radius: 3 };
    assert.equal(C.decodeCircle(circle).radius, 3);
    assert.throws(() => C.decodeCircle({ ...circle, shape: "dot", at: { x: 0, y: 0 } }), (e) => e.at === "$.shape");
    assert.throws(() => C.decodeShapeDot({ ...circle, at: { x: 0, y: 0 } }), (e) => e.at === "$.shape");
    assert.throws(() => C.decodeShapeEmpty({}), (e) => e.at === "$");
  });

  test("a string is bounded in code points, not in UTF-16 units", () => {
    // Four astral characters are four code points and eight UTF-16 units.
    assert.equal(root(withField("name", "😀😀😀😀")).name, "😀😀😀😀");
    decodeError(withField("name", "abcde"), "$.name");
    decodeError(withField("name", "😀😀😀😀😀"), "$.name");
    decodeError(withField("note", "abcde"), "$.note");
    decodeError(withField("owner", "123456789"), "$.owner");
    decodeError(withField("grid", [["123456789"]]), "$.grid[0][0]");
  });

  test("a branded string is bounded below too, and held to its shape", () => {
    assert.equal(root(withField("token", "abc")).token, "abc");
    assert.equal(root(withField("token", "Az09-_")).token, "Az09-_");
    for (const token of tokenErrors) decodeError(withField("token", token), "$.token");
    for (const folder of ["a", ".a", "..a", "...", "a.", "a/...", "😀/\n"]) assert.equal(root(withField("folder", folder)).folder, folder);
    for (const folder of folderErrors) decodeError(withField("folder", folder), "$.folder");
  });

  test("a list is bounded in items", () => {
    decodeError(withField("grid", [[], [], [], []]), "$.grid");
    decodeError(withField("grid", [["a", "b", "c", "d"]]), "$.grid[0]");
  });

  test("a map is bounded in entries and in the length of each key", () => {
    decodeError(withField("nested", { a: {}, b: {}, c: {} }), "$.nested");
    decodeError(withField("nested", { "0123456789": {} }), "$.nested.0123456789");
    decodeError(withField("nested", { a: { "abcde": { x: 0, y: 0 } } }), "$.nested.a.abcde");
  });

  test("a member without a string tag fails", () => {
    const bad = clone(full);
    bad.shapes[2] = { center: { x: 1, y: 1 } };
    decodeError(bad, "$.shapes[2]");
    bad.shapes[2] = { shape: 3 };
    decodeError(bad, "$.shapes[2].shape");
  });

  test("the scan takes a frame or refuses it at $, by the rule in README.md", () => {
    for (const [name, [frame, takes]] of Object.entries(scanCases)) {
      if (takes) assert.ok(C.decodeRoot(frame), name);
      else assert.throws(() => C.decodeRoot(frame), (e) => e instanceof C.ContractDecodeError && e.at === "$", name);
    }
  });

  test("a choice reads the member its one key names, and refuses both keys or neither", () => {
    const frame = (value) => C.decodeFrame(text(value));
    assert.deepEqual(frame({ tick: "18446744073709551615" }), { tick: 18446744073709551615n });
    assert.deepEqual(frame({ answer: "a" }), { answer: "a" });
    assert.deepEqual(C.encodeFrame(frame({ tick: "1" })), { tick: "1" });
    assert.deepEqual(C.encodeFrame(frame({ answer: "a" })), { answer: "a" });
    for (const value of [{ tick: "1", answer: "a" }, {}, []]) {
      assert.throws(() => frame(value), (e) => e instanceof C.ContractDecodeError && e.at === "$");
    }
    // A choice reads a frame's text, which the scan checks first.
    assert.throws(() => C.decodeFrame('{"answer":"a","x":"\\ud800"}'), (e) => e instanceof C.ContractDecodeError && e.at === "$");
    assert.equal(C.FRAME_DEPTH_MAX, 6);
    assert.equal(C.FRAME_BYTES_MAX, 4096);
  });

  test("an unknown member is a copy within its depth and weight, with whole numbers only", () => {
    const at = (raw) => withField("shapes", [raw]);
    // Weight: 1 for the member, 5 for "shape", 1 + 4 for "blob", 1 for "v", 1 + n for its string.
    const heavy = (n) => at({ shape: "blob", v: "x".repeat(n) });
    assert.equal(root(heavy(64 - 13)).shapes[0].raw.v.length, 51);
    decodeError(heavy(64 - 12), "$.shapes[0].v");
    assert.ok(root(at({ shape: "blob", v: [[]] })));
    decodeError(at({ shape: "blob", v: [[[]]] }), "$.shapes[0].v[0][0]");
    // The scan refuses these first; a union read from a value refuses them on its own.
    decodeError(at({ shape: "blob", v: 1.5 }), "$");
    assert.throws(() => C.decodeShape({ shape: "blob", v: 1.5 }), (e) => e.at === "$.v");
    assert.throws(() => C.decodeShape({ shape: "blob", v: 2 ** 53 }), (e) => e.at === "$.v");
    assert.equal(root(at({ shape: "blob", v: -(2 ** 53 - 1) })).shapes[0].raw.v, -(2 ** 53 - 1));
    assert.ok(Object.is(C.decodeShape({ shape: "blob", v: -0 }).raw.v, 0), "-0 is kept as 0");
    const input = JSON.parse('{"shape": "blob", "__proto__": {"v": 1}}');
    const { raw } = C.decodeShape(input);
    input.shape = "changed";
    assert.equal(raw.shape, "blob", "raw is a copy");
    assert.deepEqual(Object.keys(raw), ["shape", "__proto__"]);
    assert.equal(Object.getPrototypeOf(raw), Object.prototype, "__proto__ is only a key");
  });
});

describe("generated Dart", () => {
  test("behaves like the TypeScript on the same cases", () => {
    tool("dart");
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "schema2code-dart-"));
    try {
      fs.mkdirSync(path.join(dir, "lib"));
      fs.mkdirSync(path.join(dir, "bin"));
      fs.writeFileSync(path.join(dir, "pubspec.yaml"), "name: sample\nenvironment:\n  sdk: ^3.14.0\n");
      fs.writeFileSync(path.join(dir, "lib", "sample.dart"), generate(sample).dart);
      fs.copyFileSync(path.join(here, "testdata", "sample_cases.dart"), path.join(dir, "bin", "main.dart"));
      execFileSync("dart", ["pub", "get", "--offline"], { cwd: dir, stdio: "pipe" });
      // Every case is a frame's text, as the TypeScript reads it.
      const input = JSON.stringify({
        blank: blankCases.map(([value]) => value),
        cases: Object.fromEntries(Object.entries({
          full,
          unknownColor: withField("color", "blue"),
          noSince: without("since"),
          leadingZero: withField("size", "01"),
          circleAsDot: { shape: "dot", center: { x: 1, y: 2 }, radius: 3, at: { x: 0, y: 0 } },
          nameAstral: withField("name", "😀😀😀😀"),
          nameTooLong: withField("name", "😀😀😀😀😀"),
          ownerTooLong: withField("owner", "123456789"),
          gridTooLong: withField("grid", [["a", "b", "c", "d"]]),
          nestedTooMany: withField("nested", { a: {}, b: {}, c: {} }),
          nestedKeyTooLong: withField("nested", { "0123456789": {} }),
          wholeDouble: { shape: "circle", center: { x: 1, y: 2 }, radius: 3.5 },
          unknownTooHeavy: withField("shapes", [{ shape: "blob", v: "x".repeat(64 - 12) }]),
          unknownTooDeep: withField("shapes", [{ shape: "blob", v: [[[]]] }]),
          frameTick: { tick: "7" },
          frameAnswer: { answer: "a" },
          frameBoth: { tick: "7", answer: "a" },
          frameNeither: {},
          ...Object.fromEntries(tokenErrors.map((token, i) => [`token${i}`, withField("token", token)])),
          ...Object.fromEntries(folderErrors.map((folder, i) => [`token_folder${i}`, withField("folder", folder)])),
        }).map(([name, value]) => [name, text(value)])),
        scan: Object.fromEntries(Object.entries(scanCases).map(([name, [frame]]) => [name, frame])),
      });
      const out = JSON.parse(execFileSync("dart", ["run", "bin/main.dart"], { cwd: dir, input, encoding: "utf8" }));
      assert.deepEqual(out.roundTrip, JSON.parse(JSON.stringify(full)));
      assert.equal(out.contractVersion, 7);
      assert.deepEqual(out.connection, ["sample", "sample.key.", 3, 9, 100, 200, 400]);
      assert.deepEqual(out.blank, blankCases.map(([, blank]) => blank));
      assert.equal(out.size, "18446744073709551615");
      assert.equal(out.name, "n", "a field named name keeps its name in Dart");
      assert.equal(out.unknownColor, "blue");
      assert.deepEqual(out.unknownShape, { shape: "hexagon", sides: 6 });
      assert.equal(out.noSinceError, "$");
      assert.equal(out.leadingZeroError, "$.size");
      assert.equal(out.circleAsDotError, "$.shape");
      assert.equal(out.nameAstral, "😀😀😀😀");
      assert.equal(out.nameTooLongError, "$.name");
      assert.equal(out.ownerTooLongError, "$.owner");
      assert.equal(out.gridTooLongError, "$.grid[0]");
      assert.equal(out.nestedTooManyError, "$.nested");
      assert.equal(out.nestedKeyTooLongError, "$.nested.0123456789");
      assert.deepEqual(out.scan, Object.fromEntries(Object.entries(scanCases).map(([name, [, takes]]) => [name, takes ? null : "$"])));
      assert.equal(out.fractionRadiusError, "$.radius");
      assert.equal(out.wholeRadius, 3, "a double that holds a whole number is that number");
      assert.deepEqual(out.unknownWhole, { shape: "blob", v: 0 });
      assert.equal(out.unknownTooHeavyError, "$.shapes[0].v");
      assert.equal(out.unknownTooDeepError, "$.shapes[0].v[0][0]");
      assert.equal(out.unknownFractionError, "$.v");
      assert.deepEqual(out.frames, ["ping 7", "pong a"]);
      assert.deepEqual(out.frameErrors, ["$", "$"]);
      assert.deepEqual(out.tokenErrors, [...tokenErrors.map(() => "$.token"), ...folderErrors.map(() => "$.folder")]);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("generated code compiles under the strictest settings", () => {
  for (const [name, schema] of Object.entries({ sample, minimal })) {
    test(`TypeScript for the ${name} schema`, () => {
      tool("tsc");
      const dir = fs.mkdtempSync(path.join(os.tmpdir(), "schema2code-tsc-"));
      try {
        fs.mkdirSync(path.join(dir, "src"));
        fs.writeFileSync(path.join(dir, "package.json"), '{ "type": "module" }');
        fs.writeFileSync(path.join(dir, "src", "index.ts"), generate(schema).ts);
        fs.copyFileSync(path.join(here, "..", "..", "..", "packages", "client-contract-ts", "tsconfig.json"), path.join(dir, "tsconfig.json"));
        execFileSync("tsc", ["-p", dir], { stdio: "pipe" });
      } catch (e) {
        assert.fail(String(e.stdout ?? e));
      } finally {
        fs.rmSync(dir, { recursive: true, force: true });
      }
    });
    test(`Dart for the ${name} schema`, () => {
      tool("dart");
      const dir = fs.mkdtempSync(path.join(os.tmpdir(), "schema2code-analyze-"));
      try {
        fs.mkdirSync(path.join(dir, "lib"));
        fs.writeFileSync(path.join(dir, "pubspec.yaml"), "name: sample\nenvironment:\n  sdk: ^3.14.0\n");
        fs.copyFileSync(path.join(here, "..", "..", "..", "packages", "client-contract-dart", "analysis_options.yaml"), path.join(dir, "analysis_options.yaml"));
        fs.writeFileSync(path.join(dir, "lib", "sample.dart"), generate(schema).dart);
        execFileSync("dart", ["pub", "get", "--offline"], { cwd: dir, stdio: "pipe" });
        execFileSync("dart", ["analyze", "--fatal-infos"], { cwd: dir, stdio: "pipe" });
      } catch (e) {
        assert.fail(String(e.stdout ?? e));
      } finally {
        fs.rmSync(dir, { recursive: true, force: true });
      }
    });
  }
});

describe("shapes the generator refuses, naming the schema path", () => {
  const withDef = (name, def) => ({ ...sample, $defs: { ...sample.$defs, [name]: def } });
  const withField = (name, schema, required = true) =>
    withDef("Point", { type: "object", properties: { [name]: schema }, required: required ? [name] : [] });
  const refuses = (schema, pattern) =>
    assert.throws(() => generate(schema), (e) => e instanceof UnsupportedSchema && pattern.test(e.message), `expected ${pattern}`);
  const point = "#/\\$defs/Point/properties";

  test("a closed enum", () => refuses(withDef("Color", { type: "string", enum: ["red"] }), /^#\/\$defs\/Color: a closed enum/));
  test("a closed union", () =>
    refuses(withDef("Shape", { anyOf: sample.$defs.Shape.anyOf.slice(0, 3) }), /^#\/\$defs\/Shape: a closed union/));
  test("a union member without a tag", () =>
    refuses(withDef("Shape", { anyOf: [{ type: "object", properties: {} }, { type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 }] }), /^#\/\$defs\/Shape\/anyOf\/0: a union member needs exactly one tag/));
  test("union members with different tag fields", () =>
    refuses(
      withDef("Shape", {
        anyOf: [
          { type: "object", properties: { a: { type: "string", const: "x" } }, required: ["a"] },
          { type: "object", properties: { b: { type: "string", const: "y" } }, required: ["b"] },
          { type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 },
        ],
      }),
      /^#\/\$defs\/Shape: members disagree on the tag field/,
    ));
  test("a tag that is not camelCase", () =>
    refuses(
      withDef("Shape", { anyOf: [{ type: "object", properties: { shape: { type: "string", const: "big-dot" } }, required: ["shape"] }, { type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 }] }),
      /^#\/\$defs\/Shape\/anyOf\/0\/properties\/shape\/const: the tag "big-dot" must be camelCase/,
    ));
  test("a tag that is not required", () =>
    refuses(
      withDef("Shape", { anyOf: [{ type: "object", properties: { shape: { type: "string", const: "dot" } } }, { type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 }] }),
      /^#\/\$defs\/Shape\/anyOf\/0: the tag shape must be required/,
    ));
  test("two members with one tag", () => {
    const dot = { type: "object", properties: { shape: { type: "string", const: "dot" } }, required: ["shape"] };
    refuses(withDef("Shape", { anyOf: [dot, dot, { type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 }] }), /^#\/\$defs\/Shape\/anyOf\/1: the tag "dot" appears twice/);
  });
  test("an unknown member that excludes other tags than the known ones", () => {
    const anyOf = structuredClone(sample.$defs.Shape.anyOf);
    anyOf[3].properties.shape.not.enum = ["circle", "dot"];
    refuses(withDef("Shape", { anyOf }), /^#\/\$defs\/Shape\/anyOf\/3\/properties\/shape: the unknown member must exclude exactly the known tags circle,dot,empty/);
  });
  test("a union with no known member", () =>
    refuses(withDef("Shape", { anyOf: [{ type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 }] }), /^#\/\$defs\/Shape: a union needs at least one known member/));
  test("a struct that is a member of two unions", () =>
    refuses(withDef("Other", { anyOf: [sample.$defs.Shape.anyOf[0], { type: "object", additionalProperties: true, "x-maxDepth": 1, "x-maxWeight": 1 }] }), /^#\/\$defs\/Other\/anyOf\/0: Circle is already a member of #\/\$defs\/Shape/));
  test("an open enum whose unknown value has no maxLength", () =>
    refuses(withDef("Color", { anyOf: [{ type: "string", enum: ["red"] }, { type: "string" }] }), /^#\/\$defs\/Color\/anyOf\/1: a string needs a maxLength/));
  test("an enum value twice", () =>
    refuses(withDef("Color", { anyOf: [{ type: "string", enum: ["red", "red"] }, { type: "string", maxLength: 1 }] }), /^#\/\$defs\/Color\/anyOf\/0\/enum\/1: the value "red" appears twice/));
  test("a 64-bit integer", () => refuses(withField("x", { type: "integer", format: "uint64" }), new RegExp(`^${point}/x/format: integer format uint64`)));
  test("a minimum that narrows the integer format", () =>
    refuses(withField("x", { type: "integer", format: "uint8", minimum: 1 }), new RegExp(`^${point}/x/minimum: 1 narrows uint8`)));
  test("a maximum that narrows the integer format", () =>
    refuses(withField("x", { type: "integer", format: "int32", maximum: 10 }), new RegExp(`^${point}/x/maximum: 10 narrows int32`)));
  test("a format on a string", () =>
    refuses(withField("x", { type: "string", format: "date-time" }), new RegExp(`^${point}/x/format: keyword "format" is not supported here`)));
  test("a keyword beside a $ref", () =>
    refuses(withField("x", { $ref: "#/$defs/Id", pattern: "^a$" }), new RegExp(`^${point}/x/pattern: keyword "pattern" is not supported here`)));
  test("a field that may be absent but is not an Option, as #[serde(default)] makes it", () =>
    refuses(withField("x", { type: "array", maxItems: 1, items: { type: "string", maxLength: 1 }, default: [] }, false), new RegExp(`^${point}/x/default: keyword "default"`)));
  test("a field that may be absent but is not an Option, without a default keyword", () =>
    refuses(withField("x", { type: "string", maxLength: 1 }, false), new RegExp(`^${point}/x: a field that may be absent must be an Option`)));
  test("a description inside a nested schema, which no doc comment would carry", () =>
    refuses(withField("x", { type: "array", maxItems: 1, items: { type: "string", maxLength: 1, description: "lost" } }), new RegExp(`^${point}/x/items/description: keyword "description" is not supported here`)));
  test("a required field that is not a property", () =>
    refuses(withDef("Point", { type: "object", properties: {}, required: ["x"] }), /^#\/\$defs\/Point\/required: x is required but is not a property/));
  test("a float", () => refuses(withField("x", { type: "number" }), new RegExp(`^${point}/x: field schema`)));
  test("an inline object", () => refuses(withField("x", { type: "object", properties: {} }), new RegExp(`^${point}/x: an inline object`)));
  test("a schema that accepts anything", () => refuses(withField("x", {}), new RegExp(`^${point}/x: field schema`)));
  test("a string pattern other than u64", () => refuses(withDef("Id", { type: "string", pattern: "^a$" }), /^#\/\$defs\/Id: a string needs a maxLength/));
  test("a string pattern outside the list of shapes", () =>
    refuses(withDef("Id", { type: "string", maxLength: 8, pattern: "^a$" }), /^#\/\$defs\/Id\/pattern: string pattern \^a\$ is not supported/));
  test("a least length past the bound", () =>
    refuses(withDef("Id", { type: "string", maxLength: 8, minLength: 9 }), /^#\/\$defs\/Id\/minLength: is more than maxLength/));
  test("a least length on a string that is not a type of its own", () =>
    refuses(withField("x", { type: "string", maxLength: 8, minLength: 1 }), new RegExp(`^${point}/x/minLength: keyword "minLength"`)));
  test("a keyword it does not understand", () =>
    refuses(withDef("Id", { type: "string", maxLength: 8, contentEncoding: "base64" }), /^#\/\$defs\/Id\/contentEncoding: keyword "contentEncoding" is not supported here/));
  test("a oneOf without a key per member", () =>
    refuses(withDef("Shape", { oneOf: sample.$defs.Shape.anyOf }), /^#\/\$defs\/Shape\/x-keys: a choice needs one camelCase key per member/));
  test("a choice that is not a root", () =>
    refuses({ ...sample, "x-roots": ["Root", "Ping", "Pong"] }, /^#\/\$defs\/Frame: a choice is a whole frame: list it in x-roots/));
  test("a choice member that is not a root", () =>
    refuses({ ...sample, "x-roots": ["Root", "Frame", "Ping"] }, /^#\/\$defs\/Frame\/oneOf\/1: Pong is a whole frame: list it in x-roots/));
  test("a choice member that does not require its key", () =>
    refuses(withDef("Pong", { type: "object", properties: { answer: { anyOf: [{ $ref: "#/$defs/Id" }, { type: "null" }] } }, required: ["answer"] }), /^#\/\$defs\/Frame\/oneOf\/1: Pong needs the required field answer/));
  test("a choice member that has another member's key", () =>
    refuses(
      withDef("Pong", { type: "object", properties: { answer: { $ref: "#/$defs/Id" }, tick: { $ref: "#/$defs/Big" } }, required: ["answer", "tick"] }),
      /^#\/\$defs\/Frame\/oneOf\/1: Pong has the field tick, which tells Ping apart/,
    ));
  test("a $ref to nothing", () => refuses(withField("x", { $ref: "#/$defs/Nope" }), new RegExp(`^${point}/x/\\$ref: no type Nope`)));
  test("a field name that is not camelCase", () => refuses(withField("x_y", { type: "string", maxLength: 1 }), new RegExp(`^${point}/x_y: a field name must be camelCase`)));
  test("a union member struct used as a field too", () =>
    refuses(withField("c", { $ref: "#/$defs/Circle" }), /^#\/\$defs\/Circle: a union member struct cannot also be a field type/));
  test("a string field without a maxLength", () =>
    refuses(withField("x", { type: "string" }), new RegExp(`^${point}/x: a string needs a maxLength`)));
  test("a branded string without a maxLength", () =>
    refuses(withDef("Id", { type: "string" }), /^#\/\$defs\/Id: a string needs a maxLength/));
  test("a maxLength that is not a whole number of characters", () =>
    refuses(withField("x", { type: "string", maxLength: 1.5 }), new RegExp(`^${point}/x/maxLength: must be an integer from 0`)));
  test("a list without a maxItems", () =>
    refuses(withField("x", { type: "array", items: { $ref: "#/$defs/Id" } }), new RegExp(`^${point}/x: a list needs a maxItems`)));
  test("a map without a maxProperties", () =>
    refuses(withField("x", { type: "object", propertyNames: { maxLength: 1 }, additionalProperties: { type: "boolean" } }), new RegExp(`^${point}/x: a map needs a maxProperties`)));
  test("a map without a bound on its keys", () =>
    refuses(withField("x", { type: "object", maxProperties: 1, additionalProperties: { type: "boolean" } }), new RegExp(`^${point}/x: a map needs propertyNames with a maxLength`)));
  test("a key schema that says more than a maxLength", () =>
    refuses(withField("x", { type: "object", maxProperties: 1, propertyNames: { maxLength: 1, pattern: "^a$" }, additionalProperties: { type: "boolean" } }), new RegExp(`^${point}/x/propertyNames/pattern: keyword "pattern" is not supported here`)));
  test("a missing contract version", () => refuses({ ...sample, "x-contract-version": undefined }, /^#\/x-contract-version: must be a positive integer/));
  test("a missing frame bound", () => refuses({ ...sample, "x-frame": undefined }, /^#\/x-frame: expected a schema object/));
  test("a connection without one of its values", () =>
    refuses({ ...sample, "x-connection": { ...sample["x-connection"], pingAfterMs: undefined } }, /^#\/x-connection\/pingAfterMs: must be an integer from 0/));
  test("a connection with a value it does not know", () =>
    refuses({ ...sample, "x-connection": { ...sample["x-connection"], color: 1 } }, /^#\/x-connection\/color: keyword "color" is not supported here/));
  test("a subprotocol that is not one plain token", () =>
    refuses({ ...sample, "x-connection": { ...sample["x-connection"], subprotocol: "a b" } }, /^#\/x-connection\/subprotocol: must be letters, digits, and dots/));
  test("blank ranges out of order", () =>
    refuses({ ...sample, "x-blank": [[133, 133], [32, 32]] }, /^#\/x-blank\/1: must be a \[first, last\] pair of code points, after the one before it/));
  test("blank ranges that reach the surrogates", () =>
    refuses({ ...sample, "x-blank": [[32, 0xd800]] }, /^#\/x-blank\/0: must be/));
  test("an unknown member without its bound", () => {
    const schema = clone(sample);
    delete schema.$defs.Shape.anyOf[3]["x-maxWeight"];
    refuses(schema, /^#\/\$defs\/Shape\/anyOf\/3: an unknown member needs x-maxDepth and x-maxWeight/);
  });
  test("a doc comment with a carriage return, which ends a Dart doc comment", () =>
    refuses(withDef("Id", { type: "string", maxLength: 1, description: "one\r  bool x = true;" }), /^#\/\$defs\/Id\/description: .*carriage return/));
  test("a doc comment with a line separator", () =>
    refuses(withField("x", { type: "string", maxLength: 1, description: "one\u2028two" }), new RegExp(`^${point}/x/description: .*carriage return`)));
  test("a type name the generated code uses", () => {
    refuses(withDef("Error", { type: "string", maxLength: 1 }), /^#\/\$defs\/Error: Error is a name the generated code or its language already uses/);
    refuses(withDef("Object", { type: "string", maxLength: 1 }), /^#\/\$defs\/Object: Object is a name/);
    refuses(withDef("ContractDecodeError", { type: "string", maxLength: 1 }), /^#\/\$defs\/ContractDecodeError: ContractDecodeError is a name/);
  });
  test("a type name another type generates", () => {
    refuses(withDef("ShapeDot", { type: "string", maxLength: 1 }), /^#\/\$defs\/Shape\/anyOf\/1: ShapeDot is generated twice, also for #\/\$defs\/ShapeDot/);
    refuses(withDef("ColorUnknown", { type: "string", maxLength: 1 }), /^#\/\$defs\/Color: ColorUnknown is generated twice, also for #\/\$defs\/ColorUnknown/);
    refuses(withDef("ColorKnown", { type: "string", maxLength: 1 }), /^#\/\$defs\/Color: ColorKnown is generated twice, also for #\/\$defs\/ColorKnown/);
  });
});

test("the real contract generates no any and no dynamic", () => {
  const schema = JSON.parse(fs.readFileSync(path.join(here, "..", "schema.json"), "utf8"));
  const { ts, dart } = generate(schema);
  assert.doesNotMatch(ts, /\bany\b/);
  assert.doesNotMatch(dart, /\bdynamic\b/);
});
