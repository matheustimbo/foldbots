// Writes a copy of the contract's schema with one more kind, to show that an exhaustive match
// in each client stops compiling when the contract grows.
//
//   node scripts/client-contract-grow-schema.mjs <schema.json> <out.json> event-kind|enum-value

import fs from "node:fs";

const [from, to, what] = process.argv.slice(2);
const schema = JSON.parse(fs.readFileSync(from, "utf8"));
const additions = {
  "event-kind": ["Event", {
    type: "object",
    properties: { type: { type: "string", const: "botCreated" }, botId: { $ref: "#/$defs/BotId" } },
    required: ["type", "botId"],
  }],
  "enum-value": ["SuspendReason", { type: "string", const: "quotaExhausted" }],
};
const [def, member] = additions[what] ?? (() => { throw new Error(`unknown addition ${what}`); })();
const members = schema.$defs[def].anyOf;
members.splice(members.length - 1, 0, member); // before the open member, which stays last
fs.writeFileSync(to, JSON.stringify(schema, null, 2));
