// The example built for the web, served on a free local port and opened in Chrome. For compare.mjs
// and perf/measure.mjs. Needs `flutter build web --wasm --profile --no-web-resources-cdn` in
// example/ first, and FOLDIES_CHROMIUM.
import { once } from 'node:events';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

export const foldies = fileURLToPath(new URL('../../foldies/', import.meta.url));
/** A module of the TypeScript package's own node_modules. */
export const fromFoldies = async name =>
  import(pathToFileURL(createRequire(foldies + 'package.json').resolve(name)).href);

const root = fileURLToPath(new URL('../example/build/web/', import.meta.url));
const types = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.mjs': 'text/javascript',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.png': 'image/png',
};

/** Runs `use(open, browser)`: `open(query, options)` gives a page of the gallery, or a blank one for null. */
export async function withGallery(use) {
  const executablePath = process.env.FOLDIES_CHROMIUM;
  if (!executablePath) throw new Error('Set FOLDIES_CHROMIUM to a Chromium or Chrome binary, for example /usr/bin/chromium');
  if (!existsSync(join(root, 'main.dart.wasm'))) {
    throw new Error('No web build: run `flutter build web --wasm --profile --no-web-resources-cdn` in packages/foldies_flutter/example');
  }
  const server = createServer((request, response) => {
    const path = normalize(decodeURIComponent(new URL(request.url, 'http://x').pathname));
    const file = join(root, path === '/' ? 'index.html' : path);
    if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' });
    response.end(readFileSync(file));
  }).listen(0, '127.0.0.1');
  await once(server, 'listening');
  const { chromium } = (await fromFoldies('playwright-core')).default;
  let browser;
  try {
    browser = await chromium.launch({ executablePath, args: process.platform === 'darwin' ? ['--use-angle=metal'] : [] });
    const open = async (query, { errors = [], ...options } = {}) => {
      const page = await browser.newPage(options);
      page.on('pageerror', error => errors.push(String(error)));
      if (query !== null) {
        await page.goto(open.url + query);
        await page.waitForSelector('flutter-view', { state: 'attached', timeout: 20000 });
      }
      return page;
    };
    open.url = `http://127.0.0.1:${server.address().port}/`;
    return await use(open, browser);
  } finally {
    await browser?.close();
    server.closeAllConnections();
    server.close();
  }
}
