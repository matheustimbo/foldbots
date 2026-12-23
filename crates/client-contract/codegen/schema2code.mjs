// Generates the TypeScript and Dart client types from the contract's JSON Schema.
//
//   node schema2code.mjs <schema.json> --ts <out.ts> --dart <out.dart>
//
// The schema comes from the Rust types (schemars). This generator accepts only the shapes the
// contract uses, read in `readSchema`, and throws on anything else with the JSON Pointer of the
// node: a new shape never turns into a silent `any` or `dynamic`, and no keyword is dropped. It
// is not a JSON Schema implementation. No dependencies.

import fs from "node:fs";

export class UnsupportedSchema extends Error {}

const unsupported = (where, why) => {
  throw new UnsupportedSchema(`${where}: ${why}`);
};

// ---------- reading the schema into a model ----------
//
// Each node is read as exactly one shape, and a shape names every keyword it may hold. A keyword
// the shape does not translate stops generation, with the node's JSON Pointer, instead of being
// dropped: dropping one would make TypeScript and Dart looser than Rust without a trace.

// One spelling per number: no sign, no leading zero. The value is checked against u64::MAX too.
const U64_PATTERN = "^(0|[1-9][0-9]{0,19})$";
// The shapes a branded string may have. Each is anchored and written in ASCII, made of classes,
// groups, alternatives, and repeats, which JavaScript's and Dart's regular expressions read alike,
// and holds a `/` only inside a class, where it does not end JavaScript's `/.../`;
// src/scalar.rs checks each by hand, and the differential set (scripts/client-contract-
// differential.mjs) holds strings on both sides of each.
const BRAND_PATTERNS = new Set([
  "^[A-Za-z0-9_-]*$", // base64url, without padding
  // An RFC 3339 instant in UTC, in one shape: crates/client-contract/src/scalar.rs, Timestamp.
  "^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\\.[0-9]{1,9})?Z$",
  // One name of a folder, and names with `/` between: scalar.rs, FolderName and FolderPath. Half of a
  // surrogate pair is none of `/`, `.`, and NUL, so to read by UTF-16 unit changes nothing.
  "^([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*$",
  "^([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*([/]([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*)*$",
]);
const INT_RANGES = {
  int8: [-(2 ** 7), 2 ** 7 - 1], uint8: [0, 2 ** 8 - 1],
  int16: [-(2 ** 15), 2 ** 15 - 1], uint16: [0, 2 ** 16 - 1],
  int32: [-(2 ** 31), 2 ** 31 - 1], uint32: [0, 2 ** 32 - 1],
};
const TYPE_NAME = /^[A-Z][A-Za-z0-9]*$/;
const FIELD_NAME = /^[a-z][A-Za-z0-9]*$/;
// A doc comment holds any text but a line break other than \n: Dart ends a `///` comment at \r,
// and JavaScript treats U+2028 and U+2029 as line breaks.
const UNSAFE_DOC = /[\u0000-\u0008\u000b-\u001f\u007f\u2028\u2029]/;
// Type names the generated code refers to, or that a generated declaration extends, in either
// language. A contract type with one of these names would shadow it.
const TAKEN_TYPE_NAMES = new Set([
  "ContractDecodeError",
  "Array", "BigInt", "Error", "Number", "Object", "Readonly", "Record", // TypeScript
  "Enum", "Exception", "Function", "List", "Map", "MapEntry", "Never", "RegExp", "String", // Dart
]);

const pointer = (where, ...keys) => [where, ...keys.map((k) => String(k).replaceAll("~", "~0").replaceAll("/", "~1"))].join("/");
const pascal = (s) => s[0].toUpperCase() + s.slice(1);
const isSchema = (node) => typeof node === "object" && node !== null && !Array.isArray(node);

// Every string, list, and map carries its bound, so no input of the contract is unbounded. A bound
// is a whole number from 0 to 2^31 - 1. A string is counted in Unicode code points, as JSON Schema
// counts `maxLength`, so the three languages agree on non-ASCII text.
function bound(node, key, where) {
  const n = node[key];
  if (!Number.isInteger(n) || n < 0 || n > 2 ** 31 - 1) unsupported(pointer(where, key), "must be an integer from 0 to 2^31 - 1");
  return n;
}

// Refuses any keyword of `node` outside `allowed`.
function only(node, where, allowed) {
  if (!isSchema(node)) unsupported(where, "expected a schema object");
  for (const key of Object.keys(node)) if (!allowed.includes(key)) unsupported(pointer(where, key), `keyword "${key}" is not supported here`);
}

function docOf(node, where) {
  const doc = node.description;
  if (doc === undefined) return undefined;
  const at = pointer(where, "description");
  if (typeof doc !== "string") unsupported(at, "a description must be a string");
  if (UNSAFE_DOC.test(doc)) unsupported(at, "has a carriage return or another control character, which would end a doc comment early");
  return doc;
}

// The connection's constants, each with its doc and its name in both languages.
const CONNECTION = [
  ["subprotocol", "The WebSocket subprotocol every client offers, and the one the service answers with."],
  ["clientKeyPrefix", "What the offered subprotocol that carries the client's key starts with."],
  ["clientKeyMin", "The least characters of a client's key."],
  ["clientKeyMax", "The most characters of a client's key."],
  ["pingAfterMs", "How long a client hears nothing before it sends a ping, in milliseconds."],
  ["giveUpAfterMs", "How long a client then still waits for a frame before it gives the connection up, in milliseconds."],
  ["giveUpAfterMaxMs", "The longest a client waits so on connections that follow one it gave up for silence, in milliseconds."],
];
const upperSnake = (name) => name.replace(/[A-Z]/g, (c) => `_${c}`).toUpperCase();

function readConnection(node) {
  const at = "#/x-connection";
  only(node, at, CONNECTION.map(([name]) => name));
  return CONNECTION.map(([name, doc]) => {
    if (name !== "subprotocol" && name !== "clientKeyPrefix") return { name, doc, value: bound(node, name, at) };
    const value = node[name];
    if (typeof value !== "string" || !/^[A-Za-z0-9.]+$/.test(value)) unsupported(pointer(at, name), "must be letters, digits, and dots");
    return { name, doc, value };
  });
}

// The blank characters, as [first, last] ranges of code points. None is a surrogate or beyond
// the 16-bit characters, so TypeScript and Dart test a text one UTF-16 unit at a time.
function readBlank(ranges) {
  if (!Array.isArray(ranges) || ranges.length === 0) unsupported("#/x-blank", "must be a list of ranges");
  let before = -1;
  ranges.forEach((range, i) => {
    const [first, last] = Array.isArray(range) && range.length === 2 ? range : [];
    const plain = Number.isInteger(first) && Number.isInteger(last) && last <= 0xffff && !(first <= 0xdfff && last >= 0xd800);
    if (!plain || first <= before || last < first) {
      unsupported(`#/x-blank/${i}`, "must be a [first, last] pair of code points, after the one before it, without a surrogate");
    }
    before = last;
  });
  return ranges;
}

const hex = (n) => `0x${n.toString(16).padStart(4, "0")}`;
const BLANK_DOC = "Whether a text holds nothing but the characters the contract calls blank. The empty text is blank. A language's own `trim` takes other characters: do not use it for this.";

/**
 * The model: named types, each one of
 *   { kind: "u64" } | { kind: "brand", max, min, pattern } | { kind: "enum", values: [{ value, doc }], unknownDoc, max }
 *   | { kind: "object", fields } | { kind: "union", tag, members: [{ name, tag, fields, doc }], unknownDoc, unknown: { depth, weight } }
 * and each with a `doc` and the `where` it was read from.
 * A field is { name, type, presence: "required" | "nullable" | "optional", doc }.
 * A type expression is { k: "ref", name } | { k: "str", max } | { k: "bool" } | { k: "int", min, max }
 *   | { k: "list", of, max } | { k: "map", of, max, keyMax }. A brand also has its `max`.
 */
export function readSchema(schema) {
  only(schema, "#", ["$schema", "$comment", "title", "x-contract-version", "x-roots", "x-frame", "x-connection", "x-blank", "$defs"]);
  const version = schema["x-contract-version"];
  if (!Number.isInteger(version) || version < 1) unsupported("#/x-contract-version", "must be a positive integer");
  // What every reader checks on a whole frame: its size in bytes, which the transport checks before
  // parsing, and how deep it nests, which every root decoder checks.
  const frame = schema["x-frame"];
  only(frame, "#/x-frame", ["maxBytes", "maxDepth"]);
  const limits = { maxBytes: bound(frame, "maxBytes", "#/x-frame"), maxDepth: bound(frame, "maxDepth", "#/x-frame") };
  const connection = schema["x-connection"] === undefined ? undefined : readConnection(schema["x-connection"]);
  const blank = schema["x-blank"] === undefined ? undefined : readBlank(schema["x-blank"]);
  const defs = schema.$defs;
  if (!isSchema(defs)) unsupported("#/$defs", "expected an object of definitions");

  const refName = (ref, where) => {
    const name = typeof ref === "string" && ref.startsWith("#/$defs/") ? ref.slice("#/$defs/".length) : unsupported(where, `$ref ${ref} is not local`);
    return defs[name] ? name : unsupported(where, `no type ${name}`);
  };

  // The type of a field, an array item, or a map value. Only a field carries a description, and
  // `field` takes it off first.
  const typeOf = (p, where) => {
    if (!isSchema(p)) unsupported(where, "expected a schema object");
    if (p.$ref !== undefined) {
      only(p, where, ["$ref"]);
      return { k: "ref", name: refName(p.$ref, pointer(where, "$ref")) };
    }
    switch (p.type) {
      case "string":
        only(p, where, ["type", "maxLength"]);
        if (p.maxLength === undefined) unsupported(where, "a string needs a maxLength");
        return { k: "str", max: bound(p, "maxLength", where) };
      case "boolean":
        only(p, where, ["type"]);
        return { k: "bool" };
      case "integer": {
        only(p, where, ["type", "format", "minimum", "maximum"]);
        const range = INT_RANGES[p.format] ?? unsupported(pointer(where, "format"), `integer format ${p.format} is not supported; a 64-bit integer is a Uint64`);
        for (const [key, bound] of [["minimum", range[0]], ["maximum", range[1]]]) {
          if (p[key] !== undefined && p[key] !== bound) unsupported(pointer(where, key), `${p[key]} narrows ${p.format}, and the generator does not translate it`);
        }
        return { k: "int", min: range[0], max: range[1] };
      }
      case "array":
        only(p, where, ["type", "items", "maxItems"]);
        if (p.maxItems === undefined) unsupported(where, "a list needs a maxItems");
        return { k: "list", of: typeOf(p.items, pointer(where, "items")), max: bound(p, "maxItems", where) };
      case "object": {
        if (p.properties !== undefined || !isSchema(p.additionalProperties)) unsupported(where, "an inline object is not supported; name the type in Rust");
        only(p, where, ["type", "additionalProperties", "maxProperties", "propertyNames"]);
        if (p.maxProperties === undefined) unsupported(where, "a map needs a maxProperties");
        if (!isSchema(p.propertyNames) || p.propertyNames.maxLength === undefined) unsupported(where, "a map needs propertyNames with a maxLength");
        const keys = pointer(where, "propertyNames");
        only(p.propertyNames, keys, ["maxLength"]);
        return {
          k: "map",
          of: typeOf(p.additionalProperties, pointer(where, "additionalProperties")),
          max: bound(p, "maxProperties", where),
          keyMax: bound(p.propertyNames, "maxLength", keys),
        };
      }
      default:
        return unsupported(where, `field schema ${JSON.stringify(p)} is not supported; name the type in Rust`);
    }
  };

  // The inner schema of a nullable field: `anyOf: [T, {type: "null"}]`, or for a primitive
  // `type: [T, "null"]`. Null when the field is not nullable.
  const nullableOf = (p, where) => {
    const isNull = (a) => isSchema(a) && a.type === "null" && Object.keys(a).length === 1;
    if (Array.isArray(p.anyOf) && p.anyOf.length === 2 && p.anyOf.some(isNull)) {
      only(p, where, ["anyOf"]);
      const i = p.anyOf.findIndex((a) => !isNull(a));
      return { schema: p.anyOf[i], where: pointer(where, "anyOf", i) };
    }
    if (Array.isArray(p.type) && p.type.length === 2 && p.type.includes("null")) {
      return { schema: { ...p, type: p.type.find((t) => t !== "null") }, where };
    }
    return null;
  };

  const fieldsOf = (obj, where, tag) => {
    const properties = obj.properties ?? {};
    if (!isSchema(properties)) unsupported(pointer(where, "properties"), "expected an object of properties");
    const required = new Set(obj.required ?? []);
    for (const name of required) if (!Object.hasOwn(properties, name)) unsupported(pointer(where, "required"), `${name} is required but is not a property`);
    return Object.entries(properties)
      .filter(([name]) => name !== tag)
      .map(([name, p]) => {
        const at = pointer(where, "properties", name);
        if (!FIELD_NAME.test(name)) unsupported(at, "a field name must be camelCase");
        if (!isSchema(p)) unsupported(at, "expected a schema object");
        const doc = docOf(p, at);
        const { description, ...shape } = p;
        const inner = nullableOf(shape, at);
        const type = inner ? typeOf(inner.schema, inner.where) : typeOf(shape, at);
        // #[serde(default)] on a non-Option field: Rust fills in the default, and the generated
        // code would leave the field out.
        if (!required.has(name) && !inner) unsupported(at, "a field that may be absent must be an Option; the generator does not translate #[serde(default)] on another type");
        const presence = !required.has(name) ? "optional" : inner ? "nullable" : "required";
        return { name, type, presence, doc };
      });
  };

  const readEnum = (name, d, where) => {
    const values = [];
    const open = [];
    d.anyOf.forEach((m, i) => {
      const at = pointer(where, "anyOf", i);
      if (m.enum !== undefined) {
        only(m, at, ["type", "enum"]);
        if (!Array.isArray(m.enum)) unsupported(pointer(at, "enum"), "expected an array");
        m.enum.forEach((value, j) => values.push({ value, at: pointer(at, "enum", j) }));
      } else if (m.const !== undefined) {
        only(m, at, ["type", "const", "description"]);
        values.push({ value: m.const, doc: docOf(m, at), at: pointer(at, "const") });
      } else {
        only(m, at, ["type", "maxLength", "description"]);
        if (m.maxLength === undefined) unsupported(at, "a string needs a maxLength");
        open.push({ doc: docOf(m, at), max: bound(m, "maxLength", at) });
      }
    });
    if (open.length !== 1) unsupported(where, "an enum needs exactly one open string member for unknown values");
    const seen = new Set();
    for (const { value, at } of values) {
      if (typeof value !== "string" || !FIELD_NAME.test(value)) unsupported(at, `the value ${JSON.stringify(value)} must be a camelCase string`);
      if (seen.has(value)) unsupported(at, `the value ${JSON.stringify(value)} appears twice`);
      seen.add(value);
    }
    return { kind: "enum", values: values.map(({ value, doc }) => ({ value, doc })), unknownDoc: open[0].doc, max: open[0].max };
  };

  const memberStructs = new Map();
  const readUnion = (name, d, where) => {
    const members = [];
    const open = [];
    d.anyOf.forEach((m, i) => {
      const at = pointer(where, "anyOf", i);
      if (!isSchema(m) || m.type !== "object") unsupported(at, "a union member must be an object");
      if (m.additionalProperties === true) {
        only(m, at, ["type", "additionalProperties", "properties", "required", "description", "x-maxDepth", "x-maxWeight"]);
        // An unknown member is kept as it arrived, so it needs a bound of its own like any value.
        if (m["x-maxDepth"] === undefined || m["x-maxWeight"] === undefined) unsupported(at, "an unknown member needs x-maxDepth and x-maxWeight");
        open.push({ node: m, at, depth: bound(m, "x-maxDepth", at), weight: bound(m, "x-maxWeight", at) });
        return;
      }
      const tags = Object.entries(m.properties ?? {}).filter(([, p]) => isSchema(p) && p.const !== undefined);
      if (tags.length !== 1) unsupported(at, "a union member needs exactly one tag: a property with a const string");
      const [[tagProp, tagSchema]] = tags;
      const tagAt = pointer(at, "properties", tagProp);
      only(tagSchema, tagAt, ["type", "const"]);
      const tag = tagSchema.const;
      if (tagSchema.type !== "string" || typeof tag !== "string") unsupported(tagAt, "a tag must be a const string");
      if (!FIELD_NAME.test(tag)) unsupported(pointer(tagAt, "const"), `the tag ${JSON.stringify(tag)} must be camelCase`);
      if (!(m.required ?? []).includes(tagProp)) unsupported(at, `the tag ${tagProp} must be required`);
      if (m.$ref === undefined) {
        only(m, at, ["type", "properties", "required", "description"]);
        members.push({ name: name + pascal(tag), tagProp, tag, fields: fieldsOf(m, at, tagProp), doc: docOf(m, at), where: at });
        return;
      }
      only(m, at, ["$ref", "type", "properties", "required", "description"]);
      if (Object.keys(m.properties).length !== 1 || m.required.length !== 1) unsupported(at, "a member with a $ref has no fields beside its tag");
      const struct = refName(m.$ref, pointer(at, "$ref"));
      const structAt = pointer("#/$defs", struct);
      const target = defs[struct];
      if (target.type !== "object" || target.anyOf !== undefined) unsupported(pointer(at, "$ref"), `${struct} is not a struct`);
      if (Object.hasOwn(target.properties ?? {}, tagProp)) unsupported(pointer(structAt, "properties", tagProp), `a member struct cannot have a field named like the tag`);
      if (memberStructs.has(struct)) unsupported(at, `${struct} is already a member of ${memberStructs.get(struct)}`);
      memberStructs.set(struct, where);
      const doc = [docOf(m, at), docOf(target, structAt)].filter((x) => x !== undefined).join("\n\n") || undefined;
      members.push({ name: struct, tagProp, tag, fields: fieldsOf(target, structAt, tagProp), doc, where: at });
    });
    if (open.length !== 1) unsupported(where, "a closed union: give the Rust enum an `#[serde(untagged)] Unknown(Map<String, Value>)` variant");
    if (!members.length) unsupported(where, "a union needs at least one known member");
    const tagProps = new Set(members.map((m) => m.tagProp));
    if (tagProps.size > 1) unsupported(where, `members disagree on the tag field: ${[...tagProps]}`);
    const seen = new Set();
    for (const m of members) {
      if (seen.has(m.tag)) unsupported(m.where, `the tag ${JSON.stringify(m.tag)} appears twice`);
      seen.add(m.tag);
    }
    excludesKnownTags(open[0].node, open[0].at, members[0].tagProp, [...seen]);
    return { kind: "union", tag: members[0].tagProp, members, unknownDoc: docOf(open[0].node, open[0].at), unknown: { depth: open[0].depth, weight: open[0].weight } };
  };

  // The unknown member may require a tag outside the known ones, as the Rust crate writes it.
  // The decoders already read only an unknown tag as unknown, so there is nothing to translate,
  // but a list that disagrees with the members would describe other code than the generated one.
  const excludesKnownTags = (node, where, tagProp, known) => {
    if (node.properties === undefined && node.required === undefined) return;
    only(node.properties, pointer(where, "properties"), [tagProp]);
    if (JSON.stringify(node.required) !== JSON.stringify([tagProp])) unsupported(pointer(where, "required"), `must be ["${tagProp}"]`);
    const at = pointer(where, "properties", tagProp);
    const tag = node.properties[tagProp];
    only(tag, at, ["type", "not"]);
    only(tag.not, pointer(at, "not"), ["enum"]);
    const excluded = tag.not.enum;
    if (tag.type !== "string" || !Array.isArray(excluded) || [...excluded].sort().join() !== [...known].sort().join()) {
      unsupported(at, `the unknown member must exclude exactly the known tags ${known}`);
    }
  };

  const types = {};
  for (const [name, d] of Object.entries(defs)) {
    const where = pointer("#/$defs", name);
    if (!TYPE_NAME.test(name)) unsupported(where, "a type name must be PascalCase");
    if (!isSchema(d)) unsupported(where, "expected a schema object");
    const doc = docOf(d, where);
    if (Array.isArray(d.anyOf)) {
      only(d, where, ["anyOf", "description"]);
      const read = d.anyOf.every((m) => isSchema(m) && m.type === "string") ? readEnum : readUnion;
      types[name] = { ...read(name, d, where), doc, where };
    } else if (Array.isArray(d.oneOf)) {
      // A choice between whole frames, told apart by a key only one of them has.
      only(d, where, ["oneOf", "x-keys", "description"]);
      const keys = d["x-keys"];
      if (!Array.isArray(keys) || keys.length !== d.oneOf.length || keys.some((k) => typeof k !== "string" || !FIELD_NAME.test(k))) {
        unsupported(pointer(where, "x-keys"), "a choice needs one camelCase key per member, in the order of its members");
      }
      const members = d.oneOf.map((m, i) => {
        const at = pointer(where, "oneOf", i);
        if (!isSchema(m) || m.$ref === undefined) unsupported(at, "a choice member is a $ref to a struct");
        only(m, at, ["$ref"]);
        return { name: refName(m.$ref, pointer(at, "$ref")), key: keys[i], where: at };
      });
      if (members.length < 2) unsupported(where, "a choice needs at least two members");
      types[name] = { kind: "choice", members, doc, where };
    } else if (d.type === "string" && d.enum !== undefined) {
      unsupported(where, "a closed enum: give the Rust enum an `#[serde(untagged)] Unknown(String)` variant");
    } else if (d.type === "string" && d.pattern === U64_PATTERN && d.maxLength === undefined) {
      only(d, where, ["type", "pattern", "description"]);
      types[name] = { kind: "u64", doc, where };
    } else if (d.type === "string") {
      only(d, where, ["type", "maxLength", "minLength", "pattern", "description"]);
      if (d.maxLength === undefined) unsupported(where, "a string needs a maxLength");
      if (d.pattern !== undefined && !BRAND_PATTERNS.has(d.pattern)) unsupported(pointer(where, "pattern"), `string pattern ${d.pattern} is not supported`);
      const max = bound(d, "maxLength", where);
      const min = d.minLength === undefined ? 0 : bound(d, "minLength", where);
      if (min > max) unsupported(pointer(where, "minLength"), "is more than maxLength");
      types[name] = { kind: "brand", max, min, pattern: d.pattern, doc, where };
    } else if (d.type === "object") {
      only(d, where, ["type", "properties", "required", "description"]);
      types[name] = { kind: "object", fields: fieldsOf(d, where), doc, where };
    } else {
      unsupported(where, `definition ${JSON.stringify(d)} is not supported`);
    }
  }

  // A struct that is a union member is generated as that member, with its tag. It cannot also
  // be a field type, because its standalone form would have no tag.
  const usedAsField = new Set();
  const walk = (t) => (t.k === "ref" ? usedAsField.add(t.name) : t.of && walk(t.of));
  for (const t of Object.values(types)) {
    for (const f of t.fields ?? []) walk(f.type);
    for (const m of t.kind === "union" ? t.members : []) for (const f of m.fields) walk(f.type);
  }
  for (const s of memberStructs.keys()) {
    if (usedAsField.has(s)) unsupported(pointer("#/$defs", s), "a union member struct cannot also be a field type");
    delete types[s];
  }

  // Every type name the generated code declares, in either language, must be free and declared
  // once. `decodeX` and `encodeX` follow from the type names, and locals never start upper case.
  const declared = new Map();
  const declare = (id, where) => {
    if (TAKEN_TYPE_NAMES.has(id)) unsupported(where, `${id} is a name the generated code or its language already uses`);
    if (declared.has(id)) unsupported(where, `${id} is generated twice, also for ${declared.get(id)}`);
    declared.set(id, where);
  };
  for (const [name, t] of Object.entries(types)) declare(name, t.where);
  for (const [name, t] of Object.entries(types)) {
    if (t.kind === "enum") declare(`${name}Known`, t.where);
    if (t.kind === "enum" || t.kind === "union") declare(`${name}Unknown`, t.where);
    for (const m of t.kind === "union" ? t.members : []) declare(m.name, m.where);
  }

  const roots = schema["x-roots"] ?? [];
  if (!Array.isArray(roots)) unsupported("#/x-roots", "expected an array of type names");
  roots.forEach((root, i) => types[root] ?? unsupported(pointer("#/x-roots", i), `root ${root} is not a type`));

  // Each member of a choice is a root struct of its own, and its key is a required field that no
  // other member has, so the key alone tells a frame's member, in decoding and in encoding.
  const choiceOf = new Map();
  for (const [name, t] of Object.entries(types)) {
    if (t.kind !== "choice") continue;
    if (!roots.includes(name)) unsupported(t.where, "a choice is a whole frame: list it in x-roots");
    for (const m of t.members) {
      const member = types[m.name];
      if (member?.kind !== "object") unsupported(m.where, `${m.name} is not a struct`);
      if (!roots.includes(m.name)) unsupported(m.where, `${m.name} is a whole frame: list it in x-roots`);
      if (choiceOf.has(m.name)) unsupported(m.where, `${m.name} is already a member of ${choiceOf.get(m.name)}`);
      choiceOf.set(m.name, name);
      if (!member.fields.some((f) => f.name === m.key && f.presence === "required")) unsupported(m.where, `${m.name} needs the required field ${m.key}`);
      for (const other of t.members) {
        if (other !== m && types[other.name]?.fields?.some((f) => f.name === m.key)) unsupported(other.where, `${other.name} has the field ${m.key}, which tells ${m.name} apart`);
      }
    }
  }
  return { version, limits, connection, blank, roots: new Set(roots), choiceOf, types };
}

// ---------- shared ----------

const header = (comment) =>
  `${comment} GENERATED by crates/client-contract/codegen/schema2code.mjs from crates/client-contract/schema.json.\n${comment} Do not edit. Run \`mise run client-contract-gen\`.`;

const docLines = (doc) => (doc ? doc.split("\n") : []);

// `at` is a path expression: a TypeScript template literal or a Dart string literal. These append
// to it and keep a single literal.
const tsAt = (at, suffix) => `${at.slice(0, -1)}${suffix}\``;
const dartAt = (at, suffix) => `${at.slice(0, -1)}${suffix}'`;

// Helpers are emitted only when the generated code calls them, directly or through another
// helper: an unused one breaks a strict build (`noUnusedLocals` in TypeScript, `unused_element`
// in Dart). Doc comments are not code, so a call named in prose does not count. Each helper is
// [name, lines].
function usedHelpers(helpers, body) {
  const calls = (text, name) => new RegExp(`(?<![\\w$.])${name}\\(`).test(text);
  const used = new Set();
  const comment = /^\s*(\/\/|\/\*\*|\*)/;
  let text = body.join("\n").split("\n").filter((line) => !comment.test(line)).join("\n");
  for (let grew = true; grew; ) {
    grew = false;
    for (const [name, lines] of helpers) {
      if (!used.has(name) && calls(text, name)) {
        used.add(name);
        text += "\n" + lines.join("\n");
        grew = true;
      }
    }
  }
  return helpers.filter(([name]) => used.has(name)).flatMap(([, lines]) => lines);
}

// ---------- TypeScript ----------

function typescript({ version, limits, connection, blank, roots, types }) {
  const kindOf = (name) => types[name].kind;
  const tsType = (t) => {
    switch (t.k) {
      case "ref": return kindOf(t.name) === "u64" ? "bigint" : t.name;
      case "str": return "string";
      case "bool": return "boolean";
      case "int": return "number";
      case "list": {
        const of = tsType(t.of);
        return /^\w+$/.test(of) ? `readonly ${of}[]` : `readonly (${of})[]`;
      }
      case "map": return `Readonly<Record<string, ${tsType(t.of)}>>`;
    }
  };
  const dec = (t, v, at, d = 0) => {
    switch (t.k) {
      case "ref": {
        const kind = kindOf(t.name);
        if (kind === "u64") return `u64(${v}, ${at})`;
        if (kind === "brand") {
          const { min, max, pattern } = types[t.name];
          if (min === 0 && pattern === undefined) return `(text(${v}, ${at}, ${max}) as ${t.name})`;
          return `(shaped(${v}, ${at}, ${min}, ${max}, ${pattern === undefined ? "null" : `/${pattern}/`}) as ${t.name})`;
        }
        return `decode${t.name}(${v}, ${at})`;
      }
      case "str": return `text(${v}, ${at}, ${t.max})`;
      case "bool": return `bool(${v}, ${at})`;
      case "int": return `int(${v}, ${at}, ${t.min}, ${t.max})`;
      case "list": return `arr(${v}, ${at}, ${t.max}).map((x${d}, i${d}) => ${dec(t.of, `x${d}`, tsAt(at, `[\${i${d}}]`), d + 1)})`;
      case "map": return `record(obj(${v}, ${at}), ${at}, ${t.max}, ${t.keyMax}, (x${d}, k${d}) => ${dec(t.of, `x${d}`, tsAt(at, `.\${k${d}}`), d + 1)})`;
    }
  };
  const enc = (t, v, d = 0) => {
    switch (t.k) {
      case "ref": {
        const kind = kindOf(t.name);
        if (kind === "u64") return `${v}.toString()`;
        if (kind === "brand") return v;
        return `encode${t.name}(${v})`;
      }
      case "list": return `${v}.map((x${d}) => ${enc(t.of, `x${d}`, d + 1)})`;
      case "map": return `Object.fromEntries(Object.entries(${v}).map(([k${d}, x${d}]) => [k${d}, ${enc(t.of, `x${d}`, d + 1)}]))`;
      default: return v;
    }
  };
  const jsdoc = (doc, indent = "") => {
    const lines = docLines(doc).map((l) => l.replaceAll("*/", "*\\/"));
    if (!lines.length) return [];
    if (lines.length === 1) return [`${indent}/** ${lines[0]} */`];
    return [`${indent}/**`, ...lines.map((l) => `${indent} *${l ? " " + l : ""}`), `${indent} */`];
  };

  // A root reads a frame's text: the scan, then JSON.parse, which then has no choice to make,
  // then the types.
  const fromText = (name) => [
    ...jsdoc(`Reads a ${name} from a frame's text: the scan, then the types.`),
    `export function decode${name}(text: string): ${name} {`,
    `  scan(text);`,
    `  return decode${name}Value(JSON.parse(text) as unknown, "$");`,
    `}`,
  ];
  const struct = (name, fields, doc, tag) => {
    const out = [...jsdoc(doc), `export interface ${name} {`];
    if (tag) out.push(`  readonly ${tag.prop}: ${JSON.stringify(tag.value)};`);
    for (const f of fields) {
      out.push(...jsdoc(f.doc, "  "));
      const type = tsType(f.type) + (f.presence === "nullable" ? " | null" : "");
      out.push(`  readonly ${f.name}${f.presence === "optional" ? "?" : ""}: ${type};`);
    }
    out.push("}");
    // A root is a whole frame, read from its text (see `fromText`). Its value decoder is its own.
    out.push(roots.has(name) ? `function decode${name}Value(j: unknown, at: string): ${name} {` : `export function decode${name}(j: unknown, at = "$"): ${name} {`);
    out.push(fields.length || tag ? `  const o = obj(j, at);` : `  obj(j, at);`);
    // A member's own decoder is public, so it checks the tag the union already switched on.
    if (tag) out.push(`  if (tagOf(o, ${JSON.stringify(tag.prop)}, at) !== ${JSON.stringify(tag.value)}) fail(\`\${at}.${tag.prop}\`, ${JSON.stringify(`expected ${tag.value}`)});`);
    // Locals start with `$`, which no field name and no helper has.
    for (const f of fields) {
      if (f.presence === "optional") out.push(`  const $${f.name} = own(o, ${JSON.stringify(f.name)});`);
      if (f.presence === "nullable") out.push(`  const $${f.name} = need(o, ${JSON.stringify(f.name)}, at);`);
    }
    out.push(`  return {`);
    if (tag) out.push(`    ${tag.prop}: ${JSON.stringify(tag.value)},`);
    for (const f of fields) {
      const at = `\`\${at}.${f.name}\``, key = JSON.stringify(f.name), v = `$${f.name}`;
      if (f.presence === "required") out.push(`    ${f.name}: ${dec(f.type, `need(o, ${key}, at)`, at)},`);
      else if (f.presence === "nullable") out.push(`    ${f.name}: ${v} === null ? null : ${dec(f.type, v, at)},`);
      else out.push(`    ...(${v} === undefined || ${v} === null ? {} : { ${f.name}: ${dec(f.type, v, at)} }),`);
    }
    out.push(`  };`, `}`);
    if (roots.has(name)) out.push(...fromText(name));
    out.push(`export function encode${name}(${fields.length ? "v" : "_v"}: ${name}): Record<string, unknown> {`, `  return {`);
    if (tag) out.push(`    ${tag.prop}: ${JSON.stringify(tag.value)},`);
    for (const f of fields) {
      const v = `v.${f.name}`;
      if (f.presence === "required") out.push(`    ${f.name}: ${enc(f.type, v)},`);
      else if (f.presence === "nullable") out.push(`    ${f.name}: ${v} === null ? null : ${enc(f.type, v)},`);
      else out.push(`    ...(${v} === undefined ? {} : { ${f.name}: ${enc(f.type, v)} }),`);
    }
    out.push(`  };`, `}`);
    return out.join("\n");
  };

  const out = [
    header("//"),
    "",
    `/** The version of the contract this code was generated from. */`,
    `export const CONTRACT_VERSION = ${version};`,
    `/** The most bytes one frame takes, as UTF-8 JSON text. Refuse a longer frame before parsing it. */`,
    `export const FRAME_BYTES_MAX = ${limits.maxBytes};`,
    `/** The most levels of objects and arrays one frame nests, the envelope included. */`,
    `export const FRAME_DEPTH_MAX = ${limits.maxDepth};`,
    ...(connection ?? []).flatMap(({ name, doc, value }) => [`/** ${doc} */`, `export const ${upperSnake(name)} = ${JSON.stringify(value)};`]),
    ...(blank === undefined ? [] : [
      "",
      `const BLANK: readonly (readonly [number, number])[] = [${blank.map(([first, last]) => `[${hex(first)}, ${hex(last)}]`).join(", ")}];`,
      `/** ${BLANK_DOC} */`,
      `export const isBlank = (text: string): boolean => {`,
      `  for (let i = 0; i < text.length; i++) {`,
      `    const c = text.charCodeAt(i);`,
      `    if (!BLANK.some(([first, last]) => first <= c && c <= last)) return false;`,
      `  }`,
      `  return true;`,
      `};`,
    ]),
    "",
    `/** The input is not a valid value of the contract. \`at\` is the path to the bad part. */`,
    `export class ContractDecodeError extends Error {`,
    `  readonly at: string;`,
    `  constructor(at: string, problem: string) {`,
    "    super(`${at}: ${problem}`);",
    `    this.name = "ContractDecodeError";`,
    `    this.at = at;`,
    `  }`,
    `}`,
  ];
  const helpers = [
    ["fail", [`const fail = (at: string, problem: string): never => {`, `  throw new ContractDecodeError(at, problem);`, `};`]],
    ["obj", [
      `const obj = (j: unknown, at: string): Readonly<Record<string, unknown>> =>`,
      `  typeof j === "object" && j !== null && !Array.isArray(j) ? (j as Record<string, unknown>) : fail(at, "expected an object");`,
    ]],
    ["arr", [
      `const arr = (j: unknown, at: string, max: number): readonly unknown[] =>`,
      `  !Array.isArray(j) ? fail(at, "expected an array") : j.length <= max ? j : fail(at, \`expected at most \${max} items\`);`,
    ]],
    // A decoded map has no prototype, so a key such as "toString" or "__proto__" is only ever a key.
    ["record", [
      `const record = <T>(o: Readonly<Record<string, unknown>>, at: string, max: number, keyMax: number, f: (x: unknown, k: string) => T): Readonly<Record<string, T>> => {`,
      `  const entries = Object.entries(o);`,
      `  if (entries.length > max) fail(at, \`expected at most \${max} entries\`);`,
      `  const r: Record<string, T> = Object.create(null);`,
      `  for (const [k, x] of entries) {`,
      `    if (codePoints(k) > keyMax) fail(\`\${at}.\${k}\`, \`expected a key of at most \${keyMax} characters\`);`,
      `    r[k] = f(x, k);`,
      `  }`,
      `  return r;`,
      `};`,
    ]],
    ["str", [`const str = (j: unknown, at: string): string => (typeof j === "string" ? j : fail(at, "expected a string"));`]],
    // A string has at least half as many code points as UTF-16 units, and at most as many, so
    // only a string between `max` and `2 * max` units is counted, and a huge one never is.
    ["codePoints", [
      `const codePoints = (s: string): number => {`,
      `  let n = 0;`,
      `  for (let i = 0; i < s.length; i++, n++) {`,
      `    const c = s.charCodeAt(i);`,
      `    if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {`,
      `      const d = s.charCodeAt(i + 1);`,
      `      if (d >= 0xdc00 && d <= 0xdfff) i++;`,
      `    }`,
      `  }`,
      `  return n;`,
      `};`,
    ]],
    ["text", [
      `const text = (j: unknown, at: string, max: number): string => {`,
      `  const s = str(j, at);`,
      `  return s.length <= max || (s.length <= 2 * max && codePoints(s) <= max) ? s : fail(at, \`expected at most \${max} characters\`);`,
      `};`,
    ]],
    // A branded string with a least length or a shape. A shape holds ASCII only, so a string of
    // any other character fails it whatever its length.
    ["shaped", [
      `const shaped = (j: unknown, at: string, min: number, max: number, shape: RegExp | null): string => {`,
      `  const s = text(j, at, max);`,
      `  if (codePoints(s) < min) fail(at, \`expected at least \${min} characters\`);`,
      `  if (shape !== null && !shape.test(s)) fail(at, \`expected a string of the shape \${shape.source}\`);`,
      `  return s;`,
      `};`,
    ]],
    ["bool", [`const bool = (j: unknown, at: string): boolean => (typeof j === "boolean" ? j : fail(at, "expected a boolean"));`]],
    // A whole number is read by its value, so -0 is 0, as in Rust and Dart.
    ["int", [
      `const int = (j: unknown, at: string, min: number, max: number): number =>`,
      `  typeof j === "number" && Number.isInteger(j) && j >= min && j <= max ? j + 0 : fail(at, \`expected an integer from \${min} to \${max}\`);`,
    ]],
    // The scan of a frame's text, by the rule in crates/client-contract/README.md ("The scan"), as
    // src/frame.rs writes it in Rust. Positions count UTF-16 units.
    ["scan", [
      `const scan = (text: string): void => {`,
      `  const n = text.length;`,
      `  const bad = (i: number, why: string): never => fail("$", \`at character \${i}: \${why}\`);`,
      `  const isHigh = (c: number): boolean => c >= 0xd800 && c <= 0xdbff;`,
      `  const isLow = (c: number): boolean => c >= 0xdc00 && c <= 0xdfff;`,
      `  const isDigit = (c: number): boolean => c >= 0x30 && c <= 0x39;`,
      `  // Each UTF-16 unit takes 1 to 3 bytes in UTF-8, and a pair 4, so only a text of between`,
      `  // FRAME_BYTES_MAX / 3 and FRAME_BYTES_MAX units is counted.`,
      `  let bytes = n;`,
      `  if (n * 3 > FRAME_BYTES_MAX && n <= FRAME_BYTES_MAX) {`,
      `    bytes = 0;`,
      `    for (let i = 0; i < n; i++) {`,
      `      const c = text.charCodeAt(i);`,
      `      if (isHigh(c) && isLow(text.charCodeAt(i + 1))) {`,
      `        bytes += 4;`,
      `        i++;`,
      `      } else bytes += c < 0x80 ? 1 : c < 0x800 ? 2 : 3;`,
      `    }`,
      `  }`,
      `  if (bytes > FRAME_BYTES_MAX) fail("$", \`a frame takes at most \${FRAME_BYTES_MAX} bytes\`);`,
      `  let i = 0;`,
      `  const space = (): void => {`,
      `    for (let c = text.charCodeAt(i); c === 0x20 || c === 0x09 || c === 0x0a || c === 0x0d; c = text.charCodeAt(++i));`,
      `  };`,
      `  const hex = (): number => {`,
      `    const h = text.slice(i, i + 4);`,
      `    if (!/^[0-9a-fA-F]{4}$/.test(h)) bad(i, "expected four hex digits after \\\\u");`,
      `    i += 4;`,
      `    return parseInt(h, 16);`,
      `  };`,
      `  // A string, from its opening quote. Its value is read only for a key, which is compared after`,
      `  // its escapes are read.`,
      `  const string = (read: boolean): string => {`,
      `    let out = "";`,
      `    i++;`,
      `    for (;;) {`,
      `      const c = text.charCodeAt(i);`,
      `      if (Number.isNaN(c)) bad(i, "a string is not closed");`,
      `      if (c === 0x22) {`,
      `        i++;`,
      `        return out;`,
      `      }`,
      `      if (c < 0x20) bad(i, "a control character in a string is written as an escape");`,
      `      if (c === 0x5c) {`,
      `        const e = text[i + 1];`,
      `        i += 2;`,
      `        let u: number;`,
      `        switch (e) {`,
      `          case '"':`,
      `          case "\\\\":`,
      `          case "/":`,
      `            u = e.charCodeAt(0);`,
      `            break;`,
      `          case "b":`,
      `            u = 0x08;`,
      `            break;`,
      `          case "f":`,
      `            u = 0x0c;`,
      `            break;`,
      `          case "n":`,
      `            u = 0x0a;`,
      `            break;`,
      `          case "r":`,
      `            u = 0x0d;`,
      `            break;`,
      `          case "t":`,
      `            u = 0x09;`,
      `            break;`,
      `          case "u":`,
      `            u = hex();`,
      `            if (isLow(u)) bad(i - 6, "a lone low surrogate");`,
      `            if (isHigh(u)) {`,
      `              if (!text.startsWith("\\\\u", i)) bad(i, "a high surrogate is followed at once by an escaped low one");`,
      `              i += 2;`,
      `              const low = hex();`,
      `              if (!isLow(low)) bad(i - 6, "a high surrogate is followed at once by an escaped low one");`,
      `              if (read) out += String.fromCharCode(u, low);`,
      `              continue;`,
      `            }`,
      `            break;`,
      `          default:`,
      `            return bad(i - 1, "an unknown escape");`,
      `        }`,
      `        if (read) out += String.fromCharCode(u);`,
      `        continue;`,
      `      }`,
      `      // A raw surrogate, which a UTF-16 string can hold alone.`,
      `      if (isLow(c)) bad(i, "a lone low surrogate");`,
      `      const width = isHigh(c) ? 2 : 1;`,
      `      if (width === 2 && !isLow(text.charCodeAt(i + 1))) bad(i, "a lone high surrogate");`,
      `      if (read) out += text.slice(i, i + width);`,
      `      i += width;`,
      `    }`,
      `  };`,
      `  const number = (): void => {`,
      `    const minus = text[i] === "-";`,
      `    if (minus) i++;`,
      `    const start = i;`,
      `    if (text[i] === "0") i++;`,
      `    else if (isDigit(text.charCodeAt(i))) while (isDigit(text.charCodeAt(i))) i++;`,
      `    else bad(i, "expected a digit");`,
      `    if (isDigit(text.charCodeAt(i))) bad(i, "a number has no leading zero");`,
      `    if (text[i] === "." || text[i] === "e" || text[i] === "E") bad(i, "a number is an integer, written without a fraction or an exponent");`,
      `    const digits = text.slice(start, i);`,
      `    if (minus && digits === "0") bad(i, "zero is written 0, not -0");`,
      `    if (digits.length > 16 || (digits.length === 16 && digits > "9007199254740991")) {`,
      `      bad(i, "a number lies within -9007199254740991 to 9007199254740991");`,
      `    }`,
      `  };`,
      `  const value = (depth: number): void => {`,
      `    const c = text[i];`,
      `    if (c === "{" || c === "[") {`,
      `      if (depth > FRAME_DEPTH_MAX) bad(i, \`a frame nests at most \${FRAME_DEPTH_MAX} levels of objects and arrays\`);`,
      `      const close = c === "{" ? "}" : "]";`,
      `      const keys = c === "{" ? new Set<string>() : null;`,
      `      i++;`,
      `      space();`,
      `      if (text[i] === close) {`,
      `        i++;`,
      `        return;`,
      `      }`,
      `      for (;;) {`,
      `        if (keys) {`,
      `          if (text[i] !== '"') bad(i, "expected a key");`,
      `          const at = i;`,
      `          const key = string(true);`,
      `          if (keys.has(key)) bad(at, "a key appears twice in one object");`,
      `          keys.add(key);`,
      `          space();`,
      `          if (text[i] !== ":") bad(i, "expected \`:\`");`,
      `          i++;`,
      `          space();`,
      `        }`,
      `        value(depth + 1);`,
      `        space();`,
      `        if (text[i] === close) {`,
      `          i++;`,
      `          return;`,
      `        }`,
      `        if (text[i] !== ",") bad(i, \`expected \\\`,\\\` or \\\`\${close}\\\`\`);`,
      `        i++;`,
      `        space();`,
      `      }`,
      `    }`,
      `    if (c === '"') string(false);`,
      `    else if (c === "-" || isDigit(text.charCodeAt(i))) number();`,
      `    else if (text.startsWith("true", i)) i += 4;`,
      `    else if (text.startsWith("false", i)) i += 5;`,
      `    else if (text.startsWith("null", i)) i += 4;`,
      `    else bad(i, "expected a value");`,
      `  };`,
      `  space();`,
      `  value(1);`,
      `  space();`,
      `  if (i !== n) bad(i, "expected the end of the frame");`,
      `};`,
    ]],
    // An unknown member, copied, within its union's bound. Its weight is one per value, plus every
    // code point of its keys and strings. A number in it is a whole number TypeScript holds exactly.
    ["unknownMember", [
      `const unknownMember = (o: Readonly<Record<string, unknown>>, at: string, maxDepth: number, maxWeight: number): Readonly<Record<string, unknown>> => {`,
      `  let weight = 0;`,
      `  const add = (n: number, where: string): void => {`,
      `    weight += n;`,
      `    if (weight > maxWeight) fail(where, \`expected an unknown member that weighs at most \${maxWeight}\`);`,
      `  };`,
      `  const copy = (v: unknown, depth: number, where: string): unknown => {`,
      `    add(1, where);`,
      `    if (typeof v === "string") add(codePoints(v), where);`,
      `    if (typeof v === "number" && !Number.isSafeInteger(v)) fail(where, "expected a whole number from -(2^53 - 1) to 2^53 - 1");`,
      `    if (typeof v !== "object" || v === null) return typeof v === "number" ? v + 0 : v;`,
      `    if (depth > maxDepth) fail(where, \`expected an unknown member that nests at most \${maxDepth} levels\`);`,
      `    if (Array.isArray(v)) return v.map((x, i) => copy(x, depth + 1, \`\${where}[\${i}]\`));`,
      `    const r: Record<string, unknown> = {};`,
      `    for (const [k, x] of Object.entries(v)) {`,
      `      add(codePoints(k), \`\${where}.\${k}\`);`,
      `      // A key such as "__proto__" is only ever a key.`,
      `      Object.defineProperty(r, k, { value: copy(x, depth + 1, \`\${where}.\${k}\`), enumerable: true, writable: true, configurable: true });`,
      `    }`,
      `    return r;`,
      `  };`,
      `  return copy(o, 1, at) as Readonly<Record<string, unknown>>;`,
      `};`,
    ]],
    ["u64", [
      `const U64_MAX = 18446744073709551615n;`,
      `const u64 = (j: unknown, at: string): bigint => {`,
      `  const s = str(j, at);`,
      `  return /${U64_PATTERN}/.test(s) && BigInt(s) <= U64_MAX ? BigInt(s) : fail(at, "expected a u64 as a decimal string without leading zeros");`,
      `};`,
    ]],
    ["own", [`const own = (o: Readonly<Record<string, unknown>>, key: string): unknown => (Object.hasOwn(o, key) ? o[key] : undefined);`]],
    ["need", [
      `const need = (o: Readonly<Record<string, unknown>>, key: string, at: string): unknown =>`,
      `  Object.hasOwn(o, key) ? o[key] : fail(at, \`missing field \${key}\`);`,
    ]],
    ["tagOf", [`const tagOf = (o: Readonly<Record<string, unknown>>, key: string, at: string): string => str(need(o, key, at), \`\${at}.\${key}\`);`]],
  ];
  const prelude = out.splice(0);
  for (const [name, t] of Object.entries(types)) {
    out.push("");
    switch (t.kind) {
      case "u64":
        break;
      case "brand":
        out.push(...jsdoc(t.doc), `export type ${name} = string & { readonly __brand: ${JSON.stringify(name)} };`);
        out.push(`export const ${name} = (value: string): ${name} => value as ${name};`);
        break;
      case "enum": {
        const values = t.values.map((v) => JSON.stringify(v.value));
        out.push(...jsdoc(t.doc), `export type ${name} = ${[...values, `${name}Unknown`].join(" | ")};`);
        out.push(...jsdoc(t.unknownDoc ?? "A value this client does not know yet. Keeps the value that arrived."));
        out.push(`export interface ${name}Unknown {`, `  readonly raw: string;`, `}`);
        out.push(`export function decode${name}(j: unknown, at = "$"): ${name} {`, `  const s = text(j, at, ${t.max});`, `  switch (s) {`);
        for (const v of values) out.push(`    case ${v}:`);
        out.push(`      return s;`, `    default:`, `      return { raw: s };`, `  }`, `}`);
        out.push(`export function encode${name}(v: ${name}): string {`, `  return typeof v === "string" ? v : v.raw;`, `}`);
        break;
      }
      case "object":
        out.push(struct(name, t.fields, t.doc));
        break;
      case "choice": {
        const keys = t.members.map((m) => m.key);
        const [last] = t.members.slice(-1);
        out.push(...jsdoc(t.doc), `export type ${name} = ${t.members.map((m) => m.name).join(" | ")};`);
        out.push(`function decode${name}Value(j: unknown, at: string): ${name} {`, `  const o = obj(j, at);`);
        out.push(`  if (${JSON.stringify(keys)}.filter((k) => Object.hasOwn(o, k)).length !== 1) fail(at, ${JSON.stringify(`expected exactly one of ${keys.join(", ")}`)});`);
        for (const m of t.members.slice(0, -1)) out.push(`  if (Object.hasOwn(o, ${JSON.stringify(m.key)})) return decode${m.name}Value(o, at);`);
        out.push(`  return decode${last.name}Value(o, at);`, `}`, ...fromText(name));
        out.push(`export function encode${name}(v: ${name}): Record<string, unknown> {`);
        for (const m of t.members.slice(0, -1)) out.push(`  if (${JSON.stringify(m.key)} in v) return encode${m.name}(v);`);
        out.push(`  return encode${last.name}(v);`, `}`);
        break;
      }
      case "union": {
        const tag = JSON.stringify(t.tag);
        out.push(...jsdoc(t.doc), `export type ${name} = ${[...t.members.map((m) => m.name), `${name}Unknown`].join(" | ")};`);
        out.push(...jsdoc(t.unknownDoc ?? "A kind this client does not know yet. `raw` keeps every field that arrived."));
        out.push(`export interface ${name}Unknown {`, `  readonly ${t.tag}: "$unknown";`, `  readonly raw: Readonly<Record<string, unknown>>;`, `}`);
        out.push(`export function decode${name}(j: unknown, at = "$"): ${name} {`, `  const o = obj(j, at);`, `  switch (tagOf(o, ${tag}, at)) {`);
        for (const m of t.members) out.push(`    case ${JSON.stringify(m.tag)}:`, `      return decode${m.name}(o, at);`);
        out.push(`    default:`, `      return { ${t.tag}: "$unknown", raw: unknownMember(o, at, ${t.unknown.depth}, ${t.unknown.weight}) };`, `  }`, `}`);
        out.push(`export function encode${name}(v: ${name}): Record<string, unknown> {`, `  switch (v.${t.tag}) {`);
        for (const m of t.members) out.push(`    case ${JSON.stringify(m.tag)}:`, `      return encode${m.name}(v);`);
        out.push(`    case "$unknown":`, `      return v.raw;`, `  }`, `}`);
        for (const m of t.members) out.push(struct(m.name, m.fields, m.doc, { prop: t.tag, value: m.tag }));
        break;
      }
    }
  }
  return [...prelude, ...usedHelpers(helpers, out), ...out].join("\n") + "\n";
}

// ---------- Dart ----------

// Dart's reserved words and built-in identifiers, which the generator never uses as a name. A
// field or an enum value with one of these names gets a trailing `_`. No contract name has an
// `_`, so the new name cannot collide with another.
const DART_KEYWORDS = [
  "assert", "break", "case", "catch", "class", "const", "continue", "default", "do", "else", "enum",
  "extends", "false", "final", "finally", "for", "if", "in", "is", "new", "null", "rethrow", "return",
  "super", "switch", "this", "throw", "true", "try", "var", "void", "while", "with", "await", "yield",
  "abstract", "as", "covariant", "deferred", "dynamic", "export", "extension", "external", "factory",
  "Function", "get", "implements", "import", "interface", "late", "library", "mixin", "operator",
  "part", "required", "set", "static", "typedef",
];
// Members every generated class has: Object's, and `toJson` and the `fromJson` constructor.
const DART_FIELD_TAKEN = new Set([...DART_KEYWORDS, "hashCode", "runtimeType", "toString", "noSuchMethod", "toJson", "fromJson"]);
// An enum value is a constant of a Dart enum, which also has `values`, `index`, `name`, and the
// generated `wire`.
const DART_ENUM_TAKEN = new Set([...DART_FIELD_TAKEN, "values", "index", "name", "wire"]);
const dartField = (n) => (DART_FIELD_TAKEN.has(n) ? `${n}_` : n);
const dartEnumValue = (n) => (DART_ENUM_TAKEN.has(n) ? `${n}_` : n);
const dartStr = (s) => `'${s.replaceAll("\\", "\\\\").replaceAll("'", "\\'").replaceAll("$", "\\$")}'`;

function dart({ version, limits, connection, blank, roots, choiceOf, types }) {
  const kindOf = (name) => types[name].kind;
  const dType = (t) => {
    switch (t.k) {
      case "ref": return kindOf(t.name) === "u64" ? "BigInt" : t.name;
      case "str": return "String";
      case "bool": return "bool";
      case "int": return "int";
      case "list": return `List<${dType(t.of)}>`;
      case "map": return `Map<String, ${dType(t.of)}>`;
    }
  };
  const dec = (t, v, at, d = 0) => {
    switch (t.k) {
      case "ref": {
        const kind = kindOf(t.name);
        if (kind === "u64") return `_u64(${v}, ${at})`;
        if (kind === "brand") {
          const { min, max, pattern } = types[t.name];
          if (min === 0 && pattern === undefined) return `${t.name}(_text(${v}, ${at}, ${max}))`;
          return `${t.name}(_shaped(${v}, ${at}, ${min}, ${max}, ${pattern === undefined ? "null" : `${t.name}.shape`}))`;
        }
        return `${t.name}.fromJson(${v}, ${at})`;
      }
      case "str": return `_text(${v}, ${at}, ${t.max})`;
      case "bool": return `_bool(${v}, ${at})`;
      case "int": return `_int(${v}, ${at}, ${t.min}, ${t.max})`;
      case "list": return `[for (final (i${d}, x${d}) in _list(${v}, ${at}, ${t.max}).indexed) ${dec(t.of, `x${d}`, dartAt(at, `[$i${d}]`), d + 1)}]`;
      case "map": return `{for (final MapEntry(key: k${d}, value: x${d}) in _map(${v}, ${at}, ${t.max}, ${t.keyMax}).entries) k${d}: ${dec(t.of, `x${d}`, dartAt(at, `.$k${d}`), d + 1)}}`;
    }
  };
  const enc = (t, v, d = 0) => {
    switch (t.k) {
      case "ref": {
        const kind = kindOf(t.name);
        if (kind === "u64") return `${v}.toString()`;
        if (kind === "brand") return `${v}.value`;
        return `${v}.toJson()`;
      }
      case "list": return `[for (final x${d} in ${v}) ${enc(t.of, `x${d}`, d + 1)}]`;
      case "map": return `{for (final MapEntry(key: k${d}, value: x${d}) in ${v}.entries) k${d}: ${enc(t.of, `x${d}`, d + 1)}}`;
      default: return v;
    }
  };
  const doc = (d, indent = "") => docLines(d).map((l) => `${indent}///${l ? " " + l : ""}`);

  // A root reads a frame's text: the scan, then jsonDecode, which then has no choice to make, then
  // the types.
  const fromText = (name) => [
    ...doc(`Reads a ${name} from a frame's text: the scan, then the types.`, "  "),
    `  factory ${name}.fromText(String text) {`,
    `    _scan(text);`,
    `    return ${name}._fromJson(jsonDecode(text), r'$');`,
    `  }`,
  ];
  const struct = (name, fields, d, parent, tag) => {
    const out = [...doc(d), `final class ${name}${parent ? ` extends ${parent}` : ""} {`];
    const params = fields.map((f) => `${f.presence === "optional" ? "" : "required "}this.${dartField(f.name)}`);
    out.push(`  const ${name}(${params.length ? `{${params.join(", ")}}` : ""});`);
    for (const f of fields) {
      out.push(...doc(f.doc, "  "), `  final ${dType(f.type)}${f.presence === "required" ? "" : "?"} ${dartField(f.name)};`);
    }
    // A root is a whole frame, read from its text (see `fromText`). Its value decoder is its own.
    if (roots.has(name)) out.push(...fromText(name), `  factory ${name}._fromJson(Object? j, String at) {`);
    else out.push(`  factory ${name}.fromJson(Object? j, [String at = r'$']) {`);
    out.push(fields.length || tag ? `    final o = _obj(j, at);` : `    _obj(j, at);`);
    if (tag) {
      out.push(`    if (_tag(o, ${dartStr(tag.prop)}, at) != ${dartStr(tag.value)}) {`, `      _fail('$at.${tag.prop}', ${dartStr(`expected ${tag.value}`)});`, `    }`);
    }
    out.push(`    return ${name}(`);
    for (const f of fields) {
      const id = dartField(f.name), at = `'$at.${f.name}'`, key = dartStr(f.name);
      if (f.presence === "required") out.push(`      ${id}: ${dec(f.type, `_need(o, ${key}, at)`, at)},`);
      else {
        const read = f.presence === "nullable" ? `_need(o, ${key}, at)` : `o[${key}]`;
        out.push(`      ${id}: switch (${read}) {`, `        null => null,`, `        final v => ${dec(f.type, "v", at)},`, `      },`);
      }
    }
    out.push(`    );`, `  }`);
    out.push(`${parent ? "  @override\n" : ""}  Map<String, Object?> toJson() => {`);
    if (tag) out.push(`    ${dartStr(tag.prop)}: ${dartStr(tag.value)},`);
    for (const f of fields) {
      const id = dartField(f.name), key = dartStr(f.name);
      if (f.presence === "required") out.push(`    ${key}: ${enc(f.type, id)},`);
      else if (f.presence === "nullable") out.push(`    ${key}: switch (${id}) {`, `      null => null,`, `      final v => ${enc(f.type, "v")},`, `    },`);
      else out.push(`    if (${id} case final v?) ${key}: ${enc(f.type, "v")},`);
    }
    out.push(`  };`, `}`);
    return out.join("\n");
  };

  const out = [
    header("//"),
    "",
    ...(roots.size ? [`import 'dart:convert';`, ""] : []),
    `/// The version of the contract this code was generated from.`,
    `const contractVersion = ${version};`,
    `/// The most bytes one frame takes, as UTF-8 JSON text. Refuse a longer frame before parsing it.`,
    `const frameMaxBytes = ${limits.maxBytes};`,
    `/// The most levels of objects and arrays one frame nests, the envelope included.`,
    `const frameMaxDepth = ${limits.maxDepth};`,
    ...(connection ?? []).flatMap(({ name, doc, value }) => [`/// ${doc}`, `const ${name} = ${typeof value === "string" ? dartStr(value) : value};`]),
    ...(blank === undefined ? [] : [
      "",
      `const _blank = [${blank.map(([first, last]) => `(${hex(first)}, ${hex(last)})`).join(", ")}];`,
      `/// ${BLANK_DOC}`,
      `bool isBlank(String text) => text.codeUnits.every((c) => _blank.any((range) => range.$1 <= c && c <= range.$2));`,
    ]),
    "",
    `/// The input is not a valid value of the contract. [at] is the path to the bad part.`,
    `final class ContractDecodeError implements Exception {`,
    `  const ContractDecodeError(this.at, this.problem);`,
    `  final String at;`,
    `  final String problem;`,
    `  @override`,
    `  String toString() => 'ContractDecodeError: $at: $problem';`,
    `}`,
  ];
  const helpers = [
    ["_fail", [`Never _fail(String at, String problem) => throw ContractDecodeError(at, problem);`]],
    ["_obj", [`Map<String, Object?> _obj(Object? j, String at) => j is Map<String, Object?> ? j : _fail(at, 'expected an object');`]],
    ["_list", [
      `List<Object?> _list(Object? j, String at, int max) => switch (j) {`,
      `  final List<Object?> l when l.length <= max => l,`,
      `  List<Object?>() => _fail(at, 'expected at most $max items'),`,
      `  _ => _fail(at, 'expected an array'),`,
      `};`,
    ]],
    ["_map", [
      `Map<String, Object?> _map(Object? j, String at, int max, int keyMax) {`,
      `  final o = _obj(j, at);`,
      `  if (o.length > max) _fail(at, 'expected at most $max entries');`,
      `  for (final k in o.keys) {`,
      `    if (!_fits(k, keyMax)) _fail('$at.$k', 'expected a key of at most $keyMax characters');`,
      `  }`,
      `  return o;`,
      `}`,
    ]],
    ["_str", [`String _str(Object? j, String at) => j is String ? j : _fail(at, 'expected a string');`]],
    // A string has at least half as many code points as UTF-16 units, and at most as many, so
    // only a string between `max` and `2 * max` units is counted, and a huge one never is.
    ["_fits", [`bool _fits(String s, int max) => s.length <= max || (s.length <= 2 * max && s.runes.length <= max);`]],
    ["_text", [
      `String _text(Object? j, String at, int max) {`,
      `  final s = _str(j, at);`,
      `  return _fits(s, max) ? s : _fail(at, 'expected at most $max characters');`,
      `}`,
    ]],
    // A branded string with a least length or a shape. A shape holds ASCII only, so a string of
    // any other character fails it whatever its length.
    ["_shaped", [
      `String _shaped(Object? j, String at, int min, int max, RegExp? shape) {`,
      `  final s = _text(j, at, max);`,
      `  if (s.runes.length < min) _fail(at, 'expected at least $min characters');`,
      `  if (shape != null && !shape.hasMatch(s)) _fail(at, 'expected a string of the shape \${shape.pattern}');`,
      `  return s;`,
      `}`,
    ]],
    ["_bool", [`bool _bool(Object? j, String at) => j is bool ? j : _fail(at, 'expected a boolean');`]],
    // A whole number is read by its value, so 1.0 and 1e0 are 1, as in Rust and TypeScript.
    ["_int", [
      `int _int(Object? j, String at, int min, int max) => switch (_whole(j)) {`,
      `  final int i when i >= min && i <= max => i,`,
      `  _ => _fail(at, 'expected an integer from $min to $max'),`,
      `};`,
    ]],
    ["_whole", [
      `/// [j] as a whole number when it is one: an int, or a double that holds a whole number`,
      `/// within 2^53 - 1 either way.`,
      `int? _whole(Object? j) => switch (j) {`,
      `  final int i => i,`,
      `  final double d when d.isFinite && d == d.truncateToDouble() && d.abs() <= _safeMax => d.toInt(),`,
      `  _ => null,`,
      `};`,
      `const _safeMax = 9007199254740991;`,
    ]],
    // The scan of a frame's text, by the rule in crates/client-contract/README.md ("The scan"), as
    // src/frame.rs writes it in Rust. Positions count UTF-16 units.
    ["_scan", [
      `void _scan(String text) {`,
      `  final n = text.length;`,
      `  Never bad(int i, String why) => _fail(r'$', 'at character $i: $why');`,
      `  bool isHigh(int c) => c >= 0xd800 && c <= 0xdbff;`,
      `  bool isLow(int c) => c >= 0xdc00 && c <= 0xdfff;`,
      `  bool isDigit(int c) => c >= 0x30 && c <= 0x39;`,
      `  int at(int i) => i < n ? text.codeUnitAt(i) : -1;`,
      `  // Each UTF-16 unit takes 1 to 3 bytes in UTF-8, and a pair 4, so only a text of between`,
      `  // frameMaxBytes / 3 and frameMaxBytes units is counted.`,
      `  var bytes = n;`,
      `  if (n * 3 > frameMaxBytes && n <= frameMaxBytes) {`,
      `    bytes = 0;`,
      `    for (var i = 0; i < n; i++) {`,
      `      final c = text.codeUnitAt(i);`,
      `      if (isHigh(c) && isLow(at(i + 1))) {`,
      `        bytes += 4;`,
      `        i++;`,
      `      } else {`,
      `        bytes += c < 0x80 ? 1 : c < 0x800 ? 2 : 3;`,
      `      }`,
      `    }`,
      `  }`,
      `  if (bytes > frameMaxBytes) _fail(r'$', 'a frame takes at most $frameMaxBytes bytes');`,
      `  var i = 0;`,
      `  void space() {`,
      `    while (at(i) == 0x20 || at(i) == 0x09 || at(i) == 0x0a || at(i) == 0x0d) {`,
      `      i++;`,
      `    }`,
      `  }`,
      ``,
      `  int hex() {`,
      `    final h = i + 4 <= n ? text.substring(i, i + 4) : '';`,
      `    if (!_hex4.hasMatch(h)) bad(i, r'expected four hex digits after \\u');`,
      `    i += 4;`,
      `    return int.parse(h, radix: 16);`,
      `  }`,
      ``,
      `  // A string, from its opening quote. Its value is read only for a key, which is compared after`,
      `  // its escapes are read.`,
      `  String string(bool read) {`,
      `    final out = StringBuffer();`,
      `    i++;`,
      `    for (;;) {`,
      `      final c = at(i);`,
      `      if (c == -1) bad(i, 'a string is not closed');`,
      `      if (c == 0x22) {`,
      `        i++;`,
      `        return out.toString();`,
      `      }`,
      `      if (c < 0x20) bad(i, 'a control character in a string is written as an escape');`,
      `      if (c == 0x5c) {`,
      `        final e = at(i + 1);`,
      `        i += 2;`,
      `        final int u;`,
      `        switch (e) {`,
      `          case 0x22 || 0x5c || 0x2f:`,
      `            u = e;`,
      `          case 0x62:`,
      `            u = 0x08;`,
      `          case 0x66:`,
      `            u = 0x0c;`,
      `          case 0x6e:`,
      `            u = 0x0a;`,
      `          case 0x72:`,
      `            u = 0x0d;`,
      `          case 0x74:`,
      `            u = 0x09;`,
      `          case 0x75:`,
      `            final unit = hex();`,
      `            if (isLow(unit)) bad(i - 6, 'a lone low surrogate');`,
      `            if (isHigh(unit)) {`,
      `              if (!text.startsWith(r'\\u', i)) bad(i, 'a high surrogate is followed at once by an escaped low one');`,
      `              i += 2;`,
      `              final low = hex();`,
      `              if (!isLow(low)) bad(i - 6, 'a high surrogate is followed at once by an escaped low one');`,
      `              u = 0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00);`,
      `            } else {`,
      `              u = unit;`,
      `            }`,
      `          default:`,
      `            bad(i - 1, 'an unknown escape');`,
      `        }`,
      `        if (read) out.writeCharCode(u);`,
      `        continue;`,
      `      }`,
      `      // A raw surrogate, which a UTF-16 string can hold alone.`,
      `      if (isLow(c)) bad(i, 'a lone low surrogate');`,
      `      final width = isHigh(c) ? 2 : 1;`,
      `      if (width == 2 && !isLow(at(i + 1))) bad(i, 'a lone high surrogate');`,
      `      if (read) out.write(text.substring(i, i + width));`,
      `      i += width;`,
      `    }`,
      `  }`,
      ``,
      `  void number() {`,
      `    final minus = at(i) == 0x2d;`,
      `    if (minus) i++;`,
      `    final start = i;`,
      `    if (at(i) == 0x30) {`,
      `      i++;`,
      `    } else if (isDigit(at(i))) {`,
      `      while (isDigit(at(i))) {`,
      `        i++;`,
      `      }`,
      `    } else {`,
      `      bad(i, 'expected a digit');`,
      `    }`,
      `    if (isDigit(at(i))) bad(i, 'a number has no leading zero');`,
      `    if (at(i) == 0x2e || at(i) == 0x65 || at(i) == 0x45) {`,
      `      bad(i, 'a number is an integer, written without a fraction or an exponent');`,
      `    }`,
      `    final digits = text.substring(start, i);`,
      `    if (minus && digits == '0') bad(i, 'zero is written 0, not -0');`,
      `    if (digits.length > 16 || (digits.length == 16 && digits.compareTo('9007199254740991') > 0)) {`,
      `      bad(i, 'a number lies within -9007199254740991 to 9007199254740991');`,
      `    }`,
      `  }`,
      ``,
      `  void value(int depth) {`,
      `    final c = at(i);`,
      `    if (c == 0x7b || c == 0x5b) {`,
      `      if (depth > frameMaxDepth) bad(i, 'a frame nests at most $frameMaxDepth levels of objects and arrays');`,
      `      final close = c == 0x7b ? 0x7d : 0x5d;`,
      `      final keys = c == 0x7b ? <String>{} : null;`,
      `      i++;`,
      `      space();`,
      `      if (at(i) == close) {`,
      `        i++;`,
      `        return;`,
      `      }`,
      `      for (;;) {`,
      `        if (keys != null) {`,
      `          if (at(i) != 0x22) bad(i, 'expected a key');`,
      `          final start = i;`,
      `          if (!keys.add(string(true))) bad(start, 'a key appears twice in one object');`,
      `          space();`,
      `          if (at(i) != 0x3a) bad(i, 'expected \`:\`');`,
      `          i++;`,
      `          space();`,
      `        }`,
      `        value(depth + 1);`,
      `        space();`,
      `        if (at(i) == close) {`,
      `          i++;`,
      `          return;`,
      `        }`,
      `        if (at(i) != 0x2c) bad(i, 'expected \`,\` or \`\${String.fromCharCode(close)}\`');`,
      `        i++;`,
      `        space();`,
      `      }`,
      `    }`,
      `    if (c == 0x22) {`,
      `      string(false);`,
      `    } else if (c == 0x2d || isDigit(c)) {`,
      `      number();`,
      `    } else if (text.startsWith('true', i)) {`,
      `      i += 4;`,
      `    } else if (text.startsWith('false', i)) {`,
      `      i += 5;`,
      `    } else if (text.startsWith('null', i)) {`,
      `      i += 4;`,
      `    } else {`,
      `      bad(i, 'expected a value');`,
      `    }`,
      `  }`,
      ``,
      `  space();`,
      `  value(1);`,
      `  space();`,
      `  if (i != n) bad(i, 'expected the end of the frame');`,
      `}`,
      ``,
      `final _hex4 = RegExp(r'^[0-9a-fA-F]{4}$');`,
    ]],
    // An unknown member, copied, within its union's bound. Its weight is one per value, plus every
    // code point of its keys and strings. A number in it is a whole number TypeScript holds exactly.
    ["_unknown", [
      `Map<String, Object?> _unknown(Map<String, Object?> o, String at, int maxDepth, int maxWeight) {`,
      `  var weight = 0;`,
      `  void add(int n, String where) {`,
      `    weight += n;`,
      `    if (weight > maxWeight) _fail(where, 'expected an unknown member that weighs at most $maxWeight');`,
      `  }`,
      ``,
      `  Object? copy(Object? v, int depth, String where) {`,
      `    add(1, where);`,
      `    switch (v) {`,
      `      case final String s:`,
      `        add(s.runes.length, where);`,
      `        return s;`,
      `      case final num n:`,
      `        return switch (_whole(n)) {`,
      `          final int i when i.abs() <= _safeMax => i,`,
      `          _ => _fail(where, 'expected a whole number from -(2^53 - 1) to 2^53 - 1'),`,
      `        };`,
      `      case List<Object?>() || Map<String, Object?>() when depth > maxDepth:`,
      `        _fail(where, 'expected an unknown member that nests at most $maxDepth levels');`,
      `      case final List<Object?> l:`,
      `        return [for (final (i, x) in l.indexed) copy(x, depth + 1, '$where[$i]')];`,
      `      case final Map<String, Object?> m:`,
      `        final r = <String, Object?>{};`,
      `        for (final MapEntry(key: k, value: x) in m.entries) {`,
      `          add(k.runes.length, '$where.$k');`,
      `          r[k] = copy(x, depth + 1, '$where.$k');`,
      `        }`,
      `        return r;`,
      `      default:`,
      `        return v;`,
      `    }`,
      `  }`,
      ``,
      `  return copy(o, 1, at) as Map<String, Object?>;`,
      `}`,
    ]],
    ["_u64", [
      `final _u64Max = BigInt.parse('18446744073709551615');`,
      `final _u64Digits = RegExp(r'${U64_PATTERN}');`,
      `BigInt _u64(Object? j, String at) {`,
      `  final s = _str(j, at);`,
      `  final v = _u64Digits.hasMatch(s) ? BigInt.parse(s) : null;`,
      `  return v != null && v <= _u64Max ? v : _fail(at, 'expected a u64 as a decimal string without leading zeros');`,
      `}`,
    ]],
    ["_need", [`Object? _need(Map<String, Object?> o, String key, String at) => o.containsKey(key) ? o[key] : _fail(at, 'missing field $key');`]],
    ["_tag", [`String _tag(Map<String, Object?> o, String key, String at) => _str(_need(o, key, at), '$at.$key');`]],
  ];
  const prelude = out.splice(0);
  for (const [name, t] of Object.entries(types)) {
    out.push("");
    switch (t.kind) {
      case "u64":
        break;
      case "brand":
        if (t.pattern === undefined) {
          out.push(...doc(t.doc), `extension type const ${name}(String value) {}`);
        } else {
          out.push(...doc(t.doc), `extension type const ${name}(String value) {`);
          out.push(...doc("The shape every value has, as the schema writes it.", "  "), `  static final shape = RegExp(r'${t.pattern}');`, `}`);
        }
        break;
      case "enum":
        out.push(...doc(t.doc), `sealed class ${name} {`);
        out.push(`  static ${name} fromJson(Object? j, [String at = r'$']) {`, `    final s = _text(j, at, ${t.max});`);
        out.push(`    for (final v in ${name}Known.values) {`, `      if (v.wire == s) return v;`, `    }`, `    return ${name}Unknown(s);`, `  }`);
        out.push(`  String toJson();`, `}`);
        out.push(`enum ${name}Known implements ${name} {`);
        t.values.forEach((v, i) => out.push(...doc(v.doc, "  "), `  ${dartEnumValue(v.value)}(${dartStr(v.value)})${i === t.values.length - 1 ? ";" : ","}`));
        out.push(`  const ${name}Known(this.wire);`, `  final String wire;`, `  @override`, `  String toJson() => wire;`, `}`);
        out.push(...doc(t.unknownDoc ?? "A value this client does not know yet. Keeps the value that arrived."));
        out.push(`final class ${name}Unknown implements ${name} {`, `  const ${name}Unknown(this.raw);`, `  final String raw;`, `  @override`, `  String toJson() => raw;`, `}`);
        break;
      case "object":
        // A member of a choice extends it, so a frame decodes to one sealed type.
        out.push(struct(name, t.fields, t.doc, choiceOf.get(name)));
        break;
      case "choice": {
        const keys = t.members.map((m) => dartStr(m.key)).join(", ");
        out.push(...doc(t.doc), `sealed class ${name} {`, `  const ${name}();`);
        out.push(...fromText(name), `  factory ${name}._fromJson(Object? j, String at) {`, `    final o = _obj(j, at);`);
        out.push(`    final keys = [for (final k in const [${keys}]) if (o.containsKey(k)) k];`, `    return switch (keys) {`);
        for (const m of t.members) out.push(`      [${dartStr(m.key)}] => ${m.name}._fromJson(o, at),`);
        out.push(`      _ => _fail(at, ${dartStr(`expected exactly one of ${t.members.map((m) => m.key).join(", ")}`)}),`, `    };`, `  }`);
        out.push(`  Map<String, Object?> toJson();`, `}`);
        break;
      }
      case "union":
        out.push(...doc(t.doc), `sealed class ${name} {`, `  const ${name}();`);
        out.push(`  factory ${name}.fromJson(Object? j, [String at = r'$']) {`, `    final o = _obj(j, at);`, `    return switch (_tag(o, ${dartStr(t.tag)}, at)) {`);
        for (const m of t.members) out.push(`      ${dartStr(m.tag)} => ${m.name}.fromJson(o, at),`);
        out.push(`      _ => ${name}Unknown(_unknown(o, at, ${t.unknown.depth}, ${t.unknown.weight})),`, `    };`, `  }`, `  Map<String, Object?> toJson();`, `}`);
        out.push(...doc(t.unknownDoc ?? "A kind this client does not know yet. [raw] keeps every field that arrived."));
        out.push(`final class ${name}Unknown extends ${name} {`, `  const ${name}Unknown(this.raw);`, `  final Map<String, Object?> raw;`, `  @override`, `  Map<String, Object?> toJson() => raw;`, `}`);
        for (const m of t.members) out.push(struct(m.name, m.fields, m.doc, name, { prop: t.tag, value: m.tag }));
        break;
    }
  }
  return [...prelude, ...usedHelpers(helpers, out), ...out].join("\n") + "\n";
}

export function generate(schema) {
  const model = readSchema(schema);
  return { ts: typescript(model), dart: dart(model) };
}

if (import.meta.main) {
  const [schemaPath, ...rest] = process.argv.slice(2);
  const opts = Object.fromEntries(rest.reduce((acc, a, i) => (i % 2 ? acc : [...acc, [a, rest[i + 1]]]), []));
  if (!schemaPath || !opts["--ts"] || !opts["--dart"]) {
    console.error("usage: node schema2code.mjs <schema.json> --ts <out.ts> --dart <out.dart>");
    process.exit(2);
  }
  const { ts, dart: dartCode } = generate(JSON.parse(fs.readFileSync(schemaPath, "utf8")));
  fs.writeFileSync(opts["--ts"], ts);
  fs.writeFileSync(opts["--dart"], dartCode);
}
