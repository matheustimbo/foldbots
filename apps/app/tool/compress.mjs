#!/usr/bin/env node
// Puts beside each file of the web build the same file compressed with Brotli and with gzip, for the service to
// send: the best of each takes seconds, which is too long for a request and for a start.
// `main.dart.wasm.<h>.br` is `main.dart.wasm`, where <h> is the first 16 digits of the file's SHA-256: the service
// (crates/central/src/web.rs) takes no other for a form of it, so one of an earlier build does no harm.
// Usage: node tool/compress.mjs [folder of the build]
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { brotliCompress, constants, gzip } from "node:zlib";

process.env.UV_THREADPOOL_SIZE ??= String(availableParallelism());
const build = process.argv[2] ?? "build/web";
const FORM = /\.[0-9a-f]{16}\.(br|gz)(\.part)?$/;
/** What a browser asks for. The page is left out: the service writes in it. */
const SENT = /(\.(js|mjs|wasm|json|css|ttf|otf|bin|frag|txt)|\/NOTICES)$/;
/** Below this a form saves no packet. */
const LEAST = 1024;

const files = readdirSync(build, { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => join(entry.parentPath, entry.name));
for (const file of files.filter((file) => FORM.test(file))) rmSync(file);

const [brotli, zip] = [promisify(brotliCompress), promisify(gzip)];
const total = { plain: 0, br: 0, gz: 0 };
await Promise.all(
  files
    .filter((file) => SENT.test(file) && !FORM.test(file))
    .map(async (file) => {
      const plain = readFileSync(file);
      if (plain.length < LEAST) return;
      const params = { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_LGWIN]: 24, [constants.BROTLI_PARAM_SIZE_HINT]: plain.length };
      const [br, gz] = await Promise.all([brotli(plain, { params }), zip(plain, { level: 9 })]);
      const hash = createHash("sha256").update(plain).digest("hex").slice(0, 16);
      total.plain += plain.length;
      for (const [ending, form] of Object.entries({ br, gz })) {
        total[ending] += form.length;
        if (form.length >= plain.length * 0.95) continue;
        // It gets its name once it is whole: the service goes by the name, and one cut short would pass for it.
        const name = `${file}.${hash}.${ending}`;
        writeFileSync(`${name}.part`, form);
        renameSync(`${name}.part`, name);
      }
    }),
);
console.log(`compressed ${total.plain} bytes: ${total.br} with Brotli, ${total.gz} with gzip`);
