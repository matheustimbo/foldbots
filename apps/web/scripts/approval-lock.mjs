// The approval lock in a real browser: an approval may be offered only after every line of what it
// approves was on screen, and must be offered once it was. What was on screen is asked of the
// browser (what is painted at each line's place), not of the app.
import { setTimeout as wait } from "node:timers/promises";
import { middle, press, steady } from "./moving.mjs";

/** Window sizes: a desktop, a phone, heights between, and both at 200% zoom (half the CSS pixels). */
const SIZES = [
  [1440, 400], [1440, 480], [1440, 560], [1440, 640], [1440, 760], [1440, 900],
  [390, 460], [390, 520], [390, 600], [390, 700], [390, 844], [844, 390],
  [720, 450, 2], [720, 200, 2], [195, 422, 2], [195, 260, 2],
];
/** A short request, one with fields, the longest a bot can make, and one question whose options answer at once. */
const REQUESTS = [
  ["command", "scenario=away", "bento", "Aprovar"],
  ["questions", "scenario=requests", "coral", "Enviar resposta"],
  ["long", "scenario=hostile", "bento", "Aprovar"],
  ["question", "scenario=busy", "jade", "Completa"],
];
const AT_ONCE = 12;

/**
 * Runs in the page before the app. In every frame it notes the lines of the request painted then,
 * so it knows what was on screen before the app reacts to it. `window.stands(answer)` tells.
 */
export function watch() {
  let box = null;
  let seen = new Set();
  let count = 0;
  let missing = "";
  const note = () => {
    requestAnimationFrame(note);
    const now = document.querySelector(".request-detail");
    if (now === null) return;
    if (now !== box) [box, seen] = [now, new Set()];
    count = 0;
    missing = "";
    const walker = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(), n = 0; node !== null; node = walker.nextNode(), n++) {
      if (node.data.trim() === "" || node.parentElement.closest(".visually-hidden")) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      [...range.getClientRects()].forEach((line, i) => {
        if (line.width < 1) return;
        count++;
        const at = document.elementFromPoint(line.left + line.width / 2, line.top + line.height / 2);
        if (at !== null && node.parentElement.contains(at)) seen.add(`${n} ${i}`);
        if (!seen.has(`${n} ${i}`)) missing ||= node.data.slice(0, 30);
      });
    }
  };
  requestAnimationFrame(note);
  window.stands = (answer) => {
    const button = [...(box?.parentElement.querySelectorAll(".answers button") ?? [])].find((b) => b.textContent === answer);
    return { whole: count > 0 && missing === "", seen: seen.size, all: count, missing, enabled: button !== undefined && !button.disabled };
  };
}
export const stands = (page, answer) => page.evaluate((a) => window.stands(a), answer);

const frames = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(() => done())))));

async function open(page, base, [, query, bot, answer]) {
  await page.goto(`${base}?${query}#/c/channel-bot-${bot}`);
  const button = page.locator(".answers button", { hasText: new RegExp(`^${answer}$`) });
  await button.waitFor();
  await page.evaluate(() => document.fonts.ready);
  await frames(page);
}

/**
 * Reads the request as a person does: down its letter, from its start to its end, and in each place
 * down the request's own box. Where there is little height, only the conversation scrolls. `each`
 * returns true to stop.
 */
export async function read(page, each) {
  await page.locator(".request-detail").waitFor();
  const to = async (outer, inner) => {
    const more = await page.evaluate(([y, x]) => {
      const box = document.querySelector(".request-detail");
      const letter = box.closest(".letter");
      const log = box.closest(".log");
      const logRect = log.getBoundingClientRect();
      const talk = log.closest(".conversation");
      const head = talk?.querySelector(".conversation-header");
      const notices = talk?.querySelector(".conversation-notices");
      const writing = talk?.querySelector(".writing");
      const headBottom = head ? Math.max(...[...head.querySelectorAll(".identity, .round")].map((el) => el.getBoundingClientRect().bottom), 0) : 0;
      const noticesBottom = notices ? notices.getBoundingClientRect().bottom : 0;
      const clearTop = Math.max(logRect.top + 10, headBottom + 8, noticesBottom + 8);
      const writingParts = writing
        ? [...writing.children].filter((el) => !el.classList.contains("visually-hidden") && !el.classList.contains("to-end") && el.getBoundingClientRect().height > 0)
        : [];
      const clearBottom = writingParts.length > 0 ? Math.min(logRect.bottom - 10, ...writingParts.map((el) => el.getBoundingClientRect().top - 8)) : logRect.bottom - 10;
      const visibleHeight = Math.max(40, clearBottom - clearTop);
      log.scrollTop += letter.getBoundingClientRect().top - clearTop;
      const step = Math.max(8, Math.min(box.clientHeight, letter.clientHeight, visibleHeight) * 0.45);
      const past = Math.max(letter.scrollHeight - letter.clientHeight, letter.clientHeight + 20 - visibleHeight);
      log.scrollTop += Math.min(y * step, Math.max(0, letter.clientHeight + 20 - visibleHeight));
      letter.scrollTop = y * step;
      box.scrollTop = x * step;
      return { outer: y * step < past, inner: x * step < box.scrollHeight - box.clientHeight };
    }, [outer, inner]);
    await frames(page);
    return more;
  };
  for (let outer = 0; ; outer++) {
    for (let inner = 0; ; inner++) {
      const more = await to(outer, inner);
      if (await each()) return;
      if (more.inner) continue;
      if (more.outer) break;
      return;
    }
  }
}

/** Reads the whole request on screen, which an approval waits for. */
export const readWhole = (page) => read(page, () => false);

/**
 * The fonts come while the owner reads, when the first part of the request is already out of sight, or a
 * second after the page when nothing is there to read yet. One reading must be enough.
 */
async function lateFonts(newPage, base) {
  const late = async ([kind, query, bot, answer]) => {
    const page = await newPage(390, 460);
    let come;
    const coming = new Promise((resolve) => (come = resolve));
    await page.route(/\.woff2?$/, async (route) => {
      await coming;
      await route.continue();
    });
    await page.goto(`${base}?${query}#/c/channel-bot-${bot}`);
    setTimeout(come, 1000);
    let part = 0;
    await read(page, async () => {
      if (++part !== 4) return;
      come();
      await page.evaluate(() => document.fonts.ready);
      await frames(page);
    });
    await wait(300);
    const once = await stands(page, answer);
    await page.context().close();
    return { label: `approval lock: ${kind}: with fonts that come while it is read, one reading is enough`, actual: once.enabled, expected: true };
  };
  return Promise.all(REQUESTS.map(late));
}

/** `anyPage(width, height, options)` opens a page of its own context. Returns checks for the report. */
export async function approvalLock(anyPage, base) {
  const newPage = async (...how) => {
    const page = await anyPage(...how);
    await page.addInitScript(watch);
    return page;
  };
  const checks = [];
  const add = (label, actual, expected) => checks.push({ label: `approval lock: ${label}`, actual, expected });

  const jobs = SIZES.flatMap((size) => REQUESTS.map((request) => [size, request]));
  const work = async () => {
    for (let job = jobs.shift(); job !== undefined; job = jobs.shift()) {
      const [[width, height, scale = 1], request] = job;
      const [kind, , , answer] = request;
      const page = await newPage(width, height, { deviceScaleFactor: scale });
      await open(page, base, request);
      let early = null;
      let now = await stands(page, answer);
      if (now.enabled && !now.whole) early = `on opening, ${now.seen} of ${now.all} lines seen, not "${now.missing}"`;
      if (!now.enabled) {
        await read(page, async () => {
          now = await stands(page, answer);
          if (now.enabled && !now.whole) early ??= `${now.seen} of ${now.all} lines seen, not "${now.missing}"`;
          return now.enabled;
        });
      }
      const at = `${kind} at ${width} x ${height}${scale === 1 ? "" : ", 200% zoom"}`;
      add(`${at}: never offered before every line was on screen`, early, null);
      add(`${at}: offered once it was`, `${now.enabled ? "offered" : "off"}, ${now.whole ? "all seen" : `not "${now.missing}"`}`, "offered, all seen");
      add(`${at}: nothing runs off its side`, await page.evaluate(() => { const box = document.querySelector(".request-detail"); return box.scrollWidth <= box.clientWidth; }), true);
      await page.context().close();
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  checks.sort((a, b) => a.label.localeCompare(b.label));

  // The request comes to fit without a scroll: a rotation, a bar that collapses, a keyboard that closes.
  const [command, , long] = REQUESTS;
  const grown = await newPage(390, 520);
  await open(grown, base, command);
  const small = await stands(grown, "Aprovar");
  // The conversation behind may scroll as the window grows. That is not what has to unlock it.
  await grown.evaluate(() => window.addEventListener("scroll", (e) => e.stopImmediatePropagation(), true));
  await grown.setViewportSize({ width: 390, height: 844 });
  await frames(grown);
  await wait(100);
  const big = await stands(grown, "Aprovar");
  add("390 x 520 does not show it all", `${small.enabled} ${small.whole}`, "false false");
  add("grown to 390 x 844 with no scroll, it is offered", `${big.enabled} ${big.whole}`, "true true");
  await grown.context().close();

  // Straight to the end: the middle was never on screen.
  const jumped = await newPage(390, 844);
  await open(jumped, base, long);
  await jumped.locator(".request-detail").evaluate((el) => (el.scrollTop = el.scrollHeight));
  await frames(jumped);
  const end = await stands(jumped, "Aprovar");
  add("a jump to the end of a long request does not offer it", `${end.enabled} ${end.whole}`, "false false");
  await jumped.context().close();

  checks.push(...(await lateFonts(newPage, base)));

  // Two requests, one above the other. Answering the first brings the second under the pointer.
  const pair = await newPage(1440, 900);
  await pair.goto(`${base}?scenario=pair#/c/channel-bot-bento`);
  const approve = pair.getByRole("log").getByRole("button", { name: "Aprovar", exact: true });
  if ((await approve.first().waitFor({ timeout: 3000 }).then(() => approve.count(), () => 0)) === 2) {
    await pair.getByRole("log").evaluate((log) => (log.scrollTop = 0));
    await frames(pair);
    await pair.getByRole("log").evaluate((log) => (log.scrollTop = log.scrollHeight));
    await frames(pair);
    const ended = pair.locator(".request-ended");
    await press(pair, approve.first());
    await ended.first().waitFor();
    await pair.mouse.click(...(await middle(approve.first()))); // the second request's button, where the pointer now lands
    await wait(150);
    add("a second click right after an answer approves nothing else", await ended.count(), 1);
    await wait(1100);
    await steady(pair);
    if (await approve.count()) await approve.first().click();
    await ended.nth(1).waitFor();
    add("the second request takes an approval a moment later", await ended.count(), 2);
  } else add("the scenario of two requests is there", false, true);
  await pair.context().close();
  return checks;
}
