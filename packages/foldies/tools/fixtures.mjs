// Writes data/fixtures.json: the engine's frames for every case in tools/fixtures/cases.ts, for a
// second implementation to replay. Usage: node tools/fixtures.mjs [--check]. With --check it writes
// nothing and fails when the file breaks its schema or is not what the engine gives now.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import Ajv2020 from 'ajv/dist/2020.js';
import { fixturesText } from './fixtures/text.ts';

const root = fileURLToPath(new URL('..', import.meta.url));
const path = 'data/fixtures.json';
const check = process.argv.includes('--check');

const text = fixturesText();
const ajv = new Ajv2020({ allErrors: true, strict: true });
const validate = ajv.compile(JSON.parse(readFileSync(root + 'data/fixtures.schema.json', 'utf8')));
const value = JSON.parse(text);
if (!validate(value)) {
  for (const e of validate.errors) console.error(`${path}${e.instancePath}: ${e.message}`);
  process.exit(1);
}
if (!check) {
  writeFileSync(root + path, text);
  console.log(`fixtures: ${value.cases.length} cases written to ${path}`);
} else {
  let current = '';
  try {
    current = readFileSync(root + path, 'utf8');
  } catch {}
  if (current !== text) {
    console.error(`${path} is not what the engine gives now: run pnpm run fixtures, and make sure the change is meant`);
    process.exit(1);
  }
  console.log(`fixtures: ${value.cases.length} cases, up to date`);
}
