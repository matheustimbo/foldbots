// Records what the TypeScript painter writes, for test/drawing_test.dart to hold this one to:
// every shape in every state, each part and what only some frames draw. Usage, after
// `pnpm install`: node tool/drawing.mjs [--check]. With --check it writes nothing and fails when
// test/data/drawing.json is not what the TypeScript package draws now.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const foldies = fileURLToPath(new URL('../../foldies/', import.meta.url));
const file = fileURLToPath(new URL('../test/data/drawing.json', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(foldies + 'package.json').resolve('vite')).href);
const vite = await createServer({ root: foldies, configFile: false, appType: 'custom', logLevel: 'error', server: { middlewareMode: true, hmr: false, ws: false } });

const cases = [];
try {
  const load = path => vite.ssrLoadModule(path);
  const { FoldieEngine } = await load('/src/engine.ts');
  const { paintFrame } = await load('/src/paint.tsx');
  const { bandPath, creasePath } = await load('/src/outline.ts');
  const { mouthless } = await load('/src/geometry.ts');
  const { seeded } = await load('/src/random.ts');
  const { lookParts, stateKeys } = await load('/src/description.ts');

  const record = (look, state, { size = 104, ticks = 40, hold = [], react = [] } = {}) => {
    const seed = cases.length + 1;
    const engine = new FoldieEngine({ state, temperament: look.temperament, size, now: 0, random: seeded(seed) });
    for (const name of hold) engine.hold(name, true, 0, false);
    for (const name of react) engine.react(name, 0, false);
    let frame;
    for (let i = 0; i < ticks; i++) frame = engine.tick(i * 16, 0.016, { reduced: false, target: null });
    const parts = {};
    paintFrame(frame, look, mouthless(size), (part, attr, value) => ((parts[part] ??= {})[attr] = value));
    if (look.cheek === 'crease') parts.trim.d = creasePath(look.shape);
    if (look.cheek === 'band') parts.trim.d = bandPath(look.shape);
    cases.push({ look, state, size, seed, ticks, hold, react, parts });
  };

  // Each shape and state once, with the other parts taking turns so that every value comes up.
  let turn = 0;
  const next = part => lookParts[part][turn % lookParts[part].length];
  const look = shape => ({ version: 2, shape, paint: next('paint'), eyes: next('eyes'), mouth: next('mouth'), cheek: lookParts.cheek[Math.floor(turn / 6 + turn) % 6], temperament: next('temperament') });
  for (const shape of lookParts.shape) {
    for (const state of stateKeys) {
      record(look(shape), state, { size: turn % 5 === 4 ? 24 : 104, ticks: 5 + ((turn * 7) % 60) });
      turn++;
    }
  }
  const odd = [
    ['idle', { hold: ['asleep'], ticks: 90 }],
    ['idle', { hold: ['dragged'] }],
    ['idle', { hold: ['petting'] }],
    ['done', { react: ['streak'], ticks: 20 }],
    ['idle', { react: ['dizzy'], ticks: 20 }],
    ['error', { hold: ['asksForHelp'] }],
  ];
  for (const [state, options] of odd) {
    for (const cheek of ['glasses', 'brows']) record({ ...look('sheet'), cheek }, state, options);
    turn++;
  }
  // Upright stroke eyes nearly closed: the one time they flatten.
  record({ ...look('pebble'), eyes: 'line', temperament: 'curious' }, 'idle', { hold: ['drowsy'], ticks: 194 });
} finally {
  await vite.close();
}

const text = `{"about": "Written by tool/drawing.mjs from the TypeScript painter. Do not edit.", "cases": [\n${cases.map(c => JSON.stringify(c)).join(',\n')}\n]}\n`;
if (!process.argv.includes('--check')) {
  mkdirSync(fileURLToPath(new URL('../test/data/', import.meta.url)), { recursive: true });
  writeFileSync(file, text);
  console.log(`drawing: ${cases.length} cases written`);
} else if (readFileSync(file, 'utf8') !== text) {
  console.error('test/data/drawing.json is not what the TypeScript package draws now: run node tool/drawing.mjs');
  process.exitCode = 1;
} else console.log(`drawing: ${cases.length} cases, up to date`);
