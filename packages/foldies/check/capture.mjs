// Visual proof: every state of one avatar per temperament at 48, 102 and 182 px, across the cycles,
// through a state change, and under reduced motion. Usage: node check/capture.mjs <out dir>
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from 'playwright-core';
import { chromiumPath, serveGallery } from './serve.mjs';

const out = process.argv[2];
if (!out) throw new Error('usage: node check/capture.mjs <out dir>');
mkdirSync(out, { recursive: true });

const cycleTimes = [0, 180, 300, 400, 600, 800, 1300, 2300, 2650, 3000];
const changeTimes = [0, 90, 150, 200, 300, 400, 600];
const report = [];

const gallery = await serveGallery();
const browser = await chromium.launch({ executablePath: chromiumPath() });
try {
  const open = async (query, media = {}) => {
    const page = await browser.newPage({ viewport: { width: 2600, height: 900 }, deviceScaleFactor: 2 });
    await page.emulateMedia(media);
    await page.goto(`${gallery.url}${query}&frozen`);
    await page.waitForSelector('[data-capture]');
    return page;
  };
  const shoot = async (page, tag) => {
    const shots = {};
    for (const el of await page.$$('[data-capture]')) {
      const name = await el.getAttribute('data-capture');
      shots[name] = await el.screenshot();
      writeFileSync(join(out, `${name}-${tag}.png`), shots[name]);
    }
    return shots;
  };
  const walk = async (page, times, tag) => {
    let at = 0;
    for (const t of times) {
      await page.evaluate(ms => window.__foldies.clock.advance(ms), t - at);
      at = t;
      await shoot(page, `${tag}${t}`);
    }
  };

  let page = await open('?only=study');
  await walk(page, cycleTimes, 't');
  await page.close();

  page = await open('?only=matrix');
  await walk(page, cycleTimes, 't');
  report.push(`cycle: every state, 4 temperaments × 3 sizes, at ${cycleTimes.join(', ')} ms`);
  await page.close();

  page = await open('?only=matrix&enter=working');
  await page.evaluate(() => window.__enter());
  await page.waitForFunction(() => document.querySelector('svg[data-state="done"]'));
  await walk(page, changeTimes, 'from-working-t');
  report.push(`state change from working to each state, at ${changeTimes.join(', ')} ms`);
  await page.close();

  // Small faces as a 1x screen shows them, still: only the fold and its sign tell the states apart.
  page = await browser.newPage({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 1 });
  await page.goto(`${gallery.url}?only=small&frozen`);
  await page.waitForSelector('[data-capture]');
  await shoot(page, '1x');
  report.push('small: every state of the family at 24 and 32 px, reduced motion, 1x');
  await page.close();

  for (const [label, query, media] of [
    ['forced', '?only=matrix&reduced', {}],
    ['system', '?only=matrix', { reducedMotion: 'reduce' }],
  ]) {
    page = await open(query, media);
    const before = await shoot(page, `reduced-${label}-t0`);
    await page.evaluate(() => window.__foldies.clock.advance(3000));
    const after = await shoot(page, `reduced-${label}-t3000`);
    const still = Object.keys(before).every(k => before[k].equals(after[k]));
    const says = await page.locator('.mono').first().textContent();
    report.push(`reduced motion (${label}): same pixels at 0 and 3000 ms: ${still}; the page says "${says}"`);
    if (!still) process.exitCode = 1;
    await page.close();
  }
} finally {
  await browser.close();
  await gallery.stop();
}
writeFileSync(join(out, 'capture-report.txt'), report.join('\n') + '\n');
console.log(report.join('\n'));
