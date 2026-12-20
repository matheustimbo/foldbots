// Tests of the generator on its own: what the generated code does with each shape it supports,
// and a loud failure for each shape it does not.
//
//   node --test crates/client-contract/codegen/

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
  "x-roots": ["Root"],
  $defs: {
    Id: { type: "string" },
    Big: { type: "string", pattern: "^(0|[1-9][0-9]{0,19})$" },
    Color: {
      anyOf: [
        { type: "string", enum: ["red", "green"] },
        { type: "string", const: "values", description: "A name Dart reserves." },
        { type: "string" },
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
        { type: "object", additionalProperties: true },
      ],
    },
    Root: {
      type: "object",
      properties: {
        name: { type: "string" },
        ok: { type: "boolean" },
        constructor: { type: "string" },
        size: { $ref: "#/$defs/Big" },
        owner: { anyOf: [{ $ref: "#/$defs/Id" }, { type: "null" }] },
        since: { anyOf: [{ $ref: "#/$defs/Big" }, { type: "null" }] },
        grid: { type: "array", items: { type: "array", items: { $ref: "#/$defs/Id" } } },
        nested: { type: "object", additionalProperties: { type: "object", additionalProperties: { $ref: "#/$defs/Point" } } },
        color: { $ref: "#/$defs/Color" },
        shapes: { type: "array", items: { $ref: "#/$defs/Shape" } },
        // schemars writes a nullable primitive as a type array.
        done: { type: ["boolean", "null"] },
        note: { type: ["string", "null"] },
      },
      required: ["name", "ok", "constructor", "size", "since", "grid", "nested", "color", "shapes", "note"],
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
};

// The fewest shapes: no integer, list, map, u64, enum, or union. Its generated code needs few
// helpers, and must still compile under the strictest settings.
const minimal = {
  "x-contract-version": 1,
  $defs: { Id: { type: "string" }, Thing: { type: "object", properties: { id: { $ref: "#/$defs/Id" } }, required: ["id"] } },
};

const tool = (name) => {
  try {
    execFileSync(name, ["--version"], { stdio: "pipe" });
  } catch {
    assert.fail(`${name} is not in PATH. Run \`mise install\` and run the tests through \`mise exec\`.`);
  }
};

const clone = (v) => JSON.parse(JSON.stringify(v));
const withField = (key, value) => Object.assign(clone(full), { [key]: value });
const without = (key) => {
  const v = clone(full);
  delete v[key];
  return v;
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

  const decodeError = (value, at) =>
    assert.throws(() => C.decodeRoot(value), (e) => e instanceof C.ContractDecodeError && e.at === at, `expected an error at ${at}`);

  test("a full value survives decode and encode unchanged", () => {
    const parsed = JSON.parse(JSON.stringify(full));
    assert.deepEqual(C.encodeRoot(C.decodeRoot(parsed)), parsed);
  });

  test("the contract version is exported", () => assert.equal(C.CONTRACT_VERSION, 7));

  test("a nullable primitive written as a type array", () => {
    assert.equal(C.decodeRoot(full).done, false);
    assert.equal("done" in C.decodeRoot(without("done")), false);
    assert.equal(C.decodeRoot(withField("note", "x")).note, "x");
    assert.equal(C.encodeRoot(C.decodeRoot(full)).note, null);
    decodeError(without("note"), "$");
  });

  test("u64 is a bigint at full range, and nothing else is accepted", () => {
    assert.equal(C.decodeRoot(full).size, 18446744073709551615n);
    decodeError(withField("size", "18446744073709551616"), "$.size");
    decodeError(withField("size", 5), "$.size");
    decodeError(withField("size", "-1"), "$.size");
    decodeError(withField("size", "01"), "$.size");
    decodeError(withField("size", "000000000000000000001"), "$.size");
    assert.equal(C.decodeRoot(withField("size", "0")).size, 0n);
  });

  test("an optional field: absent stays absent, null reads as absent", () => {
    assert.equal("owner" in C.decodeRoot(without("owner")), false);
    assert.equal("owner" in C.decodeRoot(withField("owner", null)), false);
    assert.equal("owner" in C.encodeRoot(C.decodeRoot(without("owner"))), false);
  });

  test("a nullable field must be present, and null stays null", () => {
    assert.equal(C.decodeRoot(full).since, null);
    assert.equal(C.encodeRoot(C.decodeRoot(full)).since, null);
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
    decodeError(bad, "$.shapes[0].radius");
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
    const decoded = C.decodeRoot(withField("color", "blue"));
    assert.deepEqual(decoded.color, { raw: "blue" });
    assert.equal(C.encodeRoot(decoded).color, "blue");
    decodeError(withField("color", 1), "$.color");
  });

  test("an unknown union member keeps every field that arrived", () => {
    const decoded = C.decodeRoot(full).shapes[3];
    assert.deepEqual(decoded, { shape: "$unknown", raw: { shape: "hexagon", sides: 6 } });
  });

  test("a known member that is malformed fails, it does not become unknown", () => {
    const bad = clone(full);
    delete bad.shapes[1].at;
    decodeError(bad, "$.shapes[1]");
  });

  test("a decoded map holds only what arrived, with no prototype", () => {
    const { nested } = C.decodeRoot(full);
    assert.equal(Object.getPrototypeOf(nested), null);
    assert.equal(Object.getPrototypeOf(nested.a), null);
    assert.equal("toString" in nested, false);
    assert.equal(nested.constructor, undefined);
    assert.deepEqual(Object.keys(nested), ["a", "__proto__"]);
    assert.deepEqual(C.encodeRoot(C.decodeRoot(full)).nested, JSON.parse(JSON.stringify(full)).nested);
  });

  test("a member's own decoder refuses another member's tag", () => {
    const circle = { shape: "circle", center: { x: 1, y: 2 }, radius: 3 };
    assert.equal(C.decodeCircle(circle).radius, 3);
    assert.throws(() => C.decodeCircle({ ...circle, shape: "dot", at: { x: 0, y: 0 } }), (e) => e.at === "$.shape");
    assert.throws(() => C.decodeShapeDot({ ...circle, at: { x: 0, y: 0 } }), (e) => e.at === "$.shape");
    assert.throws(() => C.decodeShapeEmpty({}), (e) => e.at === "$");
  });

  test("a member without a string tag fails", () => {
    const bad = clone(full);
    bad.shapes[2] = { center: { x: 1, y: 1 } };
    decodeError(bad, "$.shapes[2]");
    bad.shapes[2] = { shape: 3 };
    decodeError(bad, "$.shapes[2].shape");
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
      const input = JSON.stringify({
        full,
        unknownColor: withField("color", "blue"),
        noSince: without("since"),
        leadingZero: withField("size", "01"),
        circleAsDot: { shape: "dot", center: { x: 1, y: 2 }, radius: 3, at: { x: 0, y: 0 } },
      });
      const out = JSON.parse(execFileSync("dart", ["run", "bin/main.dart"], { cwd: dir, input, encoding: "utf8" }));
      assert.deepEqual(out.roundTrip, JSON.parse(JSON.stringify(full)));
      assert.equal(out.contractVersion, 7);
      assert.equal(out.size, "18446744073709551615");
      assert.equal(out.unknownColor, "blue");
      assert.deepEqual(out.unknownShape, { shape: "hexagon", sides: 6 });
      assert.equal(out.noSinceError, "$");
      assert.equal(out.leadingZeroError, "$.size");
      assert.equal(out.circleAsDotError, "$.shape");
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

describe("shapes the generator refuses", () => {
  const withDef = (name, def) => ({ ...sample, $defs: { ...sample.$defs, [name]: def } });
  const refuses = (schema, pattern) =>
    assert.throws(() => generate(schema), (e) => e instanceof UnsupportedSchema && pattern.test(e.message), `expected ${pattern}`);

  test("a closed enum", () => refuses(withDef("Color", { type: "string", enum: ["red"] }), /^Color: a closed enum/));
  test("a closed union", () =>
    refuses(withDef("Shape", { anyOf: sample.$defs.Shape.anyOf.slice(0, 3) }), /^Shape: a closed union/));
  test("a union member without a tag", () =>
    refuses(withDef("Shape", { anyOf: [{ type: "object", properties: {} }, { type: "object", additionalProperties: true }] }), /^Shape: member .* needs exactly one string tag/));
  test("union members with different tag fields", () =>
    refuses(
      withDef("Shape", {
        anyOf: [
          { type: "object", properties: { a: { type: "string", const: "x" } } },
          { type: "object", properties: { b: { type: "string", const: "y" } } },
          { type: "object", additionalProperties: true },
        ],
      }),
      /^Shape: members disagree on the tag field/,
    ));
  test("a 64-bit integer", () =>
    refuses(withDef("Point", { type: "object", properties: { x: { type: "integer", format: "uint64" } } }), /^Point\.x: integer format uint64/));
  test("a float", () => refuses(withDef("Point", { type: "object", properties: { x: { type: "number" } } }), /^Point\.x: field schema/));
  test("an inline object", () =>
    refuses(withDef("Point", { type: "object", properties: { x: { type: "object", properties: {} } } }), /^Point\.x: field schema/));
  test("a schema that accepts anything", () => refuses(withDef("Point", { type: "object", properties: { x: {} } }), /^Point\.x: field schema/));
  test("a string pattern other than u64", () => refuses(withDef("Id", { type: "string", pattern: "^a$" }), /^Id: string pattern/));
  test("a keyword it does not understand", () =>
    refuses(withDef("Id", { type: "string", minLength: 1 }), /^schema\.Id: keyword "minLength"/));
  test("oneOf, which this generator does not read", () =>
    refuses(withDef("Shape", { oneOf: sample.$defs.Shape.anyOf }), /keyword "oneOf"/));
  test("a $ref to nothing", () =>
    refuses(withDef("Point", { type: "object", properties: { x: { $ref: "#/$defs/Nope" } } }), /^Point\.x: \$ref to missing Nope/));
  test("a field name that is not camelCase", () =>
    refuses(withDef("Point", { type: "object", properties: { x_y: { type: "string" } } }), /^Point\.x_y: a field name/));
  test("a union member struct used as a field too", () =>
    refuses(withDef("Point", { type: "object", properties: { c: { $ref: "#/$defs/Circle" } } }), /^Circle: a union member struct/));
  test("a missing contract version", () => refuses({ ...sample, "x-contract-version": undefined }, /x-contract-version/));
});

test("the real contract generates no any and no dynamic", () => {
  const schema = JSON.parse(fs.readFileSync(path.join(here, "..", "schema.json"), "utf8"));
  const { ts, dart } = generate(schema);
  assert.doesNotMatch(ts, /\bany\b/);
  assert.doesNotMatch(dart, /\bdynamic\b/);
});
