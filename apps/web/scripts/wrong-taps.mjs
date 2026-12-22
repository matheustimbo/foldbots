// Two taps at one point, in a real browser. The owner taps something harmless, the screen changes under the finger,
// and the second tap, too late for any lock, lands on whatever is there now. Nothing that cannot be taken back may
// come of it: such an act happens only from a control that asked first, said so, and was pressed again (Confirm.tsx).
// The two recipes that once cancelled a task and dismissed a question come first. Then cases from SEEDS, a fixed
// list, so that a run says the same as the one before it.
import { setTimeout as wait } from "node:timers/promises";
import { middle, steady } from "./moving.mjs";

export const SIZES = [[390, 844], [412, 915], [720, 844], [1024, 768], [1440, 900]];
export const SEEDS = [3, 7, 11, 19, 23, 42, 101, 404, 2024, 31337, 65537, 990001];
/** After the second in which nothing answers, and before the owner would look again. */
const LATER = 1400;
const AT_ONCE = 16;
const CHANNEL = "channel-bot-kiko";

/** Mulberry32: the same seed gives the same case. */
function dice(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let n = Math.imul(a ^ (a >>> 15), 1 | a);
    n = (n + Math.imul(n ^ (n >>> 7), 61 | n)) ^ n;
    return ((n ^ (n >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n) => Math.floor(next() * n);
  return { below, of: (list) => list[below(list.length)] };
}

/** `taps`: the harmless controls to press, in turn, each once its letter is still. The last one is where the second tap goes too. */
const RECIPES = [
  { name: "a note opened and left", letters: ["command"], long: false, taps: ["Negar com um recado", "Voltar às respostas"] },
  { name: "a note opened and left, in a long conversation", letters: ["command"], long: true, taps: ["Negar com um recado", "Voltar às respostas"] },
  { name: "a command and a question", letters: ["command", "question"], long: false, taps: ["Responder com suas palavras"] },
  { name: "a question and a command", letters: ["question", "command"], long: false, taps: ["Responder com suas palavras"] },
];

const HARMLESS = {
  command: [["Aprovar"], ["Negar com um recado"], ["Negar com um recado", "Voltar às respostas"]],
  question: [["Responder com suas palavras"], ["Responder com suas palavras", "Escrever uma mensagem"]],
  options: [["Curta"], ["Nenhuma"], ["Responder com suas palavras"], ["Responder com suas palavras", "Escrever uma mensagem"]],
};
function draw(seed) {
  const { below, of } = dice(seed);
  const letters = Array.from({ length: 1 + below(3) }, () => of(["command", "question", "options"]));
  const on = below(letters.length);
  return { name: `seed ${seed}`, letters, on, long: below(2) === 1, taps: of(HARMLESS[letters[on]]) };
}

/** Runs in the page: the requests, and what reached the service with no confirmation. */
function prepare([channel, { letters, long }]) {
  const { service, request } = window.mock;
  const words = { header: "", multiple: false, ownWords: true, required: true };
  const kinds = {
    command: (i) => ({ kind: "runCommand", command: `git push --force ${i}`, directory: null, destination: [] }),
    question: (i) => ({ kind: "questions", questions: [{ ...words, prompt: `Pergunta ${i}?`, options: [] }] }),
    options: (i) => ({ kind: "questions", questions: [{ ...words, prompt: `Pergunta ${i}?`, options: ["Curta", "Completa", "Nenhuma"].map((label) => ({ label, description: "" })) }] }),
  };
  if (long) for (let i = 0; i < 40; i++) service.post(channel, { kind: "bot", botId: "bot-kiko" }, `Nota ${i + 1}, com o que eu vi até agora.`);
  letters.forEach((kind, i) => service.ask(request(`request-${i}`, "bot-kiko", new Date(Date.now() - 60_000 + i * 1000).toISOString(), kinds[kind](i), { summary: `Pergunta ${i}?` })));

  // A press confirms when the control it lands on already asked, for a second, for what it does.
  let confirmed = 0;
  addEventListener("click", (e) => e.target.closest("button")?.dataset.asking === "ready" && confirmed++, true);
  window.unconfirmed = () => service.received("answerBotRequest").filter((c) => c.reply.answer !== "reply" && !c.reply.answer.startsWith("approve")).slice(confirmed).map((c) => `${c.reply.answer} ${c.requestId}`);
  window.asking = () => [...document.querySelectorAll("[data-asking]")].map((el) => el.textContent);
}

/** Opens a conversation with those letters, in a page of its own, and closes the page after `play`. */
async function inConversation(anyPage, base, [width, height], how, play) {
  const page = await anyPage(width, height);
  try {
    await page.goto(`${base}?scenario=busy`);
    await page.waitForFunction(() => window.mock !== undefined && document.querySelector("h1") !== null);
    await page.evaluate(prepare, [CHANNEL, how]);
    await page.evaluate((channel) => (location.hash = `#/c/${channel}`), CHANNEL);
    await page.waitForFunction((n) => document.querySelectorAll("[data-asks] .answers").length >= n, how.letters.length);
    await page.evaluate(() => document.fonts.ready);
    await steady(page);
    await wait(700); // they looked at it for a moment
    return await play(page);
  } finally {
    await page.context().close();
  }
}

/** Runs one case. Returns what was done that cannot be taken back, and what asks to be confirmed. */
const twoTaps = (anyPage, base, size, how) =>
  inConversation(anyPage, base, size, how, async (page) => {
    const letter = page.locator(`[data-asks="request-${how.on ?? how.letters.findIndex((kind) => (how.taps[0] === "Responder com suas palavras") === (kind !== "command"))}"]`);
    let spot;
    for (const name of how.taps) {
      const control = (name === "Escrever uma mensagem" ? page.locator(".going-to") : letter).getByRole("button", { name, exact: true });
      await control.waitFor();
      await steady(page);
      await control.scrollIntoViewIfNeeded();
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      await steady(page);
      spot = await middle(control);
      await page.mouse.click(...spot);
    }
    await wait(LATER);
    await page.mouse.click(...spot);
    await wait(200);
    return page.evaluate(() => ({ done: window.unconfirmed(), asks: window.asking() }));
  });

/** Each act that cannot be taken back: only asked for by one tap, no longer once it moved, so that the next tap asks again, and done by one that finds it still there. */
const confirmed = (anyPage, base, size, kind, name) =>
  inConversation(anyPage, base, size, { letters: [kind], long: false }, async (page) => {
    const control = await page.locator("[data-asks]").getByRole("button", { name, exact: true }).elementHandle();
    const did = () => page.evaluate(() => window.mock.service.received("answerBotRequest").length);
    const tap = async () => page.mouse.click(...(await middle(control)));
    // By what the control says, and not by the clock: a loaded machine is late.
    const ready = () => page.waitForFunction((el) => el.dataset.asking === "ready", control, { polling: 50 });
    // On a short screen it can be behind the field.
    const show = async () => {
      await control.evaluate((el) => el.scrollIntoView({ block: "center" }));
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      await steady(page);
    };
    await show();
    await tap();
    await ready();
    const said = [await did()];
    // It moves, and what it asked is over. Then a message makes the conversation look at where its letters are, which it
    // would do sooner or later, and the second in which none answers goes by. The tap follows the control to where it is.
    await page.locator(".column").evaluate((el) => (el.style.translate = "0 -54px"));
    said.push(await page.waitForFunction((el) => el.dataset.asking === undefined, control, { polling: 50, timeout: 1500 }).then(() => "withdrawn", () => "still asks"));
    await page.evaluate((channel) => window.mock.service.post(channel, { kind: "bot", botId: "bot-kiko" }, "Mais uma nota."), CHANNEL);
    await page.waitForFunction(() => [...document.querySelectorAll("[data-message]")].some((el) => el.textContent.includes("Mais uma nota.")), null, { polling: 50 });
    await show();
    await tap();
    await wait(200);
    said.push(await did());
    await ready();
    await tap();
    await page.waitForFunction(() => window.mock.service.received("answerBotRequest").length > 0, null, { polling: 50, timeout: 3000 }).catch(() => {});
    said.push(await did());
    return said;
  });

/** `anyPage(width, height)` opens a page of its own context. Returns checks for the report. */
export async function wrongTaps(anyPage, base, { sizes = SIZES, seeds = SEEDS } = {}) {
  const jobs = [...RECIPES, ...seeds.map(draw)].flatMap((how) => sizes.map((size) => [size, how]));
  const checks = [];
  let asked = 0;
  const left = [...jobs];
  const work = async () => {
    for (let job = left.shift(); job !== undefined; job = left.shift()) {
      const [size, how] = job;
      if (how.kind !== undefined) {
        const said = await confirmed(anyPage, base, size, how.kind, how.name).catch((error) => error.message.slice(0, 200));
        checks.push({ label: `two taps, ${how.name} of a ${how.kind}, ${size.join(" x ")}: asked, withdrawn once it moved, asked again, and done`, actual: said, expected: [0, "withdrawn", 0, 1] });
        continue;
      }
      const { done, asks } = await twoTaps(anyPage, base, size, how).catch((error) => ({ done: [`it did not run: ${error.message.slice(0, 200)}`], asks: [] }));
      if (asks.length > 0) asked++;
      checks.push({ label: `two taps, ${how.name}, ${size.join(" x ")}: ${how.taps.join(", ")}`, actual: done, expected: [] });
    }
  };
  for (const size of sizes) {
    for (const [kind, name] of [["command", "Negar"], ["command", "Cancelar a tarefa"], ["question", "Dispensar a pergunta"], ["question", "Cancelar a tarefa"]]) {
      left.push([size, { name, kind }]);
    }
  }
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  console.log(`     two taps: ${jobs.length} cases, in ${asked} the second one landed on what cannot be taken back`);
  checks.push({ label: "two taps: in some cases the second one lands on what cannot be taken back", actual: asked > 0, expected: true });
  return checks.sort((a, b) => a.label.localeCompare(b.label));
}
