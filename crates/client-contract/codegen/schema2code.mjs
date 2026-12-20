// Generates the TypeScript and Dart client types from the contract's JSON Schema.
//
//   node schema2code.mjs <schema.json> --ts <out.ts> --dart <out.dart>
//
// The schema comes from the Rust types (schemars). This generator accepts only the shapes the
// contract uses, listed in `classify` and `typeOf`, and throws on anything else, so a new shape
// never turns into a silent `any` or `dynamic`. No dependencies.

import fs from "node:fs";

export class UnsupportedSchema extends Error {}

const unsupported = (where, why) => {
  throw new UnsupportedSchema(`${where}: ${why}`);
};

// ---------- reading the schema into a model ----------

const KEYWORDS = new Set([
  "$schema", "$comment", "$defs", "$ref", "title", "description",
  "type", "properties", "required", "additionalProperties", "items",
  "anyOf", "enum", "const", "format", "minimum", "pattern",
  "x-contract-version", "x-roots",
]);

// Every keyword anywhere in the schema must be one this generator understands. An unknown one
// (minLength, oneOf, prefixItems, ...) would otherwise be dropped without a trace.
function checkKeywords(node, where) {
  if (Array.isArray(node)) return node.forEach((n, i) => checkKeywords(n, `${where}[${i}]`));
  if (typeof node !== "object" || node === null) return;
  for (const [key, value] of Object.entries(node)) {
    if (!KEYWORDS.has(key)) unsupported(where, `keyword "${key}" is not supported`);
    if (key === "properties" || key === "$defs") {
      for (const [name, sub] of Object.entries(value)) checkKeywords(sub, `${where}.${name}`);
    } else if (key !== "enum" && key !== "required" && key !== "x-roots") {
      checkKeywords(value, `${where}.${key}`);
    }
  }
}

// One spelling per number: no sign, no leading zero. The value is checked against u64::MAX too.
const U64_PATTERN = "^(0|[1-9][0-9]{0,19})$";
const INT_RANGES = {
  int8: [-(2 ** 7), 2 ** 7 - 1], uint8: [0, 2 ** 8 - 1],
  int16: [-(2 ** 15), 2 ** 15 - 1], uint16: [0, 2 ** 16 - 1],
  int32: [-(2 ** 31), 2 ** 31 - 1], uint32: [0, 2 ** 32 - 1],
};
const TYPE_NAME = /^[A-Z][A-Za-z0-9]*$/;
const FIELD_NAME = /^[a-z][A-Za-z0-9]*$/;

const refName = (ref, where) =>
  ref.startsWith("#/$defs/") ? ref.slice("#/$defs/".length) : unsupported(where, `$ref ${ref} is not local`);
const pascal = (s) => s[0].toUpperCase() + s.slice(1);
const isOpenObject = (m) => m.type === "object" && m.additionalProperties === true && !m.properties && !m.$ref;
const isOpenString = (m) => m.type === "string" && m.enum === undefined && m.const === undefined && !m.pattern;

/**
 * The model: named types, each one of
 *   { kind: "u64" } | { kind: "brand" } | { kind: "enum", values: [{ value, doc }] }
 *   | { kind: "object", fields } | { kind: "union", tag, members: [{ name, tag, fields, doc }] }
 * A field is { name, type, presence: "required" | "nullable" | "optional", doc }.
 * A type expression is { k: "ref", name } | { k: "str" | "bool" } | { k: "int", min, max }
 *   | { k: "list", of } | { k: "map", of }.
 */
export function readSchema(schema) {
  checkKeywords(schema, "schema");
  const version = schema["x-contract-version"];
  if (!Number.isInteger(version) || version < 1) unsupported("schema", "x-contract-version must be a positive integer");
  const defs = schema.$defs ?? unsupported("schema", "no $defs");
  for (const name of Object.keys(defs)) if (!TYPE_NAME.test(name)) unsupported(name, "a type name must be PascalCase");

  const typeOf = (p, where) => {
    if (p.$ref) {
      const name = refName(p.$ref, where);
      if (!defs[name]) unsupported(where, `$ref to missing ${name}`);
      return { k: "ref", name };
    }
    if (p.type === "string" && !p.pattern && p.enum === undefined && p.const === undefined) return { k: "str" };
    if (p.type === "boolean") return { k: "bool" };
    if (p.type === "integer") {
      const range = INT_RANGES[p.format];
      if (!range) unsupported(where, `integer format ${p.format} is not supported; a 64-bit integer is a Uint64`);
      return { k: "int", min: range[0], max: range[1] };
    }
    if (p.type === "array") {
      if (!p.items || Array.isArray(p.items)) unsupported(where, "an array needs one items schema");
      return { k: "list", of: typeOf(p.items, `${where}[]`) };
    }
    if (p.type === "object" && !p.properties && typeof p.additionalProperties === "object") {
      return { k: "map", of: typeOf(p.additionalProperties, `${where}{}`) };
    }
    return unsupported(where, `field schema ${JSON.stringify(p)} is not supported; name the type in Rust`);
  };

  // A nullable field: `anyOf: [T, {type: null}]`, or for a primitive `type: [T, "null"]`.
  const nullableOf = (p) => {
    if (p.anyOf?.length === 2 && p.anyOf.some((a) => a.type === "null" && Object.keys(a).length === 1)) {
      return p.anyOf.find((a) => a.type !== "null");
    }
    if (Array.isArray(p.type) && p.type.length === 2 && p.type.includes("null")) {
      return { ...p, type: p.type.find((t) => t !== "null") };
    }
    return null;
  };

  const fieldsOf = (obj, where, skip) => {
    if (obj.additionalProperties !== undefined) unsupported(where, "an object with additionalProperties is not supported");
    const required = new Set(obj.required ?? []);
    return Object.entries(obj.properties ?? {})
      .filter(([name]) => name !== skip)
      .map(([name, p]) => {
        if (!FIELD_NAME.test(name)) unsupported(`${where}.${name}`, "a field name must be camelCase");
        const inner = nullableOf(p);
        const presence = !required.has(name) ? "optional" : inner ? "nullable" : "required";
        return { name, type: typeOf(inner ?? p, `${where}.${name}`), presence, doc: p.description };
      });
  };

  const types = {};
  const memberStructs = new Set();
  for (const [name, d] of Object.entries(defs)) {
    if (d.type === "string" && d.pattern === U64_PATTERN) types[name] = { kind: "u64", doc: d.description };
    else if (d.type === "string" && d.pattern) unsupported(name, `string pattern ${d.pattern} is not supported`);
    else if (d.type === "string" && d.enum) unsupported(name, "a closed enum: give the Rust enum an `#[serde(untagged)] Unknown(String)` variant");
    else if (isOpenString(d)) types[name] = { kind: "brand", doc: d.description };
    else if (d.anyOf && d.anyOf.every((m) => m.type === "string")) types[name] = readEnum(name, d);
    else if (d.anyOf) types[name] = readUnion(name, d);
    else if (d.type === "object" && !d.anyOf) types[name] = { kind: "object", fields: fieldsOf(d, name), doc: d.description };
    else unsupported(name, `definition ${JSON.stringify(d)} is not supported`);
  }

  function readEnum(name, d) {
    const open = d.anyOf.filter(isOpenString);
    if (open.length !== 1) unsupported(name, "an enum needs exactly one open string member for unknown values");
    const values = d.anyOf.filter((m) => !isOpenString(m)).flatMap((m) => {
      if (m.const !== undefined) return [{ value: m.const, doc: m.description }];
      if (Array.isArray(m.enum)) return m.enum.map((value) => ({ value }));
      return unsupported(name, `enum member ${JSON.stringify(m)} is not supported`);
    });
    for (const { value } of values) if (!FIELD_NAME.test(value)) unsupported(name, `enum value ${value} must be camelCase`);
    return { kind: "enum", values, doc: d.description };
  }

  function readUnion(name, d) {
    const open = d.anyOf.filter(isOpenObject);
    if (open.length !== 1) unsupported(name, "a closed union: give the Rust enum an `#[serde(untagged)] Unknown(Map<String, Value>)` variant");
    const members = d.anyOf.filter((m) => !isOpenObject(m)).map((m) => {
      const consts = Object.entries(m.properties ?? {}).filter(([, p]) => p.const !== undefined);
      if (consts.length !== 1 || typeof consts[0][1].const !== "string") unsupported(name, `member ${JSON.stringify(m)} needs exactly one string tag`);
      const [[tagProp, { const: tag }]] = consts;
      if (m.$ref) {
        const struct = refName(m.$ref, name);
        if (Object.keys(m.properties).length !== 1) unsupported(name, `member ${struct} has fields beside its $ref`);
        memberStructs.add(struct);
        const target = defs[struct] ?? unsupported(name, `$ref to missing ${struct}`);
        return { name: struct, tagProp, tag, fields: fieldsOf(target, struct, tagProp), doc: target.description };
      }
      return { name: name + pascal(tag), tagProp, tag, fields: fieldsOf(m, `${name}.${tag}`, tagProp), doc: m.description };
    });
    const tags = new Set(members.map((m) => m.tagProp));
    if (tags.size !== 1) unsupported(name, `members disagree on the tag field: ${[...tags]}`);
    return { kind: "union", tag: [...tags][0], members, doc: d.description };
  }

  // A struct that is a union member is generated as that member, with its tag. It cannot also
  // be a field type, because its standalone form would have no tag.
  const usedAsField = new Set();
  const walk = (t) => (t.k === "ref" ? usedAsField.add(t.name) : t.of && walk(t.of));
  for (const t of Object.values(types)) {
    for (const f of t.fields ?? []) walk(f.type);
    for (const m of t.members ?? []) for (const f of m.fields) walk(f.type);
  }
  for (const s of memberStructs) {
    if (usedAsField.has(s)) unsupported(s, "a union member struct cannot also be a field type");
    delete types[s];
  }
  for (const root of schema["x-roots"] ?? []) if (!types[root]) unsupported("schema", `root ${root} is not a type`);
  return { version, types };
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
// in Dart). Each helper is [name, lines].
function usedHelpers(helpers, body) {
  const calls = (text, name) => new RegExp(`(?<![\\w$.])${name}\\(`).test(text);
  const used = new Set();
  let text = body.join("\n");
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

function typescript({ version, types }) {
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
        if (kind === "brand") return `(str(${v}, ${at}) as ${t.name})`;
        return `decode${t.name}(${v}, ${at})`;
      }
      case "str": return `str(${v}, ${at})`;
      case "bool": return `bool(${v}, ${at})`;
      case "int": return `int(${v}, ${at}, ${t.min}, ${t.max})`;
      case "list": return `arr(${v}, ${at}).map((x${d}, i${d}) => ${dec(t.of, `x${d}`, tsAt(at, `[\${i${d}}]`), d + 1)})`;
      case "map": return `record(obj(${v}, ${at}), (x${d}, k${d}) => ${dec(t.of, `x${d}`, tsAt(at, `.\${k${d}}`), d + 1)})`;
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

  const struct = (name, fields, doc, tag) => {
    const out = [...jsdoc(doc), `export interface ${name} {`];
    if (tag) out.push(`  readonly ${tag.prop}: ${JSON.stringify(tag.value)};`);
    for (const f of fields) {
      out.push(...jsdoc(f.doc, "  "));
      const type = tsType(f.type) + (f.presence === "nullable" ? " | null" : "");
      out.push(`  readonly ${f.name}${f.presence === "optional" ? "?" : ""}: ${type};`);
    }
    out.push("}");
    out.push(`export function decode${name}(j: unknown, at = "$"): ${name} {`, fields.length || tag ? `  const o = obj(j, at);` : `  obj(j, at);`);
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
    ["arr", [`const arr = (j: unknown, at: string): readonly unknown[] => (Array.isArray(j) ? j : fail(at, "expected an array"));`]],
    // A decoded map has no prototype, so a key such as "toString" or "__proto__" is only ever a key.
    ["record", [
      `const record = <T>(o: Readonly<Record<string, unknown>>, f: (x: unknown, k: string) => T): Readonly<Record<string, T>> => {`,
      `  const r: Record<string, T> = Object.create(null);`,
      `  for (const [k, x] of Object.entries(o)) r[k] = f(x, k);`,
      `  return r;`,
      `};`,
    ]],
    ["str", [`const str = (j: unknown, at: string): string => (typeof j === "string" ? j : fail(at, "expected a string"));`]],
    ["bool", [`const bool = (j: unknown, at: string): boolean => (typeof j === "boolean" ? j : fail(at, "expected a boolean"));`]],
    ["int", [
      `const int = (j: unknown, at: string, min: number, max: number): number =>`,
      `  typeof j === "number" && Number.isInteger(j) && j >= min && j <= max ? j : fail(at, \`expected an integer from \${min} to \${max}\`);`,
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
        out.push(`/** A value this client does not know yet. Keeps the value that arrived. */`);
        out.push(`export interface ${name}Unknown {`, `  readonly raw: string;`, `}`);
        out.push(`export function decode${name}(j: unknown, at = "$"): ${name} {`, `  const s = str(j, at);`, `  switch (s) {`);
        for (const v of values) out.push(`    case ${v}:`);
        out.push(`      return s;`, `    default:`, `      return { raw: s };`, `  }`, `}`);
        out.push(`export function encode${name}(v: ${name}): string {`, `  return typeof v === "string" ? v : v.raw;`, `}`);
        break;
      }
      case "object":
        out.push(struct(name, t.fields, t.doc));
        break;
      case "union": {
        const tag = JSON.stringify(t.tag);
        out.push(...jsdoc(t.doc), `export type ${name} = ${[...t.members.map((m) => m.name), `${name}Unknown`].join(" | ")};`);
        out.push(`/** A kind this client does not know yet. \`raw\` keeps every field that arrived. */`);
        out.push(`export interface ${name}Unknown {`, `  readonly ${t.tag}: "$unknown";`, `  readonly raw: Readonly<Record<string, unknown>>;`, `}`);
        out.push(`export function decode${name}(j: unknown, at = "$"): ${name} {`, `  const o = obj(j, at);`, `  switch (tagOf(o, ${tag}, at)) {`);
        for (const m of t.members) out.push(`    case ${JSON.stringify(m.tag)}:`, `      return decode${m.name}(o, at);`);
        out.push(`    default:`, `      return { ${t.tag}: "$unknown", raw: o };`, `  }`, `}`);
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

const DART_RESERVED = new Set([
  "abstract", "as", "assert", "async", "await", "base", "break", "case", "catch", "class", "const",
  "continue", "covariant", "default", "deferred", "do", "dynamic", "else", "enum", "export",
  "extends", "extension", "external", "factory", "false", "final", "finally", "for", "Function",
  "get", "hide", "if", "implements", "import", "in", "interface", "is", "late", "library", "mixin",
  "new", "null", "of", "on", "operator", "part", "required", "rethrow", "return", "sealed", "set",
  "show", "static", "super", "switch", "sync", "this", "throw", "true", "try", "type", "typedef",
  "var", "void", "when", "while", "with", "yield", "values", "hashCode", "runtimeType", "toString",
  "toJson", "fromJson", "wire", "raw", "index", "name",
]);
const dartId = (n) => (DART_RESERVED.has(n) ? `${n}_` : n);
const dartStr = (s) => `'${s.replaceAll("\\", "\\\\").replaceAll("'", "\\'").replaceAll("$", "\\$")}'`;

function dart({ version, types }) {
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
        if (kind === "brand") return `${t.name}(_str(${v}, ${at}))`;
        return `${t.name}.fromJson(${v}, ${at})`;
      }
      case "str": return `_str(${v}, ${at})`;
      case "bool": return `_bool(${v}, ${at})`;
      case "int": return `_int(${v}, ${at}, ${t.min}, ${t.max})`;
      case "list": return `[for (final (i${d}, x${d}) in _list(${v}, ${at}).indexed) ${dec(t.of, `x${d}`, dartAt(at, `[$i${d}]`), d + 1)}]`;
      case "map": return `{for (final MapEntry(key: k${d}, value: x${d}) in _obj(${v}, ${at}).entries) k${d}: ${dec(t.of, `x${d}`, dartAt(at, `.$k${d}`), d + 1)}}`;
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

  const struct = (name, fields, d, parent, tag) => {
    const out = [...doc(d), `final class ${name}${parent ? ` extends ${parent}` : ""} {`];
    const params = fields.map((f) => `${f.presence === "optional" ? "" : "required "}this.${dartId(f.name)}`);
    out.push(`  const ${name}(${params.length ? `{${params.join(", ")}}` : ""});`);
    for (const f of fields) {
      out.push(...doc(f.doc, "  "), `  final ${dType(f.type)}${f.presence === "required" ? "" : "?"} ${dartId(f.name)};`);
    }
    out.push(`  factory ${name}.fromJson(Object? j, [String at = r'$']) {`, fields.length || tag ? `    final o = _obj(j, at);` : `    _obj(j, at);`);
    if (tag) {
      out.push(`    if (_tag(o, ${dartStr(tag.prop)}, at) != ${dartStr(tag.value)}) {`, `      _fail('$at.${tag.prop}', ${dartStr(`expected ${tag.value}`)});`, `    }`);
    }
    out.push(`    return ${name}(`);
    for (const f of fields) {
      const id = dartId(f.name), at = `'$at.${f.name}'`, key = dartStr(f.name);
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
      const id = dartId(f.name), key = dartStr(f.name);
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
    `/// The version of the contract this code was generated from.`,
    `const contractVersion = ${version};`,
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
    ["_list", [`List<Object?> _list(Object? j, String at) => j is List<Object?> ? j : _fail(at, 'expected an array');`]],
    ["_str", [`String _str(Object? j, String at) => j is String ? j : _fail(at, 'expected a string');`]],
    ["_bool", [`bool _bool(Object? j, String at) => j is bool ? j : _fail(at, 'expected a boolean');`]],
    ["_int", [
      `int _int(Object? j, String at, int min, int max) =>`,
      `    j is int && j >= min && j <= max ? j : _fail(at, 'expected an integer from $min to $max');`,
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
        out.push(...doc(t.doc), `extension type const ${name}(String value) {}`);
        break;
      case "enum":
        out.push(...doc(t.doc), `sealed class ${name} {`);
        out.push(`  static ${name} fromJson(Object? j, [String at = r'$']) {`, `    final s = _str(j, at);`);
        out.push(`    for (final v in ${name}Known.values) {`, `      if (v.wire == s) return v;`, `    }`, `    return ${name}Unknown(s);`, `  }`);
        out.push(`  String toJson();`, `}`);
        out.push(`enum ${name}Known implements ${name} {`);
        t.values.forEach((v, i) => out.push(...doc(v.doc, "  "), `  ${dartId(v.value)}(${dartStr(v.value)})${i === t.values.length - 1 ? ";" : ","}`));
        out.push(`  const ${name}Known(this.wire);`, `  final String wire;`, `  @override`, `  String toJson() => wire;`, `}`);
        out.push(`/// A value this client does not know yet. Keeps the value that arrived.`);
        out.push(`final class ${name}Unknown implements ${name} {`, `  const ${name}Unknown(this.raw);`, `  final String raw;`, `  @override`, `  String toJson() => raw;`, `}`);
        break;
      case "object":
        out.push(struct(name, t.fields, t.doc));
        break;
      case "union":
        out.push(...doc(t.doc), `sealed class ${name} {`, `  const ${name}();`);
        out.push(`  factory ${name}.fromJson(Object? j, [String at = r'$']) {`, `    final o = _obj(j, at);`, `    return switch (_tag(o, ${dartStr(t.tag)}, at)) {`);
        for (const m of t.members) out.push(`      ${dartStr(m.tag)} => ${m.name}.fromJson(o, at),`);
        out.push(`      _ => ${name}Unknown(o),`, `    };`, `  }`, `  Map<String, Object?> toJson();`, `}`);
        out.push(`/// A kind this client does not know yet. [raw] keeps every field that arrived.`);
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
