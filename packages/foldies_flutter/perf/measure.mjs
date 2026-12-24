// Measures the gallery's bench page and holds it to perf/budget.json. Usage:
//   node perf/measure.mjs web <name> [slower]  runs it in Chrome (see tool/chrome.mjs), with the
//                                              processor that many times slower
//   node perf/measure.mjs log <name> <file>    reads the FOLDIES_BENCH lines a device printed
// Writes perf/results/<name>.json, and fails when a budget is passed.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';
import { withGallery } from '../tool/chrome.mjs';

const [mode, name, file] = process.argv.slice(2);
if (!['web', 'log'].includes(mode) || !name || (mode === 'log' && !file)) {
  throw new Error('usage: node perf/measure.mjs web <name> [slower] | log <name> <file>');
}
const mark = 'FOLDIES_BENCH ';
const here = path => new URL(path, import.meta.url);
const budget = JSON.parse(readFileSync(here('budget.json'), 'utf8'));

/** The report in the lines a run printed, or null while its end is missing. */
function read(lines) {
  const said = lines.filter(l => l.includes(mark)).map(l => JSON.parse(l.slice(l.indexOf(mark) + mark.length)));
  const first = said.findLastIndex(s => s.mode);
  if (first < 0 || !said.at(-1).end) return null;
  return { ...said[first], cases: said.slice(first + 1, -1) };
}

function inLog() {
  const report = read(readFileSync(file, 'utf8').split('\n'));
  if (!report) throw new Error(`no whole run in ${file}: wait for the page to show its table`);
  return report;
}

const inChrome = () =>
  withGallery(async (open, browser) => {
    const page = await open(null, { viewport: { width: 1200, height: 1400 } });
    const slower = Number(file ?? 1);
    const session = await page.context().newCDPSession(page);
    await session.send('Emulation.setCPUThrottlingRate', { rate: slower });
    const lines = [];
    const report = await new Promise((resolve, reject) => {
      const late = setTimeout(() => reject(new Error(`no end after ${lines.length} lines`)), 150000);
      page.on('pageerror', reject);
      page.on('console', message => {
        lines.push(message.text());
        const whole = read(lines);
        if (!whole) return;
        clearTimeout(late);
        resolve(whole);
      });
      page.goto(`${open.url}?only=bench`).catch(reject);
    });
    const gpu = await page.evaluate(() => {
      const gl = document.createElement('canvas').getContext('webgl');
      const info = gl?.getExtension('WEBGL_debug_renderer_info');
      return info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : 'none';
    });
    return { ...report, browser: browser.version(), gpu, slower };
  });

const report = mode === 'web' ? await inChrome() : inLog();
if (report.mode === 'debug') throw new Error('measured in debug mode: build with --profile');
const row = { measured: new Date().toISOString().slice(0, 10), host: `${cpus()[0].model}, load ${loadavg()[0].toFixed(1)}`, ...report };
mkdirSync(here('results/'), { recursive: true });
writeFileSync(here(`results/${name}.json`), JSON.stringify(row, null, 1) + '\n');

const ms = values => values.map(v => v.toFixed(2)).join(' / ');
console.log(`${report.platform}, ${report.mode}, ${report.refreshRate} Hz`);
console.log('| case | frames/s | build ms p50 / p95 / max | raster ms p50 / p95 / max | over a refresh | dropped |\n|---|---|---|---|---|---|');
const over = [];
// What a frame costs here with no Foldie in it: an emulator's raster time is mostly its wait for the
// screen, whatever is painted.
const floor = report.cases.find(c => c.name === 'no Foldie').raster[1];
for (const c of report.cases) {
  console.log(`| ${c.name} | ${(c.frames / c.seconds).toFixed(1)} | ${ms(c.build)} | ${ms(c.raster)} | ${c.late} | ${c.dropped ?? '-'} |`);
  const limit = budget.cases[c.name];
  if (!limit) throw new Error(`perf/budget.json has no case "${c.name}"`);
  const hold = (what, value, most) => {
    if (most !== undefined && value > most) over.push(`${c.name}: ${what} ${Number(value.toFixed(3))}, budget ${most}`);
  };
  hold('frames', c.frames, limit.frames);
  if (c.frames < (limit.least ?? 0)) over.push(`${c.name}: only ${c.frames} frames, of at least ${limit.least}`);
  hold('build p95 ms', c.build[1], limit.build);
  hold('raster p95 ms over a frame with no Foldie', c.raster[1] - floor, limit.raster);
  hold('dropped', c.dropped ?? 0, limit.dropped);
}
const missing = Object.keys(budget.cases).filter(name => !report.cases.some(c => c.name === name));
if (missing.length) over.push(`not measured: ${missing.join(', ')}`);
for (const line of over) console.log(`over budget: ${line}`);
if (over.length) process.exitCode = 1;
