// Frame budget with 50 avatars of 48 px on screen, at several CPU throttling rates, against the motion
// study's measurement. Also checks that avatars sleep off screen and in a hidden tab, and what a moving
// pointer costs. FOLDIES_ONLY=<regex> runs only the matching cases.
// Usage: node check/frames.mjs <out dir>
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from 'playwright-core';
import { chromiumPath, serveGallery } from './serve.mjs';

const out = process.argv[2];
if (!out) throw new Error('usage: node check/frames.mjs <out dir>');
mkdirSync(out, { recursive: true });
const seconds = Number(process.env.FOLDIES_SECONDS ?? 10);

const pct = (a, p) => {
  const s = [...a].sort((x, y) => x - y);
  return s[Math.min(s.length - 1, Math.floor(p * s.length))];
};

const gallery = await serveGallery();
const browser = await chromium.launch({ executablePath: chromiumPath() });
const rows = [];
try {
  const only = process.env.FOLDIES_ONLY ? new RegExp(process.env.FOLDIES_ONLY) : null;
  async function measure(label, { query = '?only=many', cpu = 1, worst = false, pointer = false, prepare } = {}) {
    if (only && !only.test(label)) return;
    const page = await browser.newPage({ viewport: { width: 1200, height: 1400 } });
    const cdp = await page.context().newCDPSession(page);
    await page.goto(gallery.url + query);
    await page.waitForTimeout(1500);
    if (prepare) await prepare(page);
    await cdp.send('Performance.enable');
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: cpu });
    const metrics = async () => Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map(m => [m.name, m.value]));
    const before = await metrics();
    const { f: frames, work } = await page.evaluate(
      ({ ms, worst, pointer }) =>
        new Promise(resolve => {
          const f = [];
          // Work counters: layout reads and attribute writes, whatever the host's load.
          const work = { reads: 0, writes: 0 };
          const rect = Element.prototype.getBoundingClientRect;
          const setAttr = Element.prototype.setAttribute;
          Element.prototype.getBoundingClientRect = function () {
            work.reads++;
            return rect.call(this);
          };
          Element.prototype.setAttribute = function (k, v) {
            work.writes++;
            return setAttr.call(this, k, v);
          };
          let last = performance.now();
          const end = last + ms;
          const poke = worst ? setInterval(() => window.__manyReact?.(), 600) : 0;
          // A mouse circling the grid at 125 moves a second, as a hand on a trackpad.
          let turn = 0;
          const move = pointer
            ? setInterval(() => {
                turn += 0.05;
                const x = 600 + 450 * Math.cos(turn);
                const y = 500 + 350 * Math.sin(turn);
                window.dispatchEvent(new PointerEvent('pointermove', { pointerType: 'mouse', clientX: x, clientY: y }));
              }, 8)
            : 0;
          const tick = t => {
            f.push(t - last);
            last = t;
            if (t < end) requestAnimationFrame(tick);
            else {
              clearInterval(poke);
              clearInterval(move);
              Element.prototype.getBoundingClientRect = rect;
              Element.prototype.setAttribute = setAttr;
              resolve({ f, work });
            }
          };
          requestAnimationFrame(tick);
        }),
      { ms: seconds * 1000, worst, pointer },
    );
    const after = await metrics();
    const perSecond = k => (((after[k] ?? 0) - (before[k] ?? 0)) * 1000) / seconds;
    const bots = await page.evaluate(() => document.querySelectorAll('svg[role="img"]').length);
    rows.push({
      case: label,
      bots,
      frames: frames.length,
      p50: pct(frames, 0.5),
      p95: pct(frames, 0.95),
      max: Math.max(...frames),
      over20: frames.filter(x => x > 20).length,
      scriptMsPerS: perSecond('ScriptDuration'),
      layoutMsPerS: perSecond('LayoutDuration'),
      styleMsPerS: perSecond('RecalcStyleDuration'),
      taskMsPerS: perSecond('TaskDuration'),
      readsPerFrame: work.reads / frames.length,
      writesPerFrame: work.writes / frames.length,
    });
    console.log(JSON.stringify(rows[rows.length - 1]));
    await page.close();
  }

  await measure('50 bots, CPU 1x');
  await measure('50 bots, CPU 4x', { cpu: 4 });
  await measure('50 bots, CPU 4x (repeat)', { cpu: 4 });
  await measure('50 bots, CPU 6x', { cpu: 6 });
  await measure('worst case: 50 reacting every 600 ms, CPU 4x', { cpu: 4, worst: true });
  await measure('worst case: 50 reacting every 600 ms, CPU 6x', { cpu: 6, worst: true });
  await measure('no bots, CPU 4x', { query: '?only=none', cpu: 4 });
  await measure('50 bots of 100 px, still pointer, CPU 1x', { query: '?only=many&size=100' });
  await measure('50 bots of 100 px, moving pointer, CPU 1x', { query: '?only=many&size=100', pointer: true });
  await measure('50 bots of 48 px, moving pointer, CPU 1x', { pointer: true });
  await measure('50 bots of 100 px, still pointer, CPU 4x', { query: '?only=many&size=100', cpu: 4 });
  await measure('50 bots of 100 px, moving pointer, CPU 4x', { query: '?only=many&size=100', cpu: 4, pointer: true });
  await measure('50 bots of 48 px, moving pointer, CPU 4x', { cpu: 4, pointer: true });
  await measure('50 bots scrolled off screen, CPU 4x', {
    cpu: 4,
    prepare: async page => {
      await page.evaluate(() => {
        document.body.style.paddingBottom = '6000px';
        window.scrollTo(0, 5000);
      });
      await page.waitForTimeout(500);
    },
  });
  await measure('50 bots in a hidden tab, CPU 4x', {
    cpu: 4,
    prepare: async page => {
      await page.evaluate(() => {
        Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' });
        document.dispatchEvent(new Event('visibilitychange'));
      });
    },
  });
} finally {
  await browser.close();
  await gallery.stop();
}

const f = n => n.toFixed(1);
const table = [
  '| case | bots | frames | p50 ms | p95 ms | max ms | over 20 ms | script ms/s | layout ms/s | style ms/s | tasks ms/s | layout reads/frame | attribute writes/frame |',
  '|---|---|---|---|---|---|---|---|---|---|---|---|---|',
  ...rows.map(r => `| ${r.case} | ${r.bots} | ${r.frames} | ${f(r.p50)} | ${f(r.p95)} | ${f(r.max)} | ${r.over20} | ${f(r.scriptMsPerS)} | ${f(r.layoutMsPerS)} | ${f(r.styleMsPerS)} | ${f(r.taskMsPerS)} | ${f(r.readsPerFrame)} | ${f(r.writesPerFrame)} |`),
].join('\n');
writeFileSync(join(out, 'frames.md'), table + '\n');
writeFileSync(join(out, 'frames.json'), JSON.stringify(rows, null, 1));
console.log(table);
