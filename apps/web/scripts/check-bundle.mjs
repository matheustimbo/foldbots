#!/usr/bin/env node
// Checks what the production build ships and what the app's code says:
//   - dist/ (a production build) holds nothing of the mock service or its scenario
//   - no file of the app, its build, or the token source names the engine behind the service
// Usage: node scripts/check-bundle.mjs (after `pnpm build`)
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const root = new URL("..", import.meta.url).pathname;
const files = (dir) =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
const text = (path) => /\.(js|css|html|ts|tsx|json|mjs)$/.test(path);

const failures = [];
const forbid = (paths, pattern, why) => {
  for (const path of paths.filter(text)) {
    const match = readFileSync(path, "utf8").match(pattern);
    if (match) failures.push(`${relative(root, path)}: ${why} (${JSON.stringify(match[0])})`);
  }
};

const dist = files(join(root, "dist"));
forbid(dist, /MockService|message-seed|bot-bento|Posso enviar a correção/, "the production build carries the mock");
const engine = /\bT3(?:\s*Code)?\b|t3code/i;
// Minified code has identifiers like `t3`, so the build is searched for the name as text only.
forbid(dist, /T3[\s_-]*Code|t3code/i, "names the engine");
forbid([...files(join(root, "src")), ...files(join(root, "mock")), join(root, "index.html"), join(root, "../../design/tokens.json")], engine, "names the engine");

if (failures.length > 0) {
  for (const f of failures) console.error(`FAIL ${f}`);
  process.exit(1);
}
console.log(`ok: ${dist.length} built files carry no mock, and no file names the engine`);
