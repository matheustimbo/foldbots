#!/usr/bin/env node
// Checks what the production build ships and what the app's code says:
//   - dist/ (a production build) holds no string of the mock service or its scenario. The build
//     itself fails on a mock module in its graph (vite.config.ts); this catches the text a
//     minifier keeps whatever it renames.
//   - no file of the app, its build, or the token source names the engine behind the service
//   - no source file holds a literal control, bidi, or invisible character: tests and scenarios
//     write them as escapes, so the code reads as it runs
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
const read = (path) => readFileSync(path, "utf8");

const failures = [];
const forbid = (paths, pattern, why) => {
  for (const path of paths.filter(text)) {
    const match = read(path).match(pattern);
    if (match) failures.push(`${relative(root, path)}: ${why} (${JSON.stringify(match[0])})`);
  }
};

/** The text of every string literal in a source file, and of the fixed parts of its templates. */
const literals = (source) =>
  [...source.matchAll(/"((?:[^"\\\n]|\\.)*)"|`([^`]*)`/g)].flatMap(([, quoted, template]) =>
    quoted !== undefined ? [quoted] : (template ?? "").split(/\$\{[^}]*\}/),
  );

const dist = files(join(root, "dist"));
const src = files(join(root, "src")).filter(text).map(read).join("\n");
// What only the mock says: its literals of 8 characters or more that no file of the app holds.
const mockOnly = [...new Set(files(join(root, "mock")).filter(text).flatMap((path) => literals(read(path))))].filter(
  (s) => s.length >= 8 && !s.includes("\\") && !src.includes(s),
);
if (mockOnly.length < 20) failures.push(`mock/: only ${mockOnly.length} strings to look for; the check has nothing to stand on`);
for (const path of dist.filter(text)) {
  const built = read(path);
  const found = mockOnly.find((s) => built.includes(s));
  if (found) failures.push(`${relative(root, path)}: the production build carries the mock (${JSON.stringify(found)})`);
}

const engine = /\bT3(?:\s*Code)?\b|t3code/i;
// Minified code has identifiers like `t3`, so the build is searched for the name as text only.
forbid(dist, /T3[\s_-]*Code|t3code/i, "names the engine");
forbid([...files(join(root, "src")), ...files(join(root, "public")), ...files(join(root, "mock")), join(root, "index.html"), join(root, "../../design/tokens.json")], engine, "names the engine");

const sources = [...files(join(root, "src")), ...files(join(root, "public")), ...files(join(root, "mock")), ...files(join(root, "scripts")), join(root, "index.html")];
forbid(sources, /[\p{Cc}\p{Cf}\u2028\u2029](?<![\t\n\r])/u, "holds a literal invisible character; write it as an escape");

if (failures.length > 0) {
  for (const f of failures) console.error(`FAIL ${f}`);
  process.exit(1);
}
console.log(`ok: ${dist.length} built files carry none of the mock's ${mockOnly.length} strings, and no file names the engine`);
