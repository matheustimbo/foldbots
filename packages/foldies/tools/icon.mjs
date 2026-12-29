// Draws the app's icon: the face of one Foldie, which fills it to the edge. Usage, after `pnpm install`:
//   FOLDIES_CHROMIUM=/usr/bin/chromium node tools/icon.mjs   writes design/icon/ and the icons of apps/app for iOS and macOS
//   node tools/icon.mjs --check                              writes nothing, and fails when one of them is not as it has to be
// The face and its colours come from this package. The check draws the vectors again; of the
// pictures it reads the size and whether they have an alpha channel, for each browser paints an edge a little differently.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const look = { version: 2, shape: 'sheet', paint: 'iris', eyes: 'oval', mouth: 'smile', cheek: 'plain', temperament: 'calm' };
/** The square of the face's box of 100 that the icon shows: where it begins, and its edge. Its last corner is on the fold. */
const [left, top, side] = [9, 13, 80];

const root = fileURLToPath(new URL('../../../', import.meta.url));
const here = fileURLToPath(new URL('..', import.meta.url));
const read = path => {
  try {
    return readFileSync(root + path);
  } catch {
    return null;
  }
};

const vite = await createServer({ root: here, configFile: false, appType: 'custom', logLevel: 'error', server: { middlewareMode: true, hmr: false, ws: false } });
let face;
try {
  const { FoldieStill } = await vite.ssrLoadModule('/src/index.ts');
  // The size only says whether it has a mouth, which a face of 32 px and below has not.
  face = size => renderToStaticMarkup(createElement(FoldieStill, { look, state: 'idle', name: 'FoldBots', size, decorative: true })).replace(/^<svg[^>]*>|<\/svg>$/g, '');
} finally {
  await vite.close();
}

/** What the drawing of a part is filled with. */
function fillOf(drawn, part) {
  const found = drawn.match(new RegExp(`<path data-part="${part}"[^>]* fill="([^"]+)"`));
  if (!found) throw new Error(`the face has no ${part} to take a colour from`);
  return found[1];
}

/**
 * The icon in a box of 1024. The skin goes on to the edge, and the fold on to the corner, so nothing is behind the face:
 * iOS allows no clear icon, and macOS 26 puts one that is no rounded tile on a grey tile of its own. iOS rounds the
 * corners itself. A Mac shows what it gets: a rounded tile with room around it.
 */
function icon(px, mac) {
  const tile = mac ? 824 : 1024;
  const at = (1024 - tile) / 2;
  const scale = tile / side;
  const drawn = face((px * 100 * scale) / 1024);
  // It begins inside the fold, so that no line shows where the two meet.
  const corner = `<path transform="rotate(-3 50 91)" d="M90.41 64.29L74 74L63.21 91.49L64 130H130V61.5Z" fill="${fillOf(drawn, 'fold')}"/>`;
  const all = `<rect x="${at}" y="${at}" width="${tile}" height="${tile}" fill="${fillOf(drawn, 'skin')}"/><g transform="translate(${at - left * scale} ${at - top * scale}) scale(${scale})">${drawn}${corner}</g>`;
  const cut = mac ? `<clipPath id="tile"><rect x="${at}" y="${at}" width="${tile}" height="${tile}" rx="185"/></clipPath><g clip-path="url(#tile)">${all}</g>` : all;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${px}" height="${px}" viewBox="0 0 1024 1024">${cut}</svg>\n`;
}

const vectors = [
  ['design/icon/foldbots.svg', icon(1024, false)],
  ['design/icon/foldbots-mac.svg', icon(1024, true)],
];
const pictures = [['design/icon/foldbots-1024.png', 1024, false], ['design/icon/foldbots-60.png', 60, false], ['design/icon/foldbots-mac-1024.png', 1024, true]];
for (const system of ['ios', 'macos']) {
  const set = `apps/app/${system}/Runner/Assets.xcassets/AppIcon.appiconset/`;
  const files = new Map(JSON.parse(read(set + 'Contents.json')).images.map(({ filename, size, scale }) => [filename, Math.round(parseFloat(size) * parseFloat(scale))]));
  for (const [name, px] of files) pictures.push([set + name, px, system === 'macos']);
}

/** What the head of a PNG says: its edges, and whether it has an alpha channel. */
function headOf(png) {
  if (!png || png.toString('latin1', 1, 4) !== 'PNG') return 'no picture';
  const alpha = png[25] === 4 || png[25] === 6 || png.includes('tRNS');
  return `${png.readUInt32BE(16)}x${png.readUInt32BE(20)}, ${alpha ? 'alpha' : 'no alpha'}`;
}

if (!process.argv.includes('--check')) {
  const { chromium } = await import('playwright-core');
  const { chromiumPath } = await import('../check/serve.mjs');
  mkdirSync(root + 'design/icon', { recursive: true });
  for (const [path, text] of vectors) writeFileSync(root + path, text);
  const browser = await chromium.launch({ executablePath: chromiumPath() });
  try {
    for (const [path, px, mac] of pictures) {
      const page = await browser.newPage({ viewport: { width: px, height: px } });
      await page.setContent(`<style>body{margin:0}svg{display:block}</style>${icon(px, mac)}`);
      writeFileSync(root + path, await page.screenshot({ omitBackground: mac }));
      await page.close();
    }
  } finally {
    await browser.close();
  }
}

const wrong = [];
for (const [path, text] of vectors) if (read(path)?.toString('utf8') !== text) wrong.push(`${path} is not what the package draws now`);
for (const [path, px, mac] of pictures) {
  const want = `${px}x${px}, ${mac ? 'alpha' : 'no alpha'}`;
  const got = headOf(read(path));
  if (got !== want) wrong.push(`${path} has to be ${want}, and is ${got}`);
}
if (wrong.length) {
  console.error([...wrong, 'run: FOLDIES_CHROMIUM=/usr/bin/chromium pnpm run icon'].join('\n'));
  process.exit(1);
}
console.log(`icon: ${vectors.length} drawings and ${pictures.length} pictures, up to date`);
