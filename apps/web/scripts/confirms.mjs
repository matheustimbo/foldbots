// What cannot be taken back is done by its second press, in a real browser, wherever that browser puts the focus and
// however little room there is. Safari gives a button that is pressed no focus: it goes to what is around the button and
// takes focus, or nowhere. No browser on this machine does that, so a script does it here. And what a control asks must
// fit from the start: one that grows as it asks moves, and then asks for ever.
import { steady } from "./moving.mjs";

const AT_ONCE = 12;
const DEVICES = [
  ["390 x 844, a mouse", [390, 844]],
  ["390 x 844, a finger", [390, 844], { hasTouch: true }],
  ["1440 x 900, a mouse", [1440, 900]],
];
const WIDTHS = [195, 200, 215, 280, 320, 360, 390, 720, 1440];
const FONTS = [16, 18, 20, 22, 24];

/** Runs in the page, before it. What WebKit does as a pointer goes down on a button, unless the page prevents it. */
function safariFocus() {
  window.addEventListener("mousedown", (e) => {
    const button = e.target instanceof Element ? e.target.closest("button:not([tabindex])") : null;
    if (button === null || e.defaultPrevented) return;
    e.preventDefault(); // this browser would give it the focus
    const around = button.parentElement.closest("[tabindex], a[href]");
    if (around === null) document.activeElement?.blur();
    else around.focus({ preventScroll: true });
  });
}

const BENTO = "#/c/channel-bot-bento";
const answers = (page) => page.evaluate(() => window.mock.service.received("answerBotRequest").map((c) => c.reply.answer).join());
/** The field loses the focus, as when a phone's keyboard is closed. */
const leave = (page) => page.evaluate(() => document.activeElement.blur());
const write = (page, text) => page.getByRole("textbox", { name: "Mensagem para Bento" }).fill(text);

const note = async (page) => {
  const open = page.getByRole("button", { name: "Negar com um recado" });
  await open.waitFor();
  await steady(page);
  await open.click();
  await page.getByRole("textbox", { name: /^Recado para/ }).fill("Espere o CI");
};
const noted = {
  says: "Negar e enviar o recado",
  at: `scenario=away${BENTO}`,
  done: (page) => page.evaluate(() => window.mock.service.received("answerBotRequest").map((c) => `${c.reply.answer} ${c.reply.note ?? ""}`).join()),
  is: "denyWithNote Espere o CI",
};
/** Each act: what the control says, where it is, what brings it there, what was done, and what that is once it is done. */
const ACTS = [
  { says: "Negar", at: `scenario=away${BENTO}`, done: answers, is: "deny" },
  { says: "Cancelar a tarefa", at: `scenario=away${BENTO}`, done: answers, is: "cancelTask" },
  { says: "Dispensar a pergunta", at: "scenario=busy#/c/channel-bot-jade", done: answers, is: "dismiss" },
  { ...noted, reach: async (page) => { await note(page); await leave(page); } },
  // The field keeps the focus and its text: a phone's keyboard that closes would move everything.
  { ...noted, how: ", from its field", reach: note, keeps: (page) => page.evaluate(() => document.activeElement.value), kept: "Espere o CI" },
  {
    says: "Descartar",
    at: `scenario=away&refuse=invalid${BENTO}`,
    reach: async (page) => {
      await write(page, "Uma mensagem recusada");
      await page.keyboard.press("Enter");
      await leave(page);
    },
    done: async (page) => ((await page.getByRole("log").getByText("Uma mensagem recusada").count()) === 0 ? "gone" : ""),
    is: "gone",
  },
  { says: "Dispensar o aviso", at: "scenario=away", done: (page) => page.evaluate(() => window.mock.service.received("dismissAway").map((c) => c.type).join()), is: "dismissAway" },
  {
    says: "Recarregar",
    at: `scenario=away${BENTO}`,
    reach: async (page) => {
      await write(page, "Ainda não enviei");
      await leave(page);
      await page.evaluate(() => {
        window.before = true;
        window.mock.service.refuseNext("unsupportedVersion", "hello");
        window.mock.service.dropConnections();
      });
    },
    done: (page) => page.evaluate(() => (window.before === undefined ? "a new page" : "")).catch(() => ""),
    is: "a new page",
  },
];

/** What `read` gives once it is `wanted`, or what it still gives after a while. */
async function inTime(read, wanted) {
  let is = await read();
  for (let i = 0; i < 40 && is !== wanted; i++) {
    await new Promise((done) => setTimeout(done, 50));
    is = await read();
  }
  return is;
}
const readyIn = (page, control) => page.waitForFunction((el) => el.dataset.asking === "ready", control, { polling: 50, timeout: 5000 }).then(() => "asks", () => "asks nothing");

async function completes(anyPage, base, [device, [width, height], options], { says, how = "", at, reach, keeps, kept, done, is }) {
  const page = await anyPage(width, height, options);
  try {
    await page.addInitScript(safariFocus);
    await page.goto(`${base}?${at}`);
    await page.locator("h1").first().waitFor();
    await reach?.(page);
    const found = page.getByRole("button", { name: says, exact: true });
    await found.waitFor();
    if (at.includes("#")) await steady(page);
    await found.scrollIntoViewIfNeeded();
    const control = await found.elementHandle();
    const press = () => (options?.hasTouch ? control.tap() : control.click());
    const was = await done(page);
    await press();
    const first = [await readyIn(page, control), await done(page), await keeps?.(page)];
    await press();
    return { label: `with Safari's focus, ${device}: "${says}"${how} is done at the second press, and not before`, actual: [...first, await inTime(() => done(page), is)], expected: ["asks", was, kept, is] };
  } finally {
    await page.context().close();
  }
}

/** A default font of that size, as the owner sets it in the browser. */
async function reader(page, font) {
  if (font === 16) return;
  const chromium = await page.context().newCDPSession(page).catch(() => null); // no other browser has one
  if (chromium) await chromium.send("Page.setFontSizes", { fontSizes: { standard: font, fixed: font } });
  else await page.addInitScript((px) => document.addEventListener("DOMContentLoaded", () => (document.documentElement.style.fontSize = `${px}px`)), font);
}

/** The shortest notice of what happened while the owner was away: what it asks is longer than what it says. */
async function brief(anyPage, base, width, font, by) {
  const page = await anyPage(width, 568);
  try {
    await reader(page, font);
    await page.goto(`${base}?scenario=away&brief`);
    const found = page.getByRole("button", { name: "Dispensar o aviso", exact: true });
    await found.waitFor();
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(150);
    const control = await found.elementHandle();
    const press = () => (by === "the keyboard" ? control.press("Enter") : control.click());
    const places = () => page.evaluate(() => [".away", ".away button", ".home .row"].map((at) => { const { top, bottom } = document.querySelector(at).getBoundingClientRect(); return `${top.toFixed(1)} to ${bottom.toFixed(1)}`; }).join(", "));
    const before = await places();
    await press();
    const asks = await readyIn(page, control);
    const during = await places();
    await press();
    const sent = await inTime(() => page.evaluate(() => window.mock.service.received("dismissAway").length), 1);
    return { label: `${width} px, a font of ${font} px, by ${by}: the shortest notice asks where it is, and goes`, actual: [asks, during, sent], expected: ["asks", before, 1] };
  } finally {
    await page.context().close();
  }
}

/** `anyPage(width, height, options)` opens a page of its own context. Returns checks for the report. */
export async function confirms(anyPage, base) {
  const jobs = [
    ...DEVICES.flatMap((device) => ACTS.map((act) => [`${device[0]}: "${act.says}"`, () => completes(anyPage, base, device, act)])),
    ...WIDTHS.flatMap((width) => FONTS.map((font) => [`the shortest notice, ${width} px, ${font} px`, () => brief(anyPage, base, width, font, "a pointer")])),
    ["the shortest notice, 280 px, the keyboard", () => brief(anyPage, base, 280, 16, "the keyboard")],
  ];
  const checks = [];
  const work = async () => {
    for (let job = jobs.shift(); job !== undefined; job = jobs.shift()) {
      const [label, run] = job;
      checks.push(await run().catch((error) => ({ label: `${label} runs to its end`, actual: error.message.slice(0, 200), expected: null })));
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  return checks.sort((a, b) => a.label.localeCompare(b.label));
}
