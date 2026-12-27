#!/usr/bin/env node
// Puts in the web build the fonts that Flutter's engine asks for when a letter is not in the app's own: the emoji, the
// symbols, and every alphabet but the Latin ones. The engine asks for each by the path that it has in Google's
// servers, under the `fontFallbackBaseUrl` of web/flutter_bootstrap.js, and a browser takes only those that it needs.
// tool/fallback_fonts.txt has them all: the SHA-256, the size and the path. They are downloaded once, into .cache of the
// repository, and are checked each time they are used. All are under the SIL Open Font License.
// Usage: node tool/fallback_fonts.mjs [folder of the build]
//        node tool/fallback_fonts.mjs --pin    writes the list anew, for another Flutter
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, lstatSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as wait } from "node:timers/promises";

const FROM = process.env.FOLDBOTS_FONTS_FROM ?? "https://fonts.gstatic.com/s/";
const LIST = fileURLToPath(new URL("fallback_fonts.txt", import.meta.url));
const CACHE = process.env.FOLDBOTS_FONTS_CACHE ?? fileURLToPath(new URL("../../../.cache/fallback-fonts", import.meta.url));
const AT_ONCE = 16;
const TRIES = 5;

const fail = (why) => {
  console.error(`FAIL ${why}`);
  process.exit(1);
};
const sum = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** The paths that the engine of this Flutter knows. */
const asked = () => {
  const sdk = process.env.FOLDBOTS_FLUTTER ?? fail("this needs FOLDBOTS_FLUTTER, which tool/flutter.sh sets");
  const text = readFileSync(join(sdk, "engine/src/flutter/lib/web_ui/lib/src/engine/font_fallback_data.dart"), "utf8");
  const paths = [...text.matchAll(/NotoFont\(\s*'[^']*',\s*'([^']*)'/g)].map(([, path]) => path);
  if (paths.length === 0 || paths.some((path) => !/^[a-z0-9]+\/v\d+\/[\w.-]+$/.test(path))) fail("the engine's list of fonts has another form now");
  return paths;
};

const download = async (path) => {
  for (let tries = 1; ; tries++) {
    try {
      const answer = await fetch(FROM + path, { signal: AbortSignal.timeout(60_000) });
      if (!answer.ok) throw new Error(`it answered ${answer.status}`);
      return Buffer.from(await answer.arrayBuffer());
    } catch (error) {
      if (tries === TRIES) return fail(`${FROM}${path} could not be downloaded: ${error.cause?.code ?? error.message}`);
      await wait(500 * 2 ** tries);
    }
  }
};

/** Does `work` for each of `all`, some at a time. */
const each = async (all, work) => {
  const left = [...all.entries()];
  const done = [];
  await Promise.all(Array.from({ length: AT_ONCE }, async () => { for (let one; (one = left.shift()); ) done[one[0]] = await work(one[1]); }));
  return done;
};

if (process.argv[2] === "--pin") {
  const lines = await each(asked(), async (path) => {
    const bytes = await download(path);
    return `${sum(bytes)} ${bytes.length} ${path}\n`;
  });
  writeFileSync(LIST, lines.join(""));
  console.log(`${lines.length} fonts are in the list`);
  process.exit();
}

const build = process.argv[2] ?? "build/web";
const fonts = readFileSync(LIST, "utf8").trim().split("\n").map((line) => line.split(" "));
const listed = fonts.map(([, , path]) => path);
if (listed.join() !== asked().join()) fail("this Flutter asks for other fonts than tool/fallback_fonts.txt has. Write it anew: node tool/fallback_fonts.mjs --pin");

let came = 0;
await each(fonts, async ([hash, , path]) => {
  const [kept, to] = [join(CACHE, path), join(build, "fallback-fonts", path)];
  // What is kept there is not trusted, and is not what it says when a run was killed.
  if (!existsSync(kept) || !lstatSync(kept).isFile() || sum(readFileSync(kept)) !== hash) {
    const bytes = await download(path);
    if (sum(bytes) !== hash) fail(`${FROM}${path} is not the one that tool/fallback_fonts.txt has`);
    rmSync(kept, { recursive: true, force: true });
    mkdirSync(dirname(kept), { recursive: true });
    writeFileSync(`${kept}.${process.pid}`, bytes);
    renameSync(`${kept}.${process.pid}`, kept);
    came++;
  }
  mkdirSync(dirname(to), { recursive: true });
  copyFileSync(kept, to);
});
copyFileSync(new URL("fallback_fonts_license.txt", import.meta.url), join(build, "fallback-fonts/OFL.txt"));
const total = fonts.reduce((all, [, size]) => all + Number(size), 0);
console.log(`${fonts.length} fallback fonts, ${total} bytes, ${came} of them downloaded now`);
