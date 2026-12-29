#!/usr/bin/env node
// The owner's part of docs/first-bot.md in headless Chromium: opens the link that `start` printed and
// types the six things, answers what the bot asks, has the bot ask first, and makes another bot in the app,
// against the test that scripts/first-bot.sh runs. scripts/first-bot-model.mjs
// plays the model, and answers by a word of each message. Judged by what the page shows and by what is
// in the bot's folder. scripts/first-bot-rehearsal.sh runs this.
// The page is the Flutter app, which draws on a canvas: it is read and pressed by its accessibility tree, as a
// screen reader does, with the roles and the words that the app gives there.
// With FOLDBOTS_REHEARSAL=no-wall the test has no wall, and it types the first two and the last alone.
// Usage: node scripts/first-bot.mjs <lab folder> <test folder> <first-bot.sh> [chromium path], with the
// link on standard input: it lets a device in, and a command line is no place for it.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { promisify } from "node:util";
import { chromium } from "playwright-core";

const [lab, test, script, executablePath = "/usr/bin/chromium"] = process.argv.slice(2);
if (!script) throw new Error("usage: first-bot.mjs <lab folder> <test folder> <first-bot.sh> [chromium path], the link on standard input");
const link = readFileSync(0, "utf8").trim();
const project = join(test, "bots/lia/project");
/** The made-up owner's home, where the app shows folders. The rehearsal makes it. */
const home = process.env.FOLDBOTS_TEST_HOME;
if (!home) throw new Error("this needs FOLDBOTS_TEST_HOME, the made-up home of the rehearsal");
/** The version that is updated keeps no tasks: what it is asked is none in the next version either. */
const fromBeforeTasks = Boolean(process.env.FOLDBOTS_REHEARSAL_FROM);
const noWall = process.env.FOLDBOTS_REHEARSAL === "no-wall";
/** For what must happen: a session starts in it, on a loaded machine. */
const WITHIN = 45_000;
/** T3 Code ends a session it can resume after two minutes with nothing to do. */
const IDLE = 125_000;

const began = Date.now();
const tell = (what) => console.log(`${String(Math.round((Date.now() - began) / 1000)).padStart(4)} s  ${what}`);
const command = async (...typed) => (await promisify(execFile)(script, typed, { env: process.env })).stdout;

/**
 * The processes of the bot's session, as the host sees them: those whose home is the bot's. With no wall it is the
 * owner's, and the launcher's label tells them.
 */
const session = () =>
  readdirSync("/proc").filter((pid) => {
    if (!/^\d+$/.test(pid)) return false;
    try {
      const its = readFileSync(`/proc/${pid}/environ`, "utf8").split("\0");
      return noWall ? its.includes(`HOME=${home}`) && its.includes(`FOLDBOTS_LAUNCH_LABEL=${test}`) : its.includes(`HOME=${test}/bots/lia/state`);
    } catch {
      return false; // it ended, or is another user's
    }
  });

/** What the updater says, as docs/update-files.md has it. */
const state = () => Object.fromEntries(readFileSync(join(test, "update/state"), "utf8").trim().split("\n").map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]));

const until = async (what, read, limit = WITHIN) => {
  const deadline = Date.now() + limit;
  for (;;) {
    const value = await read();
    if (value) return value;
    assert.ok(Date.now() < deadline, `${what}: not in ${limit / 1000} s`);
    await wait(100);
  }
};

/** A name that somebody gave stands between marks that keep its direction to itself, and nobody hears those. */
const plain = (text) => text.replace(/[\u2066-\u2069]/g, "");
const inLine = (text) => plain(text).trim().replace(/\s*\n\s*/g, " | ");
const shows = async (locator) => (await locator.count()) > 0;

/** The line that a task leaves in the conversation when it ends. */
const endLine = (at, how, title) => at.getByRole("button", { name: new RegExp(`^${how} · .?${title}`) });

/**
 * The messages at the end of the open conversation, in order: the text of each, and why it was cut if it was. What
 * is far above is not in the tree, and the line of a task that ended is no message.
 */
const messages = async (page) =>
  (await page.evaluate(() => {
    const log = document.querySelector('[aria-label^="Mensagens com"] [aria-label^="Mensagens com"]');
    const spans = [...(log?.querySelectorAll("span") ?? [])].filter((el) => !el.closest('[aria-label^="Pedido de"], [aria-label^="Respondido"]') && !/^(Tarefa concluída|Cancelada) · /.test(el.textContent));
    const all = new Map();
    for (const span of spans) {
      const bot = span.closest("[role=group][aria-label]");
      const of = bot === log ? span : bot;
      const one = all.get(of) ?? { bot: bot !== log, text: "", cut: null };
      if (one.bot && span.textContent.startsWith("Parou antes de terminar")) one.cut = span.textContent;
      else one.text += span.textContent;
      all.set(of, one);
    }
    return [...all.values()];
  })).map(({ bot, text, cut }) => ({ bot, text: plain(text), cut }));

/** Presses a button until what it does is there: one that just came or just moved does nothing yet. */
const press = async (page, button, done) => {
  let why = "it was pressed, and nothing came of it";
  await until("what a press does", async () => {
    if (await done()) return true;
    await wait(700);
    if (await done()) return true;
    await button.click({ timeout: 10_000 }).catch((error) => (why = error.message));
    for (let i = 0; i < 20 && !(await done()); i++) await wait(100);
    return done();
  }).catch((error) => {
    throw new Error(`${error.message}. The last press: ${why}`, { cause: error });
  });
};

/** Writes in a field, in the place of what is there. */
const write = async (page, name, text) => {
  const field = page.getByRole("textbox", { name });
  await until(`the field ${name} takes the text`, async () => {
    await field.click();
    await wait(200);
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.insertText(text);
    await wait(200);
    return (await field.inputValue()) === text;
  });
  return field;
};
const say = async (page, text) => {
  const field = await write(page, /^Mensagem para/, text);
  await page.keyboard.press("Enter");
  await until("the text goes", async () => (await field.inputValue()) === "");
};
const answer = (page, words) => until(`the answer "${words}"`, async () => (await messages(page)).find(({ bot, text, cut }) => bot && cut === null && text.includes(words))?.text);
/** Goes up in the open conversation until a message is there, and back down to its end. */
const above = async (page, what, is) => {
  const { x, y, width, height } = await page.locator('[aria-label^="Mensagens com"] [aria-label^="Mensagens com"]').boundingBox();
  await page.mouse.move(x + width / 2, y + height / 2);
  const end = (await messages(page)).at(-1).text;
  await until(what, async () => (await messages(page)).some(is) || void (await page.mouse.wheel(0, -1000)), 2 * WITHIN);
  await until("the end of the conversation", async () => (await messages(page)).at(-1)?.text === end || void (await page.mouse.wheel(0, 3000)), 2 * WITHIN);
};
/** What the page calls the state of the open conversation's bot. */
const situation = (page, word) => page.locator('[aria-label^="Mensagens com"] span').getByText(word).first();
/** Waits until the bot is done, and says what the page called its state since the last time this was asked. */
const rests = async (page, word = /^Terminou$/) => {
  await situation(page, word).waitFor();
  const seen = await page.evaluate(() => window.states.splice(0));
  tell(`     its states: ${seen.join(", ")}`);
  return seen;
};

/** Over the field: the step that a task is at. It opens on all of them. */
const strip = (at, step, title) => at.getByRole("button", { name: new RegExp(`${step} · .?${title}`, "s"), expanded: false });

/** The cards of what the bot asks. */
const cards = (page) => page.locator('[role=group][aria-label^="Pedido de"]');
/** The card, opened as the owner opens it, with the bot waiting. Says what the page said on it. */
const asked = async (page, title) => {
  const card = page.locator(`[role=group][aria-label^="Pedido de"][aria-label$="${title}"]`);
  await card.waitFor();
  await situation(page, /^Espera sua resposta/).waitFor();
  const closed = await card.innerText();
  const answers = card.getByRole("group", { name: "Respostas" });
  await press(page, card.getByRole("button", { name: /Abrir$/ }), () => shows(answers));
  tell(`     a card: "${inLine(closed)}", and opened: "${inLine(await card.innerText())}"`);
  assert.equal(await cards(page).count(), 1, "more than one card");
  return card;
};
/** Waits until no card is left, and what stays in its place says that it was answered, and with what. */
const answered = async (page, title, words) => {
  await page.locator(`[role=group][aria-label="Respondido. ${title}"]`).waitFor();
  await until("the owner's answer", async () => (await messages(page)).some(({ bot, text }) => !bot && text === words));
  assert.equal(await cards(page).count(), 0, "the card is still there");
};
/** What the owner can press on a card, in order: docs/first-bot.md names each. */
const buttons = async (card) => (await card.getByRole("button").allInnerTexts()).map(inLine);

const browser = await chromium.launch({ executablePath, headless: true, args: ["--enable-unsafe-swiftshader"], env: { HOME: lab, PATH: "/usr/bin:/bin", TMPDIR: lab } });
const device = async (viewport) => {
  const context = await browser.newContext({ viewport, locale: "pt-BR", timezoneId: "America/Sao_Paulo" });
  context.setDefaultTimeout(WITHIN);
  await context.addInitScript(() => {
    window.states = [];
    window.steps = [];
    const states = ["Livre", "Pensando", "Trabalhando", "Espera sua resposta", "Terminou"];
    new MutationObserver(() => {
      const step = document.querySelector('[role=group][aria-label="Atualização"]')?.textContent.match(/Passo \d de 3/)?.[0];
      if (step && step !== window.steps.at(-1)) window.steps.push(step);
      const open = document.querySelector('[aria-label^="Mensagens com"]');
      const now = [...(open?.querySelectorAll("span") ?? [])].map((el) => el.textContent).find((text) => states.includes(text));
      if (now && now !== window.last) window.states.push((window.last = now));
    }).observe(document, { subtree: true, childList: true, characterData: true });
    // Each page begins without the tree, also one that loaded itself. A screen reader presses this.
    setInterval(() => document.querySelector("flt-semantics-placeholder")?.click(), 100);
  });
  return context.newPage();
};
const enter = async (page, at) => {
  await page.goto(at);
  const name = page.getByRole("textbox", { name: "Nome deste aparelho" });
  // The tree has what is in a field once it is the one that is written in.
  await until("the name it proposes", async () => {
    await name.click();
    await wait(200);
    return (await name.inputValue()) === "Chrome no Linux";
  });
  await page.getByRole("button", { name: "Entrar", exact: true }).click();
  // The page says so for a moment, unless it has something else to say first: the places are there either way.
  // A wide window has a bar of them, and its button opens the names.
  await page.getByText(/^(Lugares|Nomes dos lugares)$/).first().waitFor();
};

/** Opens the conversation of the bot called `name`, whichever the page has open and whatever their order. */
const open = (at, name) => {
  const row = at.getByRole("button", { name: new RegExp(`^(?!Abrir a conversa com).*${name}`, "s") });
  return press(at, row.first(), () => shows(at.locator(`[aria-label^="Mensagens com"] :is(h2:has-text("${name}"), header[aria-label*="${name}"])`)));
};

/** "Six" of section 5: a task over the field and on its page, with something done in the middle, until it ends. */
const task = async (page, conversation, meanwhile = async () => {}) => {
  await say(page, "Make a page about bread in three steps: a title, a text and a list.");
  const atWork = strip(page, "Passo 2 de 3", "A page about bread");
  const see = page.getByRole("button", { name: "Ver a tarefa", exact: true });
  await atWork.waitFor();
  tell(`6    a task, over the field: "${inLine(await atWork.innerText())}"`);
  await press(page, atWork, () => shows(see));
  const counted = (words) => page.getByText(words, { exact: true }).first();
  await press(page, see, () => shows(counted("1 de 3 feito")));
  await page.screenshot({ path: join(lab, "task.png") });
  await meanwhile();
  assert.ok(await shows(counted("1 de 3 feito")), "what was done meanwhile was not in the middle of the task");
  await counted("3 de 3 feitos").waitFor({ timeout: 2 * WITHIN });
  await counted("O resultado está na conversa.").waitFor();
  assert.equal(readFileSync(join(project, "bread.txt"), "utf8"), "title\ntext\nlist\n", "a step was done twice, or not at all");
  await page.screenshot({ path: join(lab, "task-done.png") });
  await page.goto(conversation);
  await open(page, "Lia");
  await endLine(page, "Tarefa concluída", "A page about bread").waitFor();
  assert.equal(await endLine(page, "Tarefa concluída", "A page about bread").count(), 1);
  await answer(page, "REHEARSAL-10");
};

let page;
whole: try {
  page = await device({ width: 1280, height: 1600 });
  await enter(page, link);
  await open(page, "Lia");
  await situation(page, /^Livre$/).waitFor();
  tell("the link let this browser in, and the page shows the bot, Livre");

  await say(page, "What is in this folder?");
  await answer(page, "REHEARSAL-1");
  const seen = await rests(page);
  assert.equal(seen[0], "Livre");
  assert.ok(seen.includes("Trabalhando") || seen.includes("Pensando"), "the bot never looked busy");
  tell("1    a question about the folder: answered");

  await say(page, "Make a file called hello.txt that says hello, and count its bytes with a command.");
  await answer(page, "REHEARSAL-2");
  await rests(page);
  assert.equal(readFileSync(join(project, "hello.txt"), "utf8"), "Hello from the bot\n");
  assert.equal(readFileSync(join(project, "size.txt"), "utf8").trim(), "19 hello.txt");
  tell("2    a file and a command: both files are in the bot's folder");

  if (noWall) {
    assert.ok(session().length > 0, "no session of the bot has the owner's home");
    const status = await command("status");
    assert.match(status, /^No wall: any bot, and any device/m, "status does not say it");
    await page.screenshot({ path: join(lab, "page.png") });
    tell("     the bot's session has the owner's home, and status says that there is no wall");
    await task(page, page.url());
    tell("     it was on its page too, each step was done once, and it ended once");
    break whole;
  }

  await say(page, "Ask me which colour I like, with your question tool.");
  const question = await asked(page, "Which colour?");
  assert.deepEqual(await buttons(question), ["Red, Like a brick", "Blue, Like the sea", "Responder com suas palavras", "Cancelar a tarefa"]);
  assert.ok(!(await messages(page)).some(({ text }) => text.includes("REHEARSAL-3")), "the bot did not wait for the answer");
  await press(page, question.getByRole("button", { name: /^Blue/ }), async () => !(await shows(cards(page))));
  const told = await answer(page, "REHEARSAL-3");
  assert.match(told, /Blue/, "the bot did not hear the answer");
  assert.doesNotMatch(told, /Red/, "the bot heard another answer");
  await answered(page, "Which colour?", "Blue");
  assert.ok((await rests(page)).includes("Espera sua resposta"));
  tell(`3    the bot's question came as a card, the owner picked Blue on it, and the bot went on: "${told}"`);

  await say(page, "Write ten paragraphs about the history of bread.");
  await until("the slow answer begins", async () => (await messages(page)).some(({ text }) => text.includes("Part 2 of 10")));
  await say(page, "This is my second message.");
  assert.ok(!(await messages(page)).some(({ text }) => text.includes("REHEARSAL-4")), "the first answer ended before the second message went");
  await answer(page, "REHEARSAL-5");
  const order = (await messages(page)).map(({ text }) => text);
  const first = order.findIndex((text) => text.includes("REHEARSAL-4"));
  assert.ok(first >= 0 && first < order.findIndex((text) => text.includes("REHEARSAL-5")), "the first was not answered before the second");
  await rests(page);
  tell("4    a second message while it worked: answered after the first, which came whole");

  await say(page, "Tell me a long story.");
  await until("the story begins", async () => (await messages(page)).some(({ text }) => text.includes("Part 4 of 60")));
  await command("restart-server");
  const cut = await until("the cut message", async () => (await messages(page)).find(({ cut }) => cut !== null));
  assert.equal(cut.cut, "Parou antes de terminar esta mensagem. O serviço parou e começou de novo.");
  assert.ok(!cut.text.includes("REHEARSAL-6"));
  await answer(page, "REHEARSAL-6");
  await rests(page);
  tell("5    restart-server in a long answer: the cut message says why, and the whole one came after");

  // The address that other devices call. No Tailscale is there: this looks at the words alone.
  const outside = "https://machine.example-tailnet.ts.net:8443";
  await command("address", outside);
  const both = await command("link");
  assert.ok(both.includes(`${outside}/pair#${both.trim().split("#").at(-1)}\n`), "the two links are not one");
  tell("     address: the page's service has it, and one link comes at both addresses");

  const idle = Date.now();
  assert.ok(session().length > 0, "the bot has no session to begin with");
  // Meanwhile, another device: a new link lets it in, and shows it the same conversation.
  const again = (await command("link")).trim().split("\n").at(-1).replace(/^ready: /, "");
  writeFileSync(join(lab, "second-code"), `${again.split("#")[1]}\n`, { mode: 0o600 }); // for the search of secrets
  const phone = await device({ width: 390, height: 844 });
  await enter(phone, again);
  await open(phone, "Lia");
  await answer(phone, "REHEARSAL-6");
  // The first device tells of it, and the owner says that it was them.
  const news = page.getByRole("group", { name: "Aparelho novo" });
  await news.getByText(/^.?Chrome no Linux.? entrou$/).waitFor();
  await press(page, news.getByRole("button", { name: "Fui eu", exact: true }), async () => !(await shows(news)));
  const stranger = await device({ width: 390, height: 844 });
  await stranger.goto(again);
  await stranger.getByRole("button", { name: "Entrar", exact: true }).click();
  await stranger.getByText("Outro aparelho já entrou com este link.").first().waitFor();
  await stranger.context().close();
  tell("     a second device entered with a new link, the first one told of it, and the same link let in no third");
  await until("T3 Code ends the idle session", () => session().length === 0, IDLE + WITHIN);
  const ended = Math.round((Date.now() - idle) / 1000);
  await wait(Math.max(0, idle + IDLE - Date.now()));
  await say(phone, "Are you still there?");
  const resumed = await answer(page, "REHEARSAL-7");
  assert.doesNotMatch(resumed, /I do not know/, "the bot forgot the conversation");
  await rests(page);
  tell(`6    the session ended after ${ended} s with nothing to do, and a message ${IDLE / 1000} s after the last answer was answered by a new one in the jail: "${resumed}"`);

  // "Have the bot ask you first", as the page for the owner says it.
  const file = join(test, "v", "1", "central.json");
  const [before, after, ...others] = readFileSync(file, "utf8").split('"engine": {\n');
  assert.ok(after !== undefined && others.length === 0, "the file has not one line to put it below");
  writeFileSync(file, `${before}"engine": {\n    "asksFirst": ["lia"],\n${after}`);
  await command("restart-server");
  await until("the page is connected again", async () => !(await shows(page.getByText(/^Sem conexão/))));
  await say(page, "Make a file called allowed.txt with a command.");
  const permission = await asked(page, "Posso rodar este comando?");
  assert.equal(plain(await permission.getByRole("group", { name: "Comando que vai rodar" }).innerText()).trim(), "echo 'My owner said yes' > allowed.txt && wc -c allowed.txt", "the command is not there whole");
  assert.deepEqual(await buttons(permission), ["Aprovar", "Negar", "Negar com um recado", "Cancelar a tarefa"]);
  assert.ok(!existsSync(join(project, "allowed.txt")), "it ran before the owner allowed it");
  await press(page, permission.getByRole("button", { name: "Aprovar", exact: true }), async () => !(await shows(cards(page))));
  const ran = await answer(page, "REHEARSAL-8");
  assert.match(ran, /18 allowed\.txt/);
  assert.equal(readFileSync(join(project, "allowed.txt"), "utf8"), "My owner said yes\n");
  await answered(page, "Posso rodar este comando?", "Aprovar");
  await rests(page);
  tell(`7    a bot that asks first: its command came whole on a card, waited, and ran once the owner allowed it: "${ran}"`);

  // "Make another bot in the app": on the phone, and with nothing started again.
  const pieces = () => ["engine", "node", "server"].map((piece) => readFileSync(join(test, "pids", piece), "utf8")).join("");
  const ranBefore = pieces();
  await phone.getByRole("button", { name: "Voltar ao início" }).click();
  const inMenu = phone.getByRole("button", { name: /^Novo bot/ });
  await press(phone, phone.getByRole("button", { name: /^Novo pedido/ }), () => shows(inMenu));
  await press(phone, inMenu, () => shows(phone.getByRole("textbox", { name: /^Função/ })));
  await write(phone, /^Nome/, "Nuno");
  await write(phone, /^Função/, "Textos");
  const folders = phone.getByRole("button", { name: /^Projetos/ });
  await press(phone, phone.getByRole("button", { name: /^Pasta/ }), () => shows(folders));
  const shown = (await phone.getByRole("button").allInnerTexts()).map(inLine);
  assert.ok(!shown.some((name) => /flutter/.test(name)), `the app shows a folder of programs: ${shown.join("; ")}`);
  tell(`8    the app shows these folders of the home: ${shown.join("; ")}`);
  const make = phone.getByRole("button", { name: "Criar bot", exact: true });
  await press(phone, phone.getByRole("button", { name: "Voltar", exact: true }), () => shows(make));
  await press(phone, make, () => shows(phone.getByText(/^\u2068?Nuno\u2069? trabalha em/)));
  tell("     a bot was made in the app");
  await say(phone, "Make a file called hello.txt that says hello, and count its bytes with a command.");
  await answer(phone, "REHEARSAL-2");
  await rests(phone);
  assert.equal(readFileSync(join(home, "FoldBots/textos/hello.txt"), "utf8"), "Hello from the bot\n");
  assert.equal(pieces(), ranBefore, "something was started again");
  tell("     it answered its first message, and its file is in a new folder of the owner's");

  assert.ok((await messages(page)).slice(-4).every(({ cut }) => cut === null), "another message was cut");
  await page.screenshot({ path: join(lab, "page.png") });
  tell("all of it is as the page for the owner says");

  // Section 10 of the page: a newer version, with this conversation in it, and then back.
  /** The last message is the bot's, and has these words. */
  const last = async (at, word) => {
    const { bot, text, cut } = (await messages(at)).at(-1) ?? {};
    return bot && cut === null && text.includes(word) && text;
  };
  const isNew = async (at) => (await at.locator('meta[name="rehearsal"]').count()) === 1;
  assert.ok(!(await isNew(page)), "the page is the new one before the update");
  await phone.getByRole("button", { name: "Voltar ao início" }).click();
  await open(phone, "Lia");
  // First by the button, on one device, with the bot in the middle of an answer to the other.
  const BUILD = 1_800_000;
  const conversation = page.url();
  /** The card of an update, when it is the one with this head. */
  const card = (head) => page.getByRole("group", { name: "Atualização", exact: true }).filter({ has: page.getByText(head, { exact: true }) });
  await page.goto(`${new URL(conversation).origin}/#/ajustes/atualizacao`);
  await card("Versão nova").getByText("A sentence of the rehearsal.").first().waitFor();
  const { offer, change1, more_changes: more } = state();
  assert.deepEqual([change1, more], ["A sentence of the rehearsal.", "0"], "what the offer says that changed");
  tell(`     the page offers the new version: "${inLine(await card("Versão nova").innerText())}"`);
  await page.screenshot({ path: join(lab, "offer.png") });
  const updating = Date.now();
  const yes = page.getByRole("button", { name: "Atualizar", exact: true });
  const sure = page.getByRole("button", { name: "Confirmar: atualizar", exact: true });
  await press(page, yes, () => shows(sure));
  await press(page, sure, () => shows(card("Atualizando")));
  // An update that failed says so at once: the wait for a step that never comes would be half an hour.
  const step = async (nth) => {
    const failed = card("Não atualizou");
    await card("Atualizando").filter({ hasText: `Passo ${nth} de 3` }).or(failed).first().waitFor({ timeout: BUILD });
    assert.ok(!(await failed.isVisible()), `the update failed before its step ${nth}`);
  };
  await step(2);
  await say(phone, "Tell me a story with no end.");
  await until("the endless story begins", async () => (await messages(phone)).some(({ text }) => text.includes("Part 4 of 5000")));
  if (!fromBeforeTasks) await strip(phone, "Passo 2 de 2", "The story").waitFor();
  await step(3);
  const away = Date.now();
  assert.deepEqual(await page.evaluate(() => window.steps), ["Passo 1 de 3", "Passo 2 de 3", "Passo 3 de 3"]);
  // Nobody loads a page: each does it itself.
  for (const at of [page, phone]) await at.locator('meta[name="rehearsal"]').waitFor({ state: "attached", timeout: BUILD });
  await card("Atualizado").getByText(/^O FoldBots está na versão de /).first().waitFor();
  const how = await until("the end of the update", () => state().phase === "idle" && state(), BUILD);
  assert.deepEqual([how.last_result, how.last_offer, how.last_run_order, how.running], ["updated", offer, "2", "2"]);
  assert.ok(!Object.values(how).some((value) => value.includes("/")), "the state holds a path");
  tell(`10   updated by the button, in ${Math.round((Date.now() - updating) / 1000)} s, of which everything was stopped for ${Math.round((Date.now() - away) / 1000)} s: "${inLine(await card("Atualizado").innerText())}"`);
  await page.goto(conversation);
  await open(page, "Lia");
  // The model holds what the bot goes on with until the page shows the bot at work: only then does the service follow it.
  await situation(page, /^(Pensando|Trabalhando)$/).waitFor();
  writeFileSync(join(lab, "go-on"), "");
  await answer(page, "REHEARSAL-9");
  // A turn that ended before the new service began to read is no news to it, and the bot is "Livre" then.
  await rests(page, /^(Terminou|Livre)$/);
  await above(page, "the cut story", ({ text, cut }) => cut === "Parou antes de terminar esta mensagem. O serviço parou e começou de novo." && text.includes("of 5000"));
  await above(page, "what was said before the update", ({ bot, text, cut }) => bot && cut === null && text.includes("REHEARSAL-6"));
  tell("     the bot was cut in the middle of an answer, and went on with it by itself in the new version");
  if (fromBeforeTasks) assert.equal(await endLine(page, "Tarefa concluída", "The story").count(), 0, "a message of the version before became a task");
  else await endLine(page, "Tarefa concluída", "The story").waitFor();
  await say(page, "Are you still there, after the update?");
  const remembers = await until("the answer after the update", () => last(page, "REHEARSAL-7"));
  assert.doesNotMatch(remembers, /I do not know/, "the bot forgot the conversation at the update");
  tell(`     the same device is in, the conversation is there, and the bot remembers: "${remembers}"`);
  const toNuno = async (at) => {
    await open(at, "Nuno");
    await answer(at, "REHEARSAL-2");
  };
  await toNuno(page);
  await say(page, "Are you still there?");
  await answer(page, "REHEARSAL-7");
  await rests(page);
  tell("     the bot made in the app is there too, with its conversation, and answers");

  // "Six" of section 5. It is here for the version that was updated, which may be from before there were tasks.
  await open(page, "Lia");
  await task(page, conversation, async () => {
    await command("restart-server");
    await until("the page is connected again", async () => !(await shows(page.getByText(/^Sem conexão/))));
  });
  tell("     restart-server in its second step: it went on, each step was done once, and it ended once");
  await say(phone, "Write a whole book about bread, chapter by chapter.");
  const book = strip(phone, "Passo 2 de 2", "A book about bread");
  await book.waitFor();
  const cancel = phone.getByRole("button", { name: "Cancelar a tarefa", exact: true });
  await press(phone, book, () => shows(cancel));
  // The first press asks, and only then is there a way out of it.
  await press(phone, cancel, () => shows(phone.getByRole("button", { name: "Deixar continuar", exact: true })));
  await phone.screenshot({ path: join(lab, "task-cancel.png") });
  await press(phone, cancel, () => shows(endLine(phone, "Cancelada", "A book about bread")));
  assert.ok(!(await shows(book)), "the strip of the task that was cancelled is still there");
  await say(phone, "Are you still there?");
  await until("the answer after the cancel", () => last(phone, "REHEARSAL-7"));
  assert.ok(!(await messages(phone)).some(({ text }) => text.includes("REHEARSAL-11")), "the bot went on with what was cancelled");
  tell("     another, cancelled on the phone in two presses: the bot stopped, and answered what came next");

  assert.ok((await command("address")).includes(outside), "the update lost the address");

  const link2 = (await command("back", "--yes")).trim().split("\n").at(-1).replace(/^ready: /, "");
  for (const out of [page, phone]) {
    await out.goto(new URL(link2).origin);
    await out.getByText("Este aparelho foi removido.").first().waitFor();
  }
  const again2 = await device({ width: 1280, height: 1600 });
  await enter(again2, link2);
  await open(again2, "Lia");
  // What the update cut goes on here too.
  await answer(again2, "REHEARSAL-9");
  assert.ok(await last(again2, "REHEARSAL-9"), "what was said after the update came back too");
  assert.ok(!(await isNew(again2)), "the page is still the new version's");
  await toNuno(again2);
  assert.ok(await last(again2, "REHEARSAL-2"), "what was said after the update to the bot made in the app came back too");
  tell("     back: both devices are out, a new link let one in, and the conversation is as it was at the update");

  const again3 = Date.now();
  await command("update", "--yes");
  await again2.locator('meta[name="rehearsal"]').waitFor({ state: "attached" });
  await open(again2, "Lia");
  await answer(again2, "REHEARSAL-9");
  tell(`     the same version once more, typed, in ${Math.round((Date.now() - again3) / 1000)} s, with no new link`);
} catch (error) {
  // What failed may quote the link, and with it its code.
  console.log(`FAIL ${error.stack}`.replace(/pair#[\w-]+/g, "pair#(cut)"));
  if (page) {
    console.log(`the page showed: ${await page.evaluate(() => [...document.querySelectorAll("flt-semantics-host")].map((el) => el.innerText).join("\n")).catch(String)}`);
    await page.screenshot({ path: join(lab, "page.png") }).catch(() => {});
  }
  process.exitCode = 1;
} finally {
  await browser.close();
}
