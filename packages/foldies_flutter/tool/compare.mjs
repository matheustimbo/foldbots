// Lays the Flutter still faces over the TypeScript ones, pixel by pixel in Chrome: the eight bots of
// the gallery in every state, at 104 and at 24 px. Usage: node tool/compare.mjs <out dir>, after
// what tool/chrome.mjs asks for. Fails when a face is further from its twin than edge smoothing goes.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { foldies, fromFoldies, withGallery } from './chrome.mjs';

const out = process.argv[2];
if (!out) throw new Error('usage: node tool/compare.mjs <out dir>');
mkdirSync(out, { recursive: true });
// How far a face may be from its twin: the share of its pixels that differ by more than a quarter of
// the range in some channel. Two rasterizers smooth the same edge differently; a moved part shows.
const allowed = { 104: 0.003, 24: 0.02 };

const { createServer } = (await fromFoldies('vite'));
const vite = await createServer({ root: foldies, configFile: false, appType: 'custom', logLevel: 'error', server: { middlewareMode: true, hmr: false, ws: false } });
let html;
let places;
try {
  const { FoldieStill } = await vite.ssrLoadModule('/src/FoldieStill.tsx');
  const { stateKeys } = await vite.ssrLoadModule('/src/description.ts');
  const { createElement } = (await fromFoldies('react')).default;
  const { renderToStaticMarkup } = (await fromFoldies('react-dom/server')).default;
  const bot = (name, shape, paint, eyes, mouth, cheek, temperament) => ({ name, look: { v: 2, shape, paint, eyes, mouth, cheek, temperament } });
  const family = [
    bot('Íris', 'drop', 'iris', 'round', 'smile', 'glasses', 'shy'),
    bot('Bento', 'ears', 'peach', 'round', 'smile', 'spot', 'calm'),
    bot('Coral', 'arch', 'mint', 'moon', 'smirk', 'plain', 'curious'),
    bot('Pipa', 'kite', 'sky', 'oval', 'smile', 'plain', 'lively'),
    bot('Musgo', 'pebble', 'leaf', 'line', 'none', 'plain', 'calm'),
    bot('Vega', 'tent', 'sun', 'oval', 'none', 'plain', 'curious'),
    bot('Tomé', 'sheet', 'pitanga', 'block', 'smile', 'brows', 'lively'),
    bot('Nina', 'loaf', 'sand', 'wide', 'smirk', 'band', 'calm'),
  ];
  places = family.flatMap(({ name, look }, row) =>
    stateKeys.flatMap((state, column) => [
      { name, look, state, size: 104, left: column * 120 + 8, top: row * 120 + 8 },
      { name, look, state, size: 24, left: column * 120 + 8, top: 960 + row * 60 + 8 },
    ]),
  );
  html = places
    .map(({ name, look, state, size, left, top }) =>
      `<div style="position:absolute;line-height:0;left:${left}px;top:${top}px">${renderToStaticMarkup(createElement(FoldieStill, { look, state, name, size }))}</div>`)
    .join('');
} finally {
  await vite.close();
}

await withGallery(async open => {
  const view = { viewport: { width: 1200, height: 1440 }, deviceScaleFactor: 2 };
  const errors = [];
  const [theirs, ours] = await Promise.all([open(null, view), open('?only=sheet', { ...view, errors })]);
  await theirs.setContent(`<body style="margin:0;background:#17151b">${html}</body>`);
  await ours.waitForTimeout(2000);
  const shots = { typescript: await theirs.screenshot(), flutter: await ours.screenshot() };
  if (errors.length) throw new Error(errors.join('\n'));
  for (const [name, png] of Object.entries(shots)) writeFileSync(join(out, `sheet-${name}.png`), png);
  const [a, b] = Object.values(shots).map(png => `data:image/png;base64,${png.toString('base64')}`);
  const faces = await theirs.evaluate(
    async ({ a, b, places }) => {
      const pixels = async url => {
        const image = await createImageBitmap(await (await fetch(url)).blob());
        const canvas = new OffscreenCanvas(image.width, image.height);
        const context = canvas.getContext('2d');
        context.drawImage(image, 0, 0);
        return context;
      };
      const [one, two] = [await pixels(a), await pixels(b)];
      return places.map(({ name, state, size, left, top }) => {
        const box = [left * 2, top * 2, size * 2, size * 2];
        const [p, q] = [one.getImageData(...box).data, two.getImageData(...box).data];
        let far = 0;
        let sum = 0;
        for (let i = 0; i < p.length; i += 4) {
          const d = Math.max(...[0, 1, 2].map(c => Math.abs(p[i + c] - q[i + c])));
          sum += d;
          if (d > 64) far++;
        }
        const n = p.length / 4;
        return { face: `${name} ${state} ${size}`, size, far: far / n, mean: sum / n };
      });
    },
    { a, b, places },
  );
  faces.sort((x, y) => y.far / allowed[y.size] - x.far / allowed[x.size]);
  for (const size of [104, 24]) {
    const of = faces.filter(f => f.size === size);
    console.log(`${size} px: ${of.length} faces, worst ${(of[0].far * 100).toFixed(2)}% (${of[0].face}), mean difference ${(of.reduce((s, f) => s + f.mean, 0) / of.length).toFixed(2)} of 255`);
  }
  const bad = faces.filter(f => f.far > allowed[f.size]);
  for (const f of bad.slice(0, 20)) console.log(`too far: ${f.face} ${(f.far * 100).toFixed(2)}%`);
  if (bad.length) process.exitCode = 1;
});
