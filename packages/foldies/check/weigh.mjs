// What a consumer's bundle of @foldbots/foldies/description weighs, minified and gzipped, and which
// package modules it pulls in. Fails if one of them is the engine, the scheduler, the painter, the
// motion or geometry tables, or React. Usage: node check/weigh.mjs
import { gzipSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const entry = `${root}src/description.ts`;
const consumers = {
  'the whole description entry': `export * from ${JSON.stringify(entry)};`,
  'parseLook and lookToJson only': `export { parseLook, lookToJson } from ${JSON.stringify(entry)};`,
  'stateOrFallback only': `export { stateOrFallback } from ${JSON.stringify(entry)};`,
};
const forbidden = /(engine|scheduler|paint|Foldie|generated\/(motion|geometry))\.tsx?$|node_modules\/react/;

let failed = false;
for (const [label, source] of Object.entries(consumers)) {
  const out = await build({
    configFile: false,
    logLevel: 'silent',
    root,
    plugins: [
      {
        name: 'consumer',
        enforce: 'pre',
        resolveId: id => (id.endsWith('virtual-consumer') ? '\0consumer' : null),
        load: id => (id === '\0consumer' ? source : null),
      },
    ],
    build: { write: false, minify: true, lib: { entry: 'virtual-consumer', formats: ['es'], fileName: 'consumer' } },
  });
  const chunk = (Array.isArray(out) ? out[0] : out).output.find(o => o.type === 'chunk');
  const modules = chunk.moduleIds.filter(id => !id.startsWith('\0')).map(id => id.replace(root, ''));
  const bad = modules.filter(m => forbidden.test(m));
  if (bad.length) failed = true;
  console.log(`${label}: ${chunk.code.length} bytes minified, ${gzipSync(chunk.code).length} gzipped; modules: ${modules.join(', ')}${bad.length ? `; FORBIDDEN: ${bad.join(', ')}` : ''}`);
}
if (failed) process.exit(1);
