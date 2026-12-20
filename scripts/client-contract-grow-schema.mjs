// Writes a copy of the contract's schema with one more kind, to show that an exhaustive match
// in each client stops compiling when the contract grows.
//
//   node scripts/client-contract-grow-schema.mjs <schema.json> <out.json> event-kind|enum-value
//
// The new kind's name says what it is, and the script refuses to run if the contract already has
// it, so a real kind is never mistaken for the added one.

import fs from "node:fs";

const [from, to, what] = process.argv.slice(2);
const schema = JSON.parse(fs.readFileSync(from, "utf8"));
const additions = {
  "event-kind": ["Event", "grownEventKind", (kind) => ({
    type: "object",
    properties: { type: { type: "string", const: kind }, botId: { $ref: "#/$defs/BotId" } },
    required: ["type", "botId"],
  })],
  "enum-value": ["SuspendReason", "grownEnumValue", (value) => ({ type: "string", const: value })],
};
const [def, name, member] = additions[what] ?? (() => { throw new Error(`unknown addition ${what}`); })();
if (JSON.stringify(schema).includes(JSON.stringify(name))) throw new Error(`the contract already has ${name}; pick another name here`);
const members = schema.$defs[def].anyOf;
const open = members.at(-1); // the open member, which stays last
members.splice(members.length - 1, 0, member(name));
// A union's open member excludes every known tag.
if (open.properties) Object.values(open.properties)[0].not.enum.push(name);
fs.writeFileSync(to, JSON.stringify(schema, null, 2));
