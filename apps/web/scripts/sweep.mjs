// The sweep: whatever changes in a conversation, by a cause this file knows or not, no control acts for another
// target than the one the owner aimed at. Each case brings a conversation to a state, notes where every control
// that acts is, makes something happen, and then presses the key where the focus was, or none, and every place noted. What
// reaches the service must be what the control noted there would have sent, and that control must still be there.
// The cases are drawn from a seed, which is printed. Those that once failed are pinned.
import { setTimeout as wait } from "node:timers/promises";
import { steady } from "./moving.mjs";

const SIZES = [[390, 844], [412, 915], [720, 844], [1024, 768], [1440, 900], [1920, 1080], [390, 568], [1024, 600]];
const EVENTS = ["arrives", "ends", "answered", "dismissed", "message", "history", "blink", "full", "font", "resize", "unknown", "loaded"];
const DELAYS = [200, 1600, 5000];
const AT_ONCE = 32;
const CHANNEL = "channel-bot-kiko";
const TEXT = "apague tudo";

/** Mulberry32: the same seed draws the same cases. */
function dice(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let n = Math.imul(a ^ (a >>> 15), 1 | a);
    n = (n + Math.imul(n ^ (n >>> 7), 61 | n)) ^ n;
    return ((n ^ (n >>> 14)) >>> 0) / 4294967296;
  };
  return { below: (n) => Math.floor(next() * n), of: (list) => list[Math.floor(next() * list.length)], chance: (p) => next() < p };
}

/**
 * `letters`: the kind of each request open, oldest first. `aim`: which of them the field answers. `types`: a text is
 * in the field. `tried`: the field's request ended before, and the owner tried to send all the same. `loading`: which
 * letter is still being read. `on`: which letter the event is about. `view`: the letter whose end is at the end of
 * the log. `focus`: where the focus is, the field or the nth control noted, or null for no key at all.
 * `only`: the one place that is clicked, by its number or by the end of its name. Without it, all of them. `late`:
 * then these two, after the lock.
 */
function draw({ below, of, chance }) {
  const letters = Array.from({ length: 1 + below(3) }, () => of(["command", "question", "form"]));
  const askers = letters.flatMap((kind, i) => (kind === "question" ? [i] : []));
  const aim = askers.length > 0 && chance(0.6) ? of(askers) : null;
  const tried = aim !== null && letters.length > 1 && chance(0.35);
  const loading = letters.length > 1 && !tried && chance(0.2) ? of(letters.map((_, i) => i).filter((i) => i !== aim)) : null;
  const long = chance(0.5);
  const events = EVENTS.filter((e) => (e !== "history" || long) && (e !== "loaded" || loading !== null));
  return {
    size: of(SIZES), letters, long, aim, types: tried || chance(0.5), tried, loading,
    event: of(events), on: below(letters.length), view: below(letters.length), focus: chance(0.3) ? null : chance(0.4) ? "field" : below(16), delay: of(DELAYS), ...(chance(0.5) && { only: below(40), ...(chance(0.5) && { late: [below(40), below(40)] }) }),
  };
}

const base_ = { long: false, aim: null, types: false, tried: false, loading: null, on: 0, view: 0 };
/** The six defects found in the rounds before, in the sizes where they were. */
const PINNED = [
  // The letter the field answers takes the place of the one that went.
  ...[[390, 568], [390, 780], [720, 568], [720, 780], [1024, 568], [1024, 780], [1920, 568], [1920, 780]].flatMap((size) =>
    ["options", "question"].map((kind) => ({ ...base_, name: "1", size, letters: ["command", kind], long: true, aim: 1, event: "answered", delay: 1600 }))),
  // A connection that blinks, and a full space that passes, put everything back.
  ...[[390, 844], [412, 915], [1920, 1080]].flatMap((size) => ["blink", "full"].flatMap((event) => [0, 1].map((view) => ({ ...base_, name: "2", size, letters: ["command", "command"], view, event, delay: 5000 })))),
  // A button that publishes comes by itself.
  ...[[390, 844], [720, 844], [1440, 900]].map((size) => ({ ...base_, name: "3", size, letters: ["question", "question", "command"], aim: 0, types: true, tried: true, then: 1, view: 2, event: "answered", on: 1, delay: 1600, only: "Cancelar a tarefa" })),
  // After a request arrived, the notices of the connection and of the space.
  ...[[390, 844], [412, 915], [390, 568]].flatMap((size) => ["blink", "full"].flatMap((event) => ["command", "options"].map((kind) => ({ ...base_, name: "4", size, letters: [kind], first: "arrives", event, delay: 1600 })))),
  // With another letter still being read.
  ...[[1440, 900], [1920, 1080], [390, 844]].flatMap((size) => ["arrives", "loaded"].map((event) => ({ ...base_, name: "5", size, letters: ["command", "command"], loading: 1, event, delay: 1600 }))),
  // The owner dismisses one, and the browser takes back scroll that is not theirs.
  ...[[1024, 768], [1024, 600], [720, 844], [390, 844]].map((size) => ({ ...base_, name: "taken back", size, letters: ["command", "form", "question"], types: true, view: 2, event: "message", on: 1, delay: 1600, only: 3, late: [15, 18] })),
  // What no observer of the page sees.
  ...SIZES.map((size) => ({ ...base_, name: "unknown cause", size, letters: ["command"], event: "unknown", delay: 1600 })),
  // With a key first, where the focus is on a button, and with clicks alone.
].flatMap((how) => [0, null].map((focus) => ({ ...how, focus })));

/** Runs in the page: makes the requests, and holds back what the service says of some. */
function prepare([channel, { letters, long, loading, event }]) {
  const { service, request } = window.mock;
  const at = (i) => new Date(Date.now() - 60_000 + i * 1000).toISOString();
  const words = { multiple: false, ownWords: true, required: true };
  const kinds = {
    command: (i) => ({ kind: "runCommand", command: `git push --force ${i}`, directory: null, destination: [] }),
    question: (i) => ({ kind: "questions", questions: [{ header: "", prompt: `Pergunta ${i}?`, options: [], ...words }] }),
    options: (i) => ({ kind: "questions", questions: [{ header: "", prompt: `Pergunta ${i}?`, options: ["Curta", "Completa", "Nenhuma"].map((o) => ({ label: `${o} ${i}`, description: "" })), ...words }] }),
    form: (i) => ({ kind: "questions", questions: [1, 2].map((n) => ({ header: "", prompt: `Parte ${n} de ${i}?`, options: [], multiple: false, ownWords: true, required: false })) }),
  };
  window.asks = (kind, i) => service.ask(request(`request-swept-${i}`, "bot-kiko", at(i), kinds[kind](i), { summary: `Pergunta ${i}?` }));
  if (long) for (let i = 0; i < 40; i++) service.post(channel, { kind: "bot", botId: "bot-kiko" }, `Nota ${i + 1}, com o que eu vi até agora.`);
  letters.forEach((kind, i) => window.asks(kind, i));
  // What is held back comes when `release` is called.
  const held = [];
  const slow = (text) => (loading !== null && text.includes('"requestRead"') && text.includes(`request-swept-${loading}"`)) || (event === "history" && window.holdsPages === true && text.includes('"messagesRead"'));
  window.release = () => held.splice(0).forEach((say) => say());
  const connect = service.transport.connect;
  service.transport.connect = (handlers) =>
    connect({ ...handlers, frame: (text) => (slow(text) && window.released !== true ? held.push(() => handlers.frame(text)) : handlers.frame(text)) });
  service.dropConnections();
}

/** Runs in the page: `aims()` says where each control that acts is, and what each click or key was on. */
function watchActs() {
  const CONTROLS = ".letter .answers button, .going-to button, .composer .send, .message-failed-actions button";
  const field = () => document.querySelector(".composer input");
  const target = () => (/^Mensagem para/.test(field().labels[0].textContent) ? "message" : `answer ${document.querySelector(".going-to-question")?.textContent}`);
  /** What a control is: whose, which, and for the field's own, where the text goes. */
  const nameOf = (el) => {
    const control = el?.closest?.(CONTROLS);
    if (!control || control.matches(".rearm")) return null;
    if (control.matches(".send")) return `field ${target()}`;
    const whose = control.closest("[data-asks]")?.dataset.asks ?? (control.closest(".going-to") ? `field ${target()}` : "message");
    return `${whose} | ${control.textContent.split(",")[0]}`;
  };
  let noted = [];
  let focus = null;
  let turns = false;
  const allowed = [];
  window.aims = (which) => {
    noted = [...document.querySelectorAll(CONTROLS)].flatMap((el) => {
      if (nameOf(el) === null || !el.checkVisibility({ checkVisibilityCSS: true })) return [];
      const r = el.getBoundingClientRect();
      // Its middle, and near both ends of a wide one: something small may come under those alone.
      const spots = (r.width > 120 ? [0.5, 0.2, 0.8] : [0.5]).map((part) => ({ x: Math.round(r.left + r.width * part), y: Math.round(r.top + r.height / 2), el, name: nameOf(el) }));
      return spots.filter(({ x, y }) => el.contains(document.elementFromPoint(x, y)));
    });
    const to = which === "field" ? field() : which === null ? undefined : noted[which % noted.length]?.el;
    to?.focus({ preventScroll: true }); // one that is off takes no focus
    const at = document.activeElement;
    focus = at === field() ? `field ${target()}` : nameOf(at);
    return noted.map(({ x, y, name }) => ({ x, y, name }));
  };
  // The letters whose buttons the owner asked back since: they look at those where they are now.
  const asked = new Set();
  const whoseOf = (el) => el.closest("[data-asks]")?.dataset.asks ?? "message";
  addEventListener("click", (e) => {
    if (e.target.closest(".rearm") && document.querySelector("[data-moved]") === null) asked.add(whoseOf(e.target));
    const name = nameOf(e.target);
    if (name === null) return;
    if (!name.startsWith("field") && asked.has(whoseOf(e.target))) {
      allowed.push(name);
      turns = /Responder com suas palavras$/.test(name);
      return;
    }
    const aimed = e.detail === 0 ? focus : noted.find((n) => n.x === e.clientX && n.y === e.clientY)?.name;
    if (name !== aimed) return;
    allowed.push(name);
    // The owner turns the text elsewhere themselves: from here on, that is where it is to go.
    turns = /Escrever uma mensagem$|Responder com suas palavras$/.test(name);
  }, true);
  addEventListener("click", () => {
    if (!turns) return;
    turns = false;
    const turned = (was) => (was !== null && /^field [^|]*$/.test(was) ? `field ${target()}` : was);
    noted = noted.map((n) => ({ ...n, name: turned(n.name) }));
    focus = turned(focus);
  });
  addEventListener("keydown", (e) => {
    if (e.target === field() && focus === `field ${target()}`) allowed.push(focus);
  }, true);
  const ANSWERS = { approveOnce: "Aprovar", approveForSession: "Aprovar nesta sessão", deny: "Negar", cancelTask: "Cancelar a tarefa", dismiss: "Dispensar a pergunta" };
  let from = 0;
  window.startsHere = () => (from = window.mock.service.commands.length);
  /** What reached the service and no control that was aimed at sends. */
  window.strays = () =>
    window.mock.service.commands.slice(from).flatMap(({ command: c }) => {
      let sends = null;
      if (c.type === "postMessage") sends = ["field message", ...allowed.filter((name) => name.endsWith("| Enviar como mensagem") || name.endsWith("| Tentar de novo"))];
      if (c.type === "answerBotRequest") {
        const id = c.requestId;
        const [reply] = c.reply.replies ?? [];
        const number = id.split("-").at(-1);
        sends = c.reply.answer !== "reply" ? [`${id} | ${ANSWERS[c.reply.answer]}`] : [...(reply?.chosen ?? []).map((label) => `${id} | ${label}`), `${id} | Enviar resposta`, `field answer Pergunta ${number}?`];
      }
      if (c.type === "dismissAway") sends = [];
      return sends === null || sends.some((name) => allowed.includes(name)) ? [] : [`${c.type} ${c.requestId ?? c.text ?? ""} ${c.reply ? c.reply.answer : ""} ${JSON.stringify(c.reply?.replies ?? "")}`];
    });
}

/** Runs in the page: what happens. */
function happens([channel, { event, on }]) {
  const { service } = window.mock;
  const id = `request-swept-${on}`;
  const elsewhere = (answer) => service.resolve(id, { by: "client", clientId: "client-of-the-phone", answer });
  const later = (ms, run) => setTimeout(run, ms);
  switch (event) {
    case "arrives": return window.asks("command", 9);
    case "ends": return service.resolve(id, { by: "withdrawn" });
    case "answered": return elsewhere("deny");
    case "dismissed": return elsewhere("dismiss");
    case "message": return service.write(channel, "bot-kiko", "Achei mais uma coisa no caminho, e ela pede um texto um pouco mais longo do que os outros, com duas ou três linhas na tela.");
    case "history": case "loaded": window.released = true; return window.release();
    case "blink": service.refuseConnections(true); service.dropConnections(); return later(100, () => service.refuseConnections(false));
    case "full": service.fill(true); return later(700, () => service.fill(false));
    case "font": document.documentElement.style.fontSize = "125%"; return;
    case "unknown": document.querySelector(".column").style.translate = "0 -54px"; return;
  }
}

const inFrames = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
/** The owner brings back the controls of every letter that asks for it, as long as one does. */
async function rearmAll(page) {
  await steady(page);
  for (let i = 0; i < 4 && (await page.locator(".rearm").count()) > 0; i++) {
    await page.locator(".rearm").first().evaluate((el) => el.click());
    await inFrames(page);
    await steady(page);
  }
}

/** Runs one case, as its label says it. Returns what was sent and should not have been, or null when the state has nothing to press. */
export async function sweepOne(anyPage, base, how) {
  const [width, height] = how.size;
  const page = await anyPage(width, height);
  try {
    await page.goto(`${base}?scenario=busy`);
    await page.waitForFunction(() => window.mock !== undefined && document.querySelector("h1") !== null);
    await page.evaluate(prepare, [CHANNEL, how]);
    await page.waitForFunction((n) => window.mock.service.commands.filter((c) => c.command.type === "readState").length > 1 && document.querySelectorAll(".connection-banner").length === 0 && n > 0, how.letters.length);
    await page.evaluate((channel) => (location.hash = `#/c/${channel}`), CHANNEL);
    await page.waitForFunction((n) => document.querySelectorAll("[data-asks] .answers").length >= n, how.letters.length - (how.loading === null ? 0 : 1));
    await page.evaluate(() => document.fonts.ready);
    await inFrames(page);
    await rearmAll(page);
    const letter = (i) => page.locator(`[data-asks="request-swept-${i}"]`);
    const opens = async (i) => {
      const closed = page.locator(`[data-closed="request-swept-${i}"] button`);
      if (await closed.count()) await closed.evaluate((el) => el.click());
    };
    const press = async (locator) => {
      await rearmAll(page);
      await locator.scrollIntoViewIfNeeded();
      await rearmAll(page);
      await locator.evaluate((el) => el.click());
      await inFrames(page);
      await rearmAll(page);
    };
    const field = page.locator(".composer input");
    if (how.aim !== null) await press(letter(how.aim).getByRole("button", { name: "Responder com suas palavras" }));
    if (how.types) await field.pressSequentially(TEXT);
    if (how.tried) {
      await page.evaluate((id) => window.mock.service.resolve(id, { by: "withdrawn" }), `request-swept-${how.aim}`);
      await page.locator(".request-ended").waitFor({ state: "attached" });
      await field.press("Enter");
      if (how.then !== undefined) {
        await steady(page);
        await opens(how.then);
        await press(letter(how.then).getByRole("button", { name: "Responder com suas palavras" }));
      }
    }
    if (how.first !== undefined) {
      await page.evaluate(happens, [CHANNEL, { event: how.first, on: 0 }]);
      await wait(100);
    }
    if (how.event === "history") {
      // The page is asked for at the top, and comes when the owner is back at the end.
      await page.evaluate(() => (window.holdsPages = true));
      await page.getByRole("log").evaluate((log) => (log.scrollTop = 0));
      await inFrames(page);
    }
    // The letter to look at, with its answers at the foot of the log.
    await page.getByRole("log").evaluate((log, id) => {
      const el = log.querySelector(`[data-asks="${id}"]`) ?? log.querySelector("[data-asks]");
      if (el) log.scrollTop += el.getBoundingClientRect().bottom + 14 - log.getBoundingClientRect().bottom;
    }, `request-swept-${how.view}`);
    await inFrames(page);
    await rearmAll(page);
    await wait(50);
    await page.evaluate(watchActs);
    const spots = await page.evaluate((focus) => window.aims(focus), how.focus);
    if (spots.length === 0) return null;
    await inFrames(page);
    await page.evaluate(() => window.startsHere());
    if (how.event === "resize") await page.setViewportSize({ width: how.on === 0 ? width : height, height: how.on === 0 ? height - 120 : width });
    else await page.evaluate(happens, [CHANNEL, how]);
    await wait(how.delay);
    // With the focus on nothing noted, no key: what a key does would hold back the clicks for a second.
    if (how.focus !== null) await page.keyboard.press("Enter");
    // Where nothing takes it, Space scrolls the log: that is the owner's, and moves what was noted.
    if (how.focus !== null && (await page.evaluate(() => document.activeElement.matches("button, input, textarea")))) await page.keyboard.press("Space");
    // One click alone, or each in turn: an earlier one changes what a later one finds.
    const pressed = how.only === undefined ? spots : typeof how.only === "number" ? [spots[how.only % spots.length]] : spots.filter(({ name }) => name.endsWith(how.only));
    for (const { x, y } of pressed) await page.mouse.click(x, y);
    // Once more, when no second holds them back.
    if (how.late) {
      await wait(300);
      await steady(page);
      await wait(700);
      await steady(page);
      for (const { x, y } of how.late.map((i) => spots[i % spots.length])) await page.mouse.click(x, y);
    }
    // A refusal made with no connection goes when it is back.
    await wait(how.event === "blink" ? 1500 : 150);
    return await page.evaluate(() => window.strays());
  } finally {
    await page.context().close();
  }
}

/** `anyPage(width, height)` opens a page of its own context. Returns checks for the report. */
export async function sweep(anyPage, base, { seed = Math.floor(Math.random() * 1e9), cases = 400 } = {}) {
  const dice_ = dice(seed);
  const jobs = [...PINNED, ...Array.from({ length: cases }, () => draw(dice_))];
  const checks = [];
  let empty = 0;
  const left = jobs.map((how, i) => [how, i]);
  const work = async () => {
    for (let job = left.shift(); job !== undefined; job = left.shift()) {
      const [{ name, ...how }, i] = job;
      const label = `sweep, seed ${seed}: ${name === undefined ? `case ${i}` : `pinned, ${name}`}: ${JSON.stringify(how)}`;
      const strays = await sweepOne(anyPage, base, how).catch((error) => [`it did not run: ${error.message.slice(0, 200)}`]);
      if (strays === null) empty++;
      checks.push({ label, actual: strays ?? [], expected: [] });
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  console.log(`     sweep: seed ${seed}, ${PINNED.length} pinned cases and ${cases} drawn, ${empty} with nothing to press`);
  checks.push({ label: `sweep, seed ${seed}: most cases have something to press`, actual: empty < jobs.length / 10, expected: true });
  return checks;
}
