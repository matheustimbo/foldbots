#!/usr/bin/env node
// The visual check. It serves the mock build and takes a picture of every screen and state at four widths in
// the three themes, and in each measures what a picture can hide: text or a control that is cut, and text
// with too little contrast. Then the design's measures against the tokens, the widths from 320 to 1920, the
// keyboard, a browser that darkens pages by itself, the text bots choose, 200% zoom, a large default font,
// letters that move under a click (moving.mjs), the approval lock (approval-lock.mjs), two taps at one point
// (wrong-taps.mjs), hostile text with formatting (formatted.mjs), and taps that land on another device than
// the one the owner saw (stray-taps.mjs). The states of the design of the owner's devices come from
// designed.mjs, those of making a bot from making.mjs, those of editing one from editing.mjs, and those of a
// channel's pages from channels.mjs, by the design's own names. Those of updates, and whole updates, come from
// updating.mjs. Nothing here compares a picture with the design's prototype.
// Usage: pnpm build:mock && node scripts/capture.mjs <out dir> [chromium path]
// Writes PNGs and measures.json to <out dir>. Never writes inside the repository.
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { approvalLock, readWhole } from "./approval-lock.mjs";
import { arrivesInShort, movingLetters, press, steady, unfold } from "./moving.mjs";
import { wrongTaps } from "./wrong-taps.mjs";
import { confirms } from "./confirms.mjs";
import { addDevice, designed, onTheDay, pressSeen, remove } from "./designed.mjs";
import { formatted } from "./formatted.mjs";
import { making } from "./making.mjs";
import { channels } from "./channels.mjs";
import { editings } from "./editing.mjs";
import { AGAINST, firstPaint } from "./first-paint.mjs";
import { strayTaps } from "./stray-taps.mjs";
import { FULLEST, UPDATE_DAY, updating, wholeUpdates } from "./updating.mjs";

const [out, executablePath = "/usr/bin/chromium"] = process.argv.slice(2);
if (!out) throw new Error("usage: capture.mjs <out dir> [chromium path]");
mkdirSync(out, { recursive: true });
const { size } = JSON.parse(readFileSync(new URL("../../../design/tokens.json", import.meta.url), "utf8"));

const WIDTHS = [[390, 844], [720, 844], [1024, 768], [1440, 900]];
const THEMES = ["dark", "blue", "light"];
/** From a small phone to a large desktop, with both sides of each change of layout. */
const EVERY_WIDTH = [320, 360, 390, 430, 599, 600, 720, 839, 840, 1024, 1199, 1200, 1920];
/** Pages open at once. */
const AT_ONCE = 6;
/** The least contrast of text, and of what is not text. */
const TEXT_CONTRAST = 4.5;
const SHAPE_CONTRAST = 3;

// Clear of 4773, where docs/first-bot.md has the owner run T3 Code.
const port = 4800 + Math.floor(Math.random() * 200);
const server = spawn("pnpm", ["exec", "vite", "preview", "--outDir", "dist-mock", "--port", String(port), "--strictPort", "--host", "127.0.0.1"], {
  cwd: new URL("..", import.meta.url).pathname,
  stdio: ["ignore", "pipe", "inherit"],
  detached: true,
});
await new Promise((resolve, reject) => {
  server.stdout.on("data", (d) => String(d).includes(String(port)) && resolve());
  server.on("exit", (code) => reject(new Error(`preview exited with ${code}`)));
});
const base = `http://127.0.0.1:${port}/`;
const browser = await chromium.launch({ executablePath, headless: true });
const checks = [];
const add = (label, actual, expected) => checks.push({ label, actual, expected });
const near = (label, actual, expected) => checks.push({ label, actual, expected, ok: Math.abs(actual - expected) < 0.51 });

/** Runs every job, `AT_ONCE` at a time. */
async function all(jobs, work) {
  const left = [...jobs];
  await Promise.all(
    Array.from({ length: AT_ONCE }, async () => {
      for (let job = left.shift(); job !== undefined; job = left.shift()) await work(job);
    }),
  );
}

async function newPage(width, height, { theme = "dark", from = browser, day = false, ...options } = {}) {
  const context = await from.newContext({
    viewport: { width, height },
    deviceScaleFactor: 1,
    locale: "pt-BR",
    timezoneId: "America/Sao_Paulo",
    colorScheme: theme === "light" ? "light" : "dark",
    ...options,
  });
  if (theme === "blue") await context.addInitScript(() => localStorage.setItem("foldbots.dark", "blue"));
  if (day) await onTheDay(context, day === true ? undefined : day);
  context.setDefaultTimeout(10_000); // everything is local: a longer wait is a failure
  const page = await context.newPage();
  page.on("pageerror", (error) => add(`no error in the page (${page.url()})`, error.message, null));
  page.on("requestfailed", (request) => add(`every file loads (${page.url()})`, `${request.url()} ${request.failure()?.errorText}`, null));
  return page;
}

const channel = (name) => `#/c/channel-${name}`;
const go = (page, query, hash = "", path = "") => page.goto(`${base}${path}?${query}${hash}`);
const shot = async (page, name) => {
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: join(out, `${name}.png`) });
};
const box = (page, selector) => page.locator(selector).first().boundingBox();
const answer = (page, name) => page.getByRole("log").getByRole("button", { name, exact: true });
const FONTS = ['400 14px "Geist Mono Variable"'];
const settled = async (page) => {
  await page.locator("h1, .splash").first().waitFor();
  await page.evaluate((fonts) => Promise.all(fonts.map((font) => document.fonts.load(font))), FONTS);
  await page.waitForTimeout(150);
};
/** What `read` gives once it is as expected, or what it still gives after two seconds: a loaded machine draws late. */
async function eventually(read, expected) {
  for (const until = Date.now() + 2000; ; await new Promise((resolve) => setTimeout(resolve, 100))) {
    const now = await read();
    if (JSON.stringify(now) === JSON.stringify(expected) || Date.now() > until) return now;
  }
}

/** What the page cuts: text out of the box drawn around it, anything out of what clips it or out of the window, a control under another thing, a page that scrolls. */
const cut = (page, expected = []) => eventually(() => page.evaluate(cuts), expected);
const NOT_AT_END = "the log is not at its end";
const cuts = () => {
  const bad = [];
  const name = (el) => `${el.tagName.toLowerCase()}.${[...el.classList].join(".")} "${el.textContent.slice(0, 24)}"`;
  const shown = (el) => el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && !el.closest(".visually-hidden") && getComputedStyle(el).clipPath !== "inset(50%)";
  const boxes = ".balloon, .fact-box, .option, .answer, .notice, .letter, .toast, .composer, .search-field, .panel-row, .profile-row, .row, .device-detail, .copy-box, .name-field, .way, .choice, .strip, .add-device, .pick, .face-option, .text-line, .folder-button, .answered-row, .menu, .drawer, .make-columns, .theme-card, .night-dark, .channel-column, .prefixed, .fold-inside, .channel-actions button, .held, .removed-end, .band, .at-work, .steps, .patch, .pill, .box";
  const clips = (el) => {
    for (let at = el.parentElement; at; at = at.parentElement) if (getComputedStyle(at).overflowX !== "visible") return at;
    return document.documentElement;
  };
  for (const el of document.querySelectorAll(".said, .wraps, .row-end, .fb-text-place, button, input, h1, h2, h3, p")) {
    if (!shown(el) || el.parentElement.closest(".ellipsis")) continue;
    for (const around of [clips(el), el.parentElement.closest(boxes)]) {
      if (around === null) continue;
      const [r, a] = [el.getBoundingClientRect(), around.getBoundingClientRect()];
      if (r.width > 0 && (r.right > a.right + 1 || r.left < a.left - 1)) bad.push(`${name(el)} leaves ${around.tagName.toLowerCase()}.${around.className}`);
    }
  }
  // Text on one line ends in "…" when it does not fit, after enough of it to know it by. Any other text shows whole.
  for (const el of document.querySelectorAll(".ellipsis")) {
    const least = Math.min(el.scrollWidth, 3 * parseFloat(getComputedStyle(el).fontSize));
    if (shown(el) && el.textContent !== "" && el.clientWidth < least) bad.push(`${name(el)} shows ${el.clientWidth} px of its text`);
  }
  for (const el of document.querySelectorAll("button, h1, h2, h3, p, span, legend, label, time")) {
    if (!shown(el) || el.closest(".ellipsis, .standing-name, svg") || el.querySelector(".ellipsis")) continue;
    if (el.scrollWidth > el.clientWidth + 1 && el.clientWidth > 0 && getComputedStyle(el).overflowX !== "visible") bad.push(`${name(el)} hides ${el.scrollWidth - el.clientWidth} px`);
  }
  // What closes an open menu lies under it, and is what a finger presses everywhere around it.
  const veil = document.querySelector(".menu-veil");
  if (veil !== null) {
    const [v, m] = [veil.getBoundingClientRect(), veil.parentElement.querySelector(".menu, .drawer").getBoundingClientRect()];
    const [midX, midY] = [(m.left + m.right) / 2, (m.top + m.bottom) / 2];
    const around = [[m.top - v.top, midX, (v.top + m.top) / 2], [m.left - v.left, (v.left + m.left) / 2, midY], [v.right - m.right, (m.right + v.right) / 2, midY], [v.bottom - m.bottom, midX, (m.bottom + v.bottom) / 2]].filter(([room]) => room > 4);
    if (around.length === 0) bad.push(`${name(veil)} has no room around the menu`);
    for (const [, x, y] of around) {
      const at = document.elementFromPoint(x, y);
      if (at !== veil) bad.push(`${name(veil)} is under ${at === null ? "nothing" : name(at)}`);
    }
  }
  // Each control in view is what a finger there would press, but for those out of reach behind an open menu,
  // or mid-scroll rows passing under their own pane's floating glass header/footer (which scrolling clears).
  for (const el of document.querySelectorAll(":is(button, input, textarea):not([inert] *, .menu-veil)")) {
    const r = el.getBoundingClientRect();
    const [x, y] = [r.left + r.width / 2, r.top + r.height / 2];
    const within = [...function* up(p) { for (; p; p = p.parentElement) if (getComputedStyle(p).overflowY !== "visible") yield p.getBoundingClientRect(); }(el.parentElement)];
    if (!shown(el) || y < 0 || y > window.innerHeight || within.some((w) => y < w.top || y > w.bottom)) continue;
    const at = document.elementFromPoint(x, y);
    if (at !== null && !el.contains(at) && !at.contains(el) && !at.closest(".group-head, label")) {
      const scroller = el.closest(".list, .page-scroll, .log");
      const pane = scroller?.parentElement ?? null;
      const chrome = pane !== null ? at.closest(".top, .bottom") : null;
      const underFloatingTop = chrome !== null && chrome.classList.contains("top") && pane.contains(chrome) && scroller.scrollTop > 2;
      const underFloatingBottom =
        chrome !== null && chrome.classList.contains("bottom") && pane.contains(chrome) && scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight > 2;
      if (!underFloatingTop && !underFloatingBottom) bad.push(`${name(el)} is under ${name(at)}`);
    }
  }
  if (document.documentElement.scrollWidth > window.innerWidth) bad.push(`the page is ${document.documentElement.scrollWidth} px wide in ${window.innerWidth} px`);
  if (document.documentElement.scrollHeight > window.innerHeight + 1) bad.push(`the page is ${document.documentElement.scrollHeight} px high in ${window.innerHeight} px`);
  const log = document.querySelector("[role=log]");
  const notices = document.querySelector(".conversation-notices");
  const first = log?.querySelector(".column > :first-child");
  if (notices?.childElementCount && first && first.getBoundingClientRect().top + log.scrollTop < notices.getBoundingClientRect().bottom - 1) {
    bad.push("the first item cannot scroll clear of the conversation notice");
  }
  if (log && log.scrollHeight - log.scrollTop - log.clientHeight > 32) bad.push("the log is not at its end") /* NOT_AT_END: this runs in the page */;
  return bad;
};

/** Text whose contrast with what is painted behind it is under `least`. A control that is off is exempt, and named apart. */
const faint = (page, least) =>
  page.evaluate((least) => {
    const canvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    const rgb = (color) => {
      canvas.clearRect(0, 0, 1, 1);
      canvas.fillStyle = color;
      canvas.fillRect(0, 0, 1, 1);
      return canvas.getImageData(0, 0, 1, 1).data;
    };
    const light = ([r, g, b]) => [r, g, b].map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
    const ratio = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const behind = (el) => {
      for (let at = el; at; at = at.parentElement) {
        const color = rgb(getComputedStyle(at).backgroundColor);
        if (color[3] === 255) return color;
      }
      return rgb(getComputedStyle(document.body).backgroundColor);
    };
    const bad = new Set();
    let least_ = Infinity;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
      const el = node.parentElement;
      if (node.data.trim() === "" || el.closest(".visually-hidden, svg, script, :disabled") || !el.checkVisibility({ checkOpacity: true })) continue;
      const is = ratio(light(rgb(getComputedStyle(el).color)), light(behind(el)));
      least_ = Math.min(least_, is);
      if (is < least) bad.add(`${is.toFixed(2)} .${[...el.classList].join(".")} "${node.data.slice(0, 20)}"`);
    }
    return { bad: [...bad], least: least_ };
  }, least);

const openGroup = (page, name) => page.getByRole("button", { name: new RegExp(`^${name}`) }).click();

const field = (page) => page.locator(".composer textarea");
/** A bot of the page's own mock asks one more question. */
const opens = (page, bot, prompt) =>
  page.evaluate(
    ([bot, prompt]) => window.mock.service.ask(window.mock.request("request-more", bot, new Date().toISOString(), { kind: "questions", questions: [{ header: "", prompt, options: [], multiple: false, ownWords: true, required: true }] }, { summary: prompt })),
    [bot, prompt],
  );

/** What cannot be taken back, after its first press. */
const asks = async (page, control) => {
  await control.waitFor();
  if (await page.getByRole("log").count()) await steady(page);
  await control.click();
  await page.locator("[data-asking=ready]").waitFor();
};

/** Every state, as its address and what brings the page to it. `below`: more of the conversation is under what shows. `from`: the least width that has it. */
const states = [
  { name: "home", query: "scenario=busy", beside: "empty-side" },
  { name: "home-open", query: "scenario=busy" },
  { name: "home-closed", query: "scenario=busy", ready: async (page) => { await openGroup(page, "Precisam de você"); await openGroup(page, "Trabalhando"); await openGroup(page, "Conversas"); } },
  { name: "home-closed-open-row", from: 600, query: "scenario=busy", hash: channel("bot-iris"), ready: async (page) => { await page.locator("[data-message]").first().waitFor(); await openGroup(page, "Trabalhando"); } },
  { name: "home-away", query: "scenario=away" },
  { name: "home-nobody", query: "scenario=ordinary" },
  { name: "home-full", query: "scenario=busy&full" },
  { name: "question", query: "scenario=busy", hash: channel("bot-jade"), ready: (page) => answer(page, "Completa").waitFor() },
  { name: "approval", query: "scenario=busy", hash: channel("bot-bento"), ready: (page) => answer(page, "Negar").waitFor() },
  { name: "questions", query: "scenario=requests", hash: channel("bot-coral"), ready: (page) => answer(page, "Enviar resposta").waitFor() },
  {
    name: "question-left",
    query: "scenario=busy",
    hash: channel("bot-jade"),
    ready: async (page) => {
      await press(page, page.getByRole("button", { name: "Escrever uma mensagem" }));
      await field(page).fill("Espere: ainda falta revisar o texto.");
    },
  },
  {
    name: "question-gone",
    query: "scenario=busy",
    hash: channel("bot-jade"),
    ready: async (page) => {
      await answer(page, "Completa").waitFor();
      await field(page).fill("A curta no celular, a completa no computador");
      await page.evaluate(() => window.mock.service.resolve("request-plural", { by: "withdrawn" }));
      await page.locator(".request-ended").waitFor();
      await field(page).press("Enter");
      await page.getByRole("button", { name: "Enviar como mensagem" }).waitFor();
    },
  },
  {
    name: "two-questions",
    query: "scenario=busy",
    hash: channel("bot-vega"),
    ready: async (page) => {
      const inWords = answer(page, "Responder com suas palavras");
      await inWords.waitFor();
      await opens(page, "bot-vega", "Guardo as medições antigas?");
      await unfold(page);
      await page.locator("[data-asks]").nth(1).waitFor();
      await press(page, inWords.last());
      await field(page).fill("Só as deste mês");
    },
  },
  {
    name: "news",
    query: "scenario=away",
    hash: channel("bot-bento"),
    below: true,
    ready: async (page) => {
      await answer(page, "Negar").waitFor();
      await steady(page);
      await opens(page, "bot-bento", "Posso apagar o branch antigo?");
      await page.locator(".news").waitFor();
    },
  },
  { name: "arrived", query: "scenario=busy", ready: arrivesInShort, below: true },
  {
    name: "arrived-closed",
    query: "scenario=busy",
    ready: async (page) => {
      await arrivesInShort(page);
      await page.locator(".news").click();
      await steady(page);
    },
  },
  { name: "asks", query: "scenario=busy", hash: channel("bot-bento"), ready: (page) => asks(page, answer(page, "Cancelar a tarefa")) },
  { name: "asks-question", query: "scenario=busy", hash: channel("bot-jade"), ready: (page) => asks(page, answer(page, "Dispensar a pergunta")) },
  { name: "asks-away", query: "scenario=away", ready: (page) => asks(page, page.getByRole("button", { name: "Dispensar o aviso" })) },
  {
    name: "asks-note",
    query: "scenario=busy",
    hash: channel("bot-bento"),
    ready: async (page) => {
      await press(page, answer(page, "Negar com um recado"));
      await page.getByRole("textbox", { name: /^Recado para/ }).fill("Espere o CI terminar.");
      await asks(page, answer(page, "Negar e enviar o recado"));
    },
  },
  {
    name: "pressed-too-soon",
    query: "scenario=busy",
    hash: channel("bot-bento"),
    ready: async (page) => {
      await answer(page, "Negar").waitFor();
      await steady(page);
      const { width, height } = page.viewportSize();
      await page.setViewportSize({ width, height: height - 60 });
      // In one step: on a busy machine the second in which nothing answers is over before a second message to the page.
      await page.waitForFunction(() => {
        const deny = document.querySelector("[data-moved]") && [...document.querySelectorAll("[role=log] button")].find((el) => el.textContent === "Negar");
        deny?.click();
        return Boolean(deny);
      });
      await page.locator(".refused-press").waitFor();
    },
  },
  { name: "stopped", query: "scenario=busy", hash: channel("bot-pipa"), ready: (page) => page.locator(".letter-stopped").waitFor() },
  {
    name: "answered",
    query: "scenario=busy",
    hash: channel("bot-jade"),
    ready: async (page) => {
      await press(page, answer(page, "Completa"));
      await page.locator(".request-ended").waitFor();
      await page.getByText(/^Tudo certo|^Certo|^Obrigad/).first().waitFor({ timeout: 700 }).catch(() => {});
    },
  },
  { name: "channel", query: "scenario=busy", hash: channel("release"), ready: (page) => page.locator("[data-message]").first().waitFor() },
  // Every kind of formatting a bot writes.
  { name: "formatted", query: "scenario=busy", hash: channel("bot-kiko"), ready: (page) => page.locator(".formatted").waitFor() },
  {
    name: "full",
    query: "scenario=busy&full",
    hash: channel("bot-coral"),
    ready: async (page) => {
      await page.getByRole("textbox", { name: "Mensagem para Triagem" }).fill("Feche as issues repetidas.");
      await page.keyboard.press("Enter");
      await page.getByText(/^Não enviada\. O espaço está cheio\./).waitFor();
    },
  },
  {
    name: "refused",
    query: "scenario=away&refuse=invalid",
    hash: channel("bot-coral"),
    ready: async (page) => {
      await page.getByRole("textbox", { name: "Mensagem para Coral" }).fill("Uma mensagem que o serviço recusa");
      await page.keyboard.press("Enter");
      await page.getByText("Não enviada. O serviço não aceitou o conteúdo.").waitFor();
    },
  },
  { name: "home-offline", query: "scenario=away&offline", ready: (page) => page.locator(".connection-banner").waitFor() },
  { name: "offline", query: "scenario=away&offline", hash: channel("bot-bento"), ready: (page) => page.getByText(/^Sem conexão\. Para aprovar/).waitFor() },
  // What the design does not draw of a device that is out: it may have been the last one, or it was.
  { name: "out-perhaps-last", query: "entry=deviceRemoved", ready: (page) => page.getByText(/^Se outro aparelho ainda/).waitFor() },
  { name: "out-last", query: "devices=one&this=pc", hash: "#/ajustes/aparelhos", ready: async (page) => { await remove(page, "Computador"); await page.getByText(/^Para voltar, rode este comando/).waitFor(); } },
  // Nor a link that was not cancelled, one that only this computer opens, and one too long for a code.
  {
    name: "link-not-cancelled",
    query: "devices=four",
    hash: "#/ajustes/aparelhos",
    ready: async (page) => {
      await addDevice(page);
      await page.evaluate(() => {
        window.mock.service.refuseConnections(true);
        window.mock.service.dropConnections();
      });
      await page.locator(".connection-banner").waitFor();
      await pressSeen(page, "Cancelar o link");
      await page.getByText(/^O link não foi cancelado\./).waitFor();
    },
  },
  { name: "link-here-only", query: "devices=four&address=http://localhost:4000", hash: "#/ajustes/aparelhos", ready: (page) => addDevice(page, ".link-card") },
  { name: "link-no-code", query: `devices=four&address=https://${"lume.".repeat(40)}example`, hash: "#/ajustes/aparelhos", ready: (page) => addDevice(page, ".link-card") },
  // Seen on the day of the design's example.
  ...[...designed, ...making, ...editings, ...channels].map((state) => ({ ...state, name: `design-${state.name}`, day: true })),
  ...updating.map((state) => ({ ...state, name: `update-${state.name}`, day: UPDATE_DAY })),
];
const stateOf = (name) => states.find((state) => state.name === name);
const show = async (page, { path, query, hash, link, ready }) => {
  await go(page, query, link === undefined ? hash : `#${link}`, path);
  await settled(page);
  await ready?.(page);
  if (await page.getByRole("log").count()) await steady(page);
  await page.waitForTimeout(150);
};

async function pictures() {
  const least = { dark: Infinity, blue: Infinity, light: Infinity };
  // The design draws a phone and a desktop: between them the layout changes, and the colours do not.
  const drawn = ({ width, theme, state }) => width >= (state.from ?? 0) && (state.day === undefined || width === 390 || width === 1440 || theme === "dark");
  const jobs = WIDTHS.flatMap(([width, height]) => THEMES.flatMap((theme) => states.map((state) => ({ width, height, theme, state })))).filter(drawn);
  const take = async (label, { width, height, theme, state }) => {
    const page = await newPage(width, height, { theme, day: state.day });
    await show(page, state);
    await shot(page, `${state.name}-${width}-${theme}`);
    const whole = state.below ? [NOT_AT_END] : [];
    add(`${label}: nothing is cut`, await cut(page, whole), whole);
    const contrast = await faint(page, TEXT_CONTRAST);
    least[theme] = Math.min(least[theme], contrast.least);
    add(`${label}: no faint text`, contrast.bad, []);
    await page.context().close();
  };
  await all(jobs, async (job) => {
    const label = `${job.state.name} at ${job.width} in ${job.theme}`;
    await take(label, job).catch((error) => add(`${label} is reached`, error.message, null));
  });
  for (const theme of THEMES) console.log(`     the least contrast of text in ${theme}: ${least[theme].toFixed(2)}`);
}

/** The pages of making and editing a bot, each with what fills it most. */
const MAKING = ["design-b-inicio", "design-b-rosto", "design-g-existe", "design-g-regra", "design-g-longo", "design-r-abre", "design-rosto", "design-pasta-nova", "design-av-varios", "design-av-nao", "design-mais", "design-editar-pasta-confirma", "design-editar-trabalhando", "design-remover-confirma", "design-pausado-conversa", "design-fila-cheia", "design-removido-conversa", "design-sem-pasta-conversa"];
/** Those of a channel. */
const CHANNEL = ["design-canal-nome", "design-canal-comprido", "design-canal-apagar-confirma", "design-canal-mudou", "design-canal-recusado", "design-canal-criado"];

/** One page per state, through every width: what a window that is resized, or a device that opens, does. */
async function widths() {
  const chosen = states.filter(({ name }) => ["home-open", "question", "question-gone", "two-questions", "approval", "questions", "channel", "formatted", "full", "design-sem-link", "design-usado", "design-aberto", "design-quem-remover", "design-depois-segue", "design-link", "design-aviso-varios", "design-ajustes", "design-tema-auto", ...MAKING, ...CHANNEL, ...FULLEST].includes(name));
  await all(chosen, async (state) => {
    const page = await newPage(1920, 900, { theme: "light", day: state.day });
    await show(page, state);
    for (const width of EVERY_WIDTH) {
      await page.setViewportSize({ width, height: 844 });
      await page.waitForTimeout(80);
      add(`${state.name} at ${width}: nothing is cut`, await cut(page), []);
    }
    await page.context().close();
  });
}

async function measures() {
  const phone = await newPage(390, 844);
  await show(phone, states[0]);
  near("row height", (await box(phone, ".row")).height, size.row);
  near("list side margin", (await box(phone, ".rows")).x, size.sheetMargin);
  near("a bot in a row", (await box(phone, ".row .avatar")).width, size.rowBot);
  await show(phone, stateOf("question"));
  add(
    "the monospace font of the design, bundled and loaded",
    await phone.evaluate(() => [...new Set([...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family))].includes("Geist Mono Variable")),
    true,
  );
  near("the least height of an answer", (await box(phone, ".answer")).height, size.answer);
  near("the field", (await box(phone, ".composer")).height, size.field);
  await phone.context().close();

  const halves = await newPage(720, 844);
  await show(halves, stateOf("full"));
  const [list, side] = [await box(halves, ".home"), await box(halves, ".side")];
  near("the halves are equal", list.width, side.width);
  add(
    "nothing crosses the middle",
    await halves.evaluate(() => [...document.querySelectorAll("body *")].filter((el) => { const r = el.getBoundingClientRect(); return r.left < 359 && r.right > 361 && getComputedStyle(el).backgroundColor !== "rgba(0, 0, 0, 0)" && el.checkVisibility(); }).map((el) => el.className)),
    [],
  );
  await halves.context().close();

  const desk = await newPage(1440, 900);
  await show(desk, stateOf("question"));
  near("the list column", (await box(desk, ".home")).width, size.list);
  await show(desk, stateOf("design-canal-apagar-confirma"));
  const [cancel, scrolls] = [await box(desk, ".channel-actions .take-back"), await box(desk, ".page-scroll")];
  add("the button that takes back the question of a channel is in view", cancel.y + cancel.height <= scrolls.y + scrolls.height, true);
  await show(desk, stateOf("question"));
  near("the third column", (await box(desk, ".panel")).width, size.panel);
  near("the letter's width", (await box(desk, ".letter")).width, size.letterMax);
  await desk.context().close();
}

/** Where the keyboard goes from, and some of what it must reach. Of a group of choices it reaches the chosen one. */
const walks = [
  { name: "approval", ready: readWhole, reaches: ["Aprovar", "Negar", "Cancelar a tarefa", "fb-text-body"] },
  {
    name: "design-aberto",
    reaches: ["Aparelhos", "Adicionar aparelho", "Usados há pouco", "Remover"],
  },
  { name: "design-tema-auto", reaches: (theme) => ["Aparelhos", "Aparência", "radio device", theme === "blue" ? "radio blue" : "radio dark"] },
  { name: "design-link", reaches: ["Voltar aos aparelhos", "Copiar", "Cancelar o link"] },
  { name: "design-entrar", reaches: ["Nome deste aparelho", "Entrar"] },
  { name: "design-b-rosto", reaches: ["Voltar", "Sortear", "Olhos e temperamento", "Continuar"] },
  { name: "design-r-abre", reaches: ["Voltar", "Mudar o rosto", "Sortear", "FoldBots", "Como trabalha", "Criar bot"] },
  { name: "design-rosto", reaches: ["Voltar", "Sortear", "Pronto"] },
  { name: "design-pasta-dentro", reaches: ["Voltar", "text-line", "cartazes", "Criar uma pasta aqui"] },
  { name: "design-canal-nome", reaches: ["Voltar", "text-line", "Acessibilidade, Oto", "Triagem, Coral", "Criar canal"] },
  { name: "design-canal-mudou", reaches: ["Voltar", "Descartar", "Salvar", "text-line", "Triagem, Coral", "Apagar o canal"] },
  { name: "design-av-nao", reaches: ["Voltar", "Remover o aparelho", "Ler o que foi pedido", "Já resolvi, tirar o aviso"] },
  { name: "design-editar-pasta", reaches: ["Voltar", "Mudar o rosto", "Pasta no computador", "Escolher outra", "Manter a pasta de antes", "Descartar", "Salvar"] },
  { name: "design-remover-bot", ask: /^Remover .?Vega/, reaches: ["Voltar", "Confirmar: remover", "Cancelar"] },
  { name: "design-pausado-conversa", reaches: ["Editar", "Retomar"] },
  { name: "update-oferta-confirma", reaches: ["Atualização", "Confirmar: atualizar", "Cancelar"] },
  { name: "update-pronto-texto", reaches: ["Copiar o texto", "Recarregar", "Enviar mensagem"] },
];

/** Every step of the keyboard shows where it is, in each theme. */
async function keyboard() {
  await all(walks.flatMap((walk) => THEMES.map((theme) => ({ ...walk, theme }))), async ({ name, ready, reaches, theme, ask }) => {
    const state = stateOf(name);
    const page = await newPage(1440, 900, { theme, day: state.day });
    await show(page, state);
    await ready?.(page);
    await page.locator("h1").first().focus();
    const steps = [];
    const unseen = [];
    let around = false;
    for (let i = 0; i < 60; i++) {
      await page.keyboard.press("Tab");
      // Scrolling to another field withdraws a pending removal. Ask when Tab reaches the button.
      if (ask && await page.getByRole("button", { name: ask }).and(page.locator(":focus")).count()) {
        await page.keyboard.press("Enter");
        await page.getByRole("button", { name: "Confirmar: remover" }).waitFor();
      }
      const step = await page.evaluate((least) => {
        const el = document.activeElement;
        if (el === null || el === document.body) return null;
        const drawn = el.matches("[type=radio], [type=checkbox]") ? el.closest(".theme-card, .night-dark, .pick, .face-option, .paint-option, .member") : el.closest(".composer, .search-field, .prefixed") ?? el;
        const canvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
        const lum = (data) =>
          [...data]
            .slice(0, 3)
            .map((v) => v / 255)
            .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
            .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
        const lightOf = (layers) => {
          canvas.clearRect(0, 0, 1, 1);
          for (const color of layers) {
            canvas.fillStyle = color;
            canvas.fillRect(0, 0, 1, 1);
          }
          return lum(canvas.getImageData(0, 0, 1, 1).data);
        };
        const { outlineStyle, outlineWidth, outlineColor, outlineOffset, boxShadow } = getComputedStyle(drawn);
        // The field draws its focus as a line inside its edge. An outline outside a control is seen on what is around it.
        const line = drawn.matches(".composer, .search-field, .name-field, .text-line, .prefixed") ? (/rgba?\([^)]*\)/.exec(boxShadow)?.[0] ?? "transparent") : outlineStyle === "solid" && parseFloat(outlineWidth) >= 2 ? outlineColor : "transparent";
        const layers = [];
        for (let at = parseFloat(outlineOffset) > 0 ? drawn.parentElement : drawn; at; at = at.parentElement) {
          const bg = getComputedStyle(at).backgroundColor;
          if (bg === "rgba(0, 0, 0, 0)" || bg === "transparent") continue;
          layers.unshift(bg);
          canvas.clearRect(0, 0, 1, 1);
          canvas.fillStyle = bg;
          canvas.fillRect(0, 0, 1, 1);
          if (canvas.getImageData(0, 0, 1, 1).data[3] === 255) break;
        }
        if (layers.length === 0) layers.push(getComputedStyle(document.body).backgroundColor);
        const [a, b] = [lightOf([...layers, line]), lightOf(layers)];
        const contrast = line === "transparent" ? 1 : (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
        const name = (el.getAttribute("aria-label") ?? el.textContent.trim()).slice(0, 40) || (el.type === "radio" ? `radio ${el.value}` : el.className);
        return { name, seen: contrast >= least, how: contrast.toFixed(2) };
      }, SHAPE_CONTRAST);
      // Past the last control the keyboard is out of the page, and comes back in at the first.
      if (step === null) {
        if (around) break;
        around = true;
        continue;
      }
      steps.push(step.name);
      if (!step.seen) unseen.push(`${step.name}: ${step.how}`);
    }
    add(`keyboard at ${name} in ${theme}: every step has a visible focus`, unseen, []);
    add(`keyboard at ${name} in ${theme}: it reaches what the page is for`, (typeof reaches === "function" ? reaches(theme) : reaches).filter((what) => !steps.some((step) => step.startsWith(what))), []);
    if (theme === "light") await shot(page, `keyboard-${name}-1440-light`);
    await page.context().close();
  });
}

/** The device turns dark or light with a conversation open, and the owner chooses the other dark, and then a theme that stays. */
async function themes() {
  const page = await newPage(1440, 900, { theme: "light", reducedMotion: "reduce" });
  await show(page, stateOf("question"));
  const now = () => page.evaluate(() => `${getComputedStyle(document.documentElement).colorScheme}, ${document.querySelector("meta[name=color-scheme]").content}, ${getComputedStyle(document.querySelector(".home")).backgroundColor}`);
  await page.getByRole("textbox", { name: /^Responder/ }).fill("A curta");
  const reads = async (scheme) => (await page.waitForFunction((only) => document.querySelector("meta[name=color-scheme]").content === only, `only ${scheme}`), now());
  const light = await reads("light");
  await page.emulateMedia({ colorScheme: "dark" });
  const dark = await reads("dark");
  add("the conversation stays open through it, with its text", [await page.locator(".conversation-header h1").textContent(), await page.getByRole("textbox", { name: /^Responder/ }).inputValue()], ["Traduções Jade", "A curta"]);
  await page.getByRole("button", { name: "Lugares" }).click();
  await page.getByRole("button", { name: "Ajustes" }).click();
  await page.getByRole("button", { name: /^Aparência/ }).click();
  await page.getByRole("radiogroup", { name: "Quando ele estiver escuro, usar" }).getByRole("radio", { name: "Azul" }).check();
  const blue = await now();
  await page.reload();
  await settled(page);
  add("the choice of dark is remembered", await now(), blue);
  await page.emulateMedia({ colorScheme: "light" });
  add("a theme for the device, and the two darks differ", [light, dark, blue].map((said) => said.split(", ").slice(0, 2).join(", ")), ["light only, only light", "dark only, only dark", "dark only, only dark"]);
  add("three grounds", new Set([light, dark, blue]).size, 3);
  await reads("light");
  await page.getByRole("radio", { name: "Azul" }).last().check();
  add("a theme that is fixed goes against the device", await now(), blue);
  await page.reload();
  await settled(page);
  add("and is remembered", await now(), blue);
  await page.context().close();
}

/** A theme that is fixed is there from the first paint, before the app is. */
async function firstPaints() {
  const seen = await Promise.all(
    AGAINST.map(async ([theme, device]) => {
      const page = await newPage(390, 844);
      await show(page, states[0]);
      const { isAlone, first, then } = await firstPaint(page, theme, device);
      add(`the first paint, with ${theme} fixed on a ${device} device, comes before the app and is as it stays`, [isAlone, first], [true, then]);
      await page.context().close();
      return first;
    }),
  );
  add("the first paints are of three themes", new Set(seen).size, 3);
}

/** On a phone, what the service says of a channel comes into view, wherever in the page the owner was. */
async function refusedChannel() {
  const page = await newPage(390, 844);
  await show(page, stateOf("design-canal"));
  await page.evaluate(() => globalThis.mock.service.refuseNext("notFound", "makeChannel"));
  await page.getByRole("textbox", { name: /^Nome/ }).fill("abertura");
  for (const nth of [-1, -2]) await page.locator(".member").nth(nth).click();
  const isAway = await page.locator(".page-scroll").evaluate((el) => el.scrollTop > 200);
  await page.getByRole("button", { name: "Criar canal" }).click();
  const why = page.getByRole("alert").filter({ hasText: "Um destes bots não está mais aqui." });
  await why.waitFor();
  add("a refusal of a channel comes into view on a phone, from the end of the bots", [isAway, await why.evaluate((el) => { const [r, view] = [el.getBoundingClientRect(), el.closest(".page-scroll").getBoundingClientRect()]; return r.top >= view.top && r.bottom <= view.bottom && el.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)); })], [true, true]);
  await shot(page, "channel-refused-from-the-end-390");
  await page.context().close();
}

/** A picture once two in a row are the same. */
async function atRest(page) {
  for (let last = await page.screenshot({ caret: "hide" }), tries = 0; ; tries++) {
    await page.waitForTimeout(200);
    const next = await page.screenshot({ caret: "hide" });
    if (next.equals(last) || tries === 20) return next;
    last = next;
  }
}

/** How many pixels of two pictures differ by more than the noise of an edge. */
const differs = (page, a, b) =>
  page.evaluate(async (pictures) => {
    const [x, y] = await Promise.all(
      pictures.map(async (data) => {
        const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
        const canvas = new OffscreenCanvas(image.width, image.height).getContext("2d");
        canvas.drawImage(image, 0, 0);
        return canvas.getImageData(0, 0, image.width, image.height).data;
      }),
    );
    let count = 0;
    for (let i = 0; i < x.length; i += 4) if ([0, 1, 2].some((c) => Math.abs(x[i + c] - y[i + c]) > 16)) count++;
    return count;
  }, [a.toString("base64"), b.toString("base64")]);

/** A browser that darkens light pages by itself leaves this one alone, in the light theme too. */
async function forcedDark() {
  const forcing = await chromium.launch({ executablePath, headless: true, args: ["--enable-features=WebContentsForceDark"] });
  try {
    const judge = await newPage(100, 100);
    const taken = async (from, name) => {
      const page = await newPage(1440, 900, { theme: "light", from, reducedMotion: "reduce" });
      await page.clock.setFixedTime(new Date("2026-12-22T15:00:00Z")); // both pictures say the same times
      if (name === null) await page.goto("data:text/html,<body style='background:white'>Text");
      else await show(page, stateOf(name));
      const picture = await atRest(page);
      if (from === forcing && name !== null) writeFileSync(join(out, `forced-dark-${name}-1440-light.png`), picture);
      await page.context().close();
      return picture;
    };
    const compare = async (name) => differs(judge, await taken(browser, name), await taken(forcing, name));
    add("forced dark: it does darken a page that says nothing", (await compare(null)) > 1_000_000, true);
    for (const name of ["home", "question", "channel"]) add(`forced dark: the light ${name} is the same picture`, (await compare(name)) < 100, true); // of 1,296,000 pixels
    await judge.context().close();
  } finally {
    await forcing.close();
  }
}

/** Every kind of request, on a phone and a desktop, and what an answer can go through. */
async function requests() {
  const kinds = [
    ["bento", "command", "Aprovar"],
    ["pipa", "change-files", "Aprovar"],
    ["vega", "read-files", "Aprovar"],
    ["iris", "app-permission", "Aprovar"],
    ["musgo", "app-access", "Aprovar"],
    ["coral", "questions", "Enviar resposta"],
    ["tome", "unknown-kind", "Negar"],
  ];
  await all(kinds.flatMap((kind) => [[390, 844], [1440, 900]].map((window) => [kind, window])), async ([[bot, kind, name], [width, height]]) => {
    const page = await newPage(width, height);
    await go(page, "scenario=requests", channel(`bot-${bot}`));
    await answer(page, name).waitFor();
    await page.waitForTimeout(150);
    await shot(page, `request-${kind}-${width}`);
    add(`${kind} at ${width}: nothing is cut`, await cut(page), []);
    add(`${kind} at ${width}: every answer is in view`, await page.locator(".letter > .answers button").evaluateAll((every) => every.length > 0 && every.every((b) => { const r = b.getBoundingClientRect(); return b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)); })), true);
    if (kind === "unknown-kind") {
      add(`${kind} at ${width}: it offers no approval`, await page.locator(".letter .answers button").allTextContents(), ["Negar", "Negar com um recado", "Cancelar a tarefa"]);
      await press(page, answer(page, "Negar com um recado"));
      await page.getByRole("textbox", { name: /^Recado para/ }).fill("Me explica antes o que isso faz.");
      await shot(page, `request-note-${width}`);
      add(`a note at ${width}: nothing is cut`, await cut(page), []);
    }
    if (kind === "questions") {
      await readWhole(page);
      await press(page, answer(page, name));
      await page.getByText("Falta responder esta pergunta.").waitFor();
      await shot(page, `request-question-missing-${width}`);
    }
    await page.context().close();
  });

  const refused = await newPage(390, 844);
  await go(refused, "scenario=away&refuse=notShown", channel("bot-bento"));
  await readWhole(refused);
  await press(refused, answer(refused, "Aprovar"));
  await refused.getByRole("log").getByText(/^Sua resposta não foi aceita/).waitFor();
  await shot(refused, "request-refused-answer-390");
  await refused.context().close();

  const answered = await newPage(390, 844);
  await go(answered, "scenario=away", channel("bot-bento"));
  await readWhole(answered);
  await press(answered, answer(answered, "Aprovar"));
  await answered.locator(".request-ended").waitFor();
  add("after answering, the focus is on the line that says so", await answered.evaluate(() => document.activeElement?.classList.contains("request-ended")), true);
  await answered.getByRole("log").getByText("Obrigado. Enviei a correção e abri o PR. Estou de olho no CI.").waitFor();
  await shot(answered, "request-answered-390");
  await answered.context().close();
}

/** Text bots choose: an unbroken run, a very long request, an override. */
async function hostile() {
  const page = await newPage(390, 844);
  await go(page, "scenario=hostile");
  await settled(page);
  await shot(page, "hostile-home-390");
  add("hostile home: nothing is cut", await cut(page), []);
  add("a name with invisible and control characters shows cleaned", await page.locator(".row-name").first().textContent(), "Be nto");
  await go(page, "scenario=hostile", channel("bot-bento"));
  await answer(page, "Aprovar").waitFor();
  await page.waitForTimeout(200);
  await shot(page, "hostile-letter-390");
  add("hostile letter: nothing is cut", await cut(page), []);
  const override = page.getByRole("log").locator(".message-text", { hasText: "odasivA" });
  add("an override stays inside its message", await override.evaluate((el) => `${el.dir} ${getComputedStyle(el).unicodeBidi}`), "auto isolate");
  add("an unbroken request wraps, with no sideways scroll", await page.locator(".request-detail").evaluate((el) => el.scrollWidth <= el.clientWidth), true);

  // Follow the stream only from the end: scrolled up, the owner stays where they are.
  await readWhole(page);
  await press(page, answer(page, "Aprovar"));
  await page.locator(".request-ended").waitFor();
  await page.setViewportSize({ width: 390, height: 480 });
  await page.getByRole("log").evaluate((log) => (log.scrollTop = 0));
  await page.getByRole("log").getByText("Obrigado. Enviei a correção e abri o PR. Estou de olho no CI.").waitFor({ state: "attached" });
  add("scrolled up, a streamed reply leaves the owner where they are", await page.getByRole("log").evaluate((log) => log.scrollTop), 0);
  await page.getByRole("textbox").fill("Pode seguir.");
  await page.keyboard.press("Enter");
  await page.getByRole("log").getByText("Certo. Assim que você responder ao pedido eu sigo com o envio.").waitFor();
  await page.waitForTimeout(100);
  add("at the end, the log follows the stream", await page.getByRole("log").evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight <= 32), true);
  add(
    "a finished reply is read out once",
    await page.waitForFunction(() => document.querySelector("p[aria-live=polite]")?.textContent.startsWith("Be nto: Certo."), null, { timeout: 4000 }).then(() => true, () => false),
    true,
  );
  await page.setViewportSize({ width: 390, height: 844 });
  await go(page, "scenario=hostile", channel("bot-coral"));
  await answer(page, "Aprovar").waitFor();
  await page.waitForTimeout(200);
  await shot(page, "hostile-long-390");
  const detail = page.locator(".request-detail");
  add("a very long request scrolls in its own region", await detail.evaluate((el) => `${el.scrollHeight > el.clientHeight} ${getComputedStyle(el).overflowY}`), "true auto");
  add("a very long request: nothing is cut", await cut(page), []);
  await detail.focus();
  await page.keyboard.press("End");
  add("the keyboard reaches the end of the request", await page.waitForFunction(() => { const el = document.querySelector(".request-detail"); return Math.abs(el.scrollHeight - el.clientHeight - el.scrollTop) <= 1; }, null, { timeout: 2000 }).then(() => true, () => false), true);
  await page.context().close();
}

/** 200% zoom, which is half the CSS pixels, and a reader whose default font is 32 px. */
async function enlarged() {
  const places = [
    { name: "home", query: "scenario=hostile" },
    { name: "letter", query: "scenario=hostile", hash: channel("bot-bento") },
    { name: "question", query: "scenario=busy", hash: channel("bot-jade") },
    { name: "channel", query: "scenario=busy", hash: channel("release") },
    { name: "formatted", query: "scenario=busy", hash: channel("bot-kiko") },
    ...["design-b-inicio", "design-b-rosto", "design-g-existe", "design-g-regra", "design-g-longo", "design-r-abre", "design-rosto", "design-pasta-nova", "design-av-conversa", "design-av-nao", "design-editar-pasta-confirma", "design-editar-longo", "design-remover-confirma", "design-atalho", "design-fila-cheia", "design-sem-pasta-conversa", ...FULLEST].map(stateOf),
  ];
  await all(places, async (state) => {
    const { name, day } = state;
    const zoom = await newPage(195, 422, { deviceScaleFactor: 2, day });
    await show(zoom, state);
    await shot(zoom, `zoom-${name}`);
    add(`${name} at 200% zoom: nothing is cut`, await cut(zoom), []);
    await zoom.context().close();

    const large = await newPage(390, 844, { day });
    const cdp = await large.context().newCDPSession(large);
    await cdp.send("Page.setFontSizes", { fontSizes: { standard: 32, fixed: 32 } });
    await show(large, state);
    await shot(large, `large-font-${name}`);
    add(`${name} in a large font: nothing is cut`, await cut(large), []);
    if (name === "home") add("a row grows with its text", (await box(large, ".row")).height > size.row, true);
    await large.context().close();
  });
}

async function stillness() {
  const page = await newPage(390, 844, { reducedMotion: "reduce" });
  await show(page, states[0]);
  const moving = await page.evaluate(() => document.getAnimations().length);
  const before = await page.screenshot();
  await page.waitForTimeout(1200);
  add("reduced motion: no animation, and the home is the same a second later", [moving, before.equals(await page.screenshot())], [0, true]);
  await page.context().close();
}

/** A browser with a profile that is kept while it runs, as a person's is: not a private window. */
const keptProfile = (options) => chromium.launchPersistentContext("", { executablePath, headless: true, locale: "pt-BR", ...options });

/** Runs a part of the check. One that breaks is a difference, and stops no other. */
const run = async (name, part) => {
  const from = Date.now();
  await part().catch((error) => add(`${name} runs to its end`, error.message, null));
  console.log(`     ${name}: ${((Date.now() - from) / 1000).toFixed(1)} s`);
};
try {
  await run("pictures", pictures);
  await Promise.all(Object.entries({ widths, measures, keyboard, themes, firstPaints, refusedChannel, forcedDark, requests, hostile, enlarged, stillness }).map(([name, part]) => run(name, part)));
  // Last, and alone: it opens several windows at once.
  await run("two taps", async () => checks.push(...(await wrongTaps(newPage, base))));
  await run("whole updates", async () => checks.push(...(await wholeUpdates(newPage, base))));
  await run("formatted text", async () => checks.push(...(await formatted(newPage, base, keptProfile, out))));
  await run("stray taps", async () => checks.push(...(await strayTaps(newPage, base))));
  await run("confirmed", async () => checks.push(...(await confirms(newPage, base))));
  await run("moving letters", async () => checks.push(...(await movingLetters(newPage, base))));
  await run("approval lock", async () => checks.push(...(await approvalLock(newPage, base))));
} finally {
  await browser.close();
  process.kill(-server.pid, "SIGTERM");
}

writeFileSync(join(out, "measures.json"), JSON.stringify(checks, null, 2));
const wrong = checks.filter((c) => !(c.ok ?? JSON.stringify(c.actual) === JSON.stringify(c.expected)));
for (const c of wrong) console.log(`DIFF ${c.label}: ${JSON.stringify(c.actual)} (expected ${JSON.stringify(c.expected)})`);
console.log(`${checks.length - wrong.length}/${checks.length} checks ok`);
process.exitCode = wrong.length === 0 ? 0 : 1;
