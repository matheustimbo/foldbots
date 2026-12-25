#!/usr/bin/env node
// The owner's part of docs/first-bot.md in headless Chromium: opens the link that `start` printed and
// types the five things, answers what the bot asks, has the bot ask first, and makes another bot in the app,
// against the test that scripts/first-bot.sh runs. scripts/first-bot-model.mjs
// plays the model, and answers by a word of each message. Judged by what the page shows and by what is
// in the bot's folder. scripts/first-bot-rehearsal.sh runs this.
// Usage: node scripts/first-bot.mjs <lab folder> <test folder> <first-bot.sh> [chromium path], with the
// link on standard input: it lets a device in, and a command line is no place for it.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { promisify } from "node:util";
import { chromium } from "playwright-core";
import { press, unfold } from "./moving.mjs";

const [lab, test, script, executablePath = "/usr/bin/chromium"] = process.argv.slice(2);
if (!script) throw new Error("usage: first-bot.mjs <lab folder> <test folder> <first-bot.sh> [chromium path], the link on standard input");
const link = readFileSync(0, "utf8").trim();
const project = join(test, "bots/lia/project");
/** The made-up owner's home, where the app shows folders. The rehearsal makes it. */
const home = process.env.FOLDBOTS_TEST_HOME;
if (!home) throw new Error("this needs FOLDBOTS_TEST_HOME, the made-up home of the rehearsal");
/** For what must happen: a session starts in it, on a loaded machine. */
const WITHIN = 45_000;
/** T3 Code ends a session it can resume after two minutes with nothing to do. */
const IDLE = 125_000;

const began = Date.now();
const tell = (what) => console.log(`${String(Math.round((Date.now() - began) / 1000)).padStart(4)} s  ${what}`);
const command = async (...typed) => (await promisify(execFile)(script, typed, { env: process.env })).stdout;

/** The processes of the bot's session, as the host sees them: those whose home is the bot's. */
const session = () =>
  readdirSync("/proc").filter((pid) => {
    if (!/^\d+$/.test(pid)) return false;
    try {
      return readFileSync(`/proc/${pid}/environ`, "utf8").split("\0").includes(`HOME=${test}/bots/lia/state`);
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

/** The messages on the page, in order: the text of each, and why it was cut if it was. */
const messages = (page) =>
  page.evaluate(() => [...document.querySelectorAll("[data-message]")].map((el) => ({ text: el.querySelector(".message-text")?.textContent ?? "", cut: el.querySelector(".message-stopped")?.textContent ?? null })));
const say = async (page, text) => {
  await page.getByRole("textbox", { name: /^Mensagem para/ }).fill(text);
  await page.keyboard.press("Enter");
};
const answer = (page, words) => until(`the answer "${words}"`, async () => (await messages(page)).find(({ text, cut }) => cut === null && text.includes(words))?.text);
/** Waits until the bot is done, and says what the page called its state since the last time this was asked. */
const rests = async (page, word = /^Terminou$/) => {
  await page.locator(".conversation-header .situation").getByText(word).waitFor();
  const seen = await page.evaluate(() => window.states.splice(0));
  tell(`     its states: ${seen.join(", ")}`);
  return seen;
};

/** The card of what the bot asks, opened as the owner opens it, with the bot waiting. Says what the page said on it. */
const asked = async (page, title) => {
  const card = page.locator(".request-card");
  await card.getByText(title, { exact: true }).waitFor();
  await page.locator(".conversation-header .situation").getByText(/^Espera sua resposta/).waitFor();
  const closed = await card.innerText();
  await unfold(page, title);
  await card.getByRole("group", { name: "Respostas" }).first().waitFor();
  tell(`     a card: "${inLine(closed)}", and opened: "${inLine(await card.innerText())}"`);
  assert.equal(await card.count(), 1, "more than one card");
  return card;
};
/** Waits until no card is left, and what stays in its place says that it was answered, and with what. */
const answered = async (page, title, words) => {
  const ended = page.locator(".request-ended").filter({ hasText: title });
  await ended.getByText("Respondido", { exact: true }).waitFor();
  await page.locator(".request-ended + .message-owner").getByText(words, { exact: true }).last().waitFor();
  assert.equal(await page.locator(".request-card").count(), 0, "the card is still there");
};
const inLine = (text) => text.replace(/\s*\n\s*/g, " | ");
/** What the owner can press on a card, in order: docs/first-bot.md names each. */
const buttons = async (card) => (await card.getByRole("button").allInnerTexts()).map(inLine);

const browser = await chromium.launch({ executablePath, headless: true, env: { HOME: lab, PATH: "/usr/bin:/bin", TMPDIR: lab } });
const device = async (viewport) => {
  const context = await browser.newContext({ viewport, locale: "pt-BR", timezoneId: "America/Sao_Paulo" });
  context.setDefaultTimeout(WITHIN);
  await context.addInitScript(() => {
    window.states = [];
    window.steps = [];
    new MutationObserver(() => {
      const step = [...document.querySelectorAll(".card")].map((card) => card.textContent.match(/Passo \d de 3/)?.[0]).find(Boolean);
      if (step && step !== window.steps.at(-1)) window.steps.push(step);
      const now = document.querySelector(".conversation-header .situation")?.textContent;
      if (now && now !== window.last) window.states.push((window.last = now));
    }).observe(document, { subtree: true, childList: true, characterData: true });
  });
  return context.newPage();
};
const enter = async (page, at) => {
  await page.goto(at);
  assert.equal(await page.getByRole("textbox", { name: "Nome deste aparelho" }).inputValue(), "Chrome no Linux", "the name it proposes");
  await page.getByRole("button", { name: "Entrar", exact: true }).click();
  await page.getByText(/^Pronto\. Este aparelho entrou como /).waitFor();
  await page.locator(".app").waitFor();
};

/** Opens the conversation of the bot called `name`, whichever the page has open and whatever their order. */
const open = (at, name) => at.locator(".row").filter({ hasText: name }).first().click();

let page;
try {
  page = await device({ width: 1280, height: 860 });
  await enter(page, link);
  if (!(await page.getByRole("textbox", { name: /^Mensagem para/ }).isVisible())) await page.locator(".row").first().click();
  await page.locator(".conversation-header .situation").getByText("Livre", { exact: true }).waitFor();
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

  await say(page, "Ask me which colour I like, with your question tool.");
  const question = await asked(page, "Which colour?");
  assert.deepEqual(await buttons(question), ["Red | Like a brick", "Blue | Like the sea", "Responder com suas palavras", "Cancelar a tarefa"]);
  assert.ok(!(await messages(page)).some(({ text }) => text.includes("REHEARSAL-3")), "the bot did not wait for the answer");
  await press(page, question.getByRole("button", { name: /^Blue/ }));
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
  if (!(await phone.locator(".conversation-header").isVisible())) await phone.locator(".row").first().click();
  await answer(phone, "REHEARSAL-6");
  // The first device tells of it, and the owner says that it was them.
  const strip = page.getByRole("region", { name: "Aparelho novo" });
  await strip.getByText(/^.?Chrome no Linux.? entrou$/).waitFor();
  await until("the first device takes the answer", async () => {
    await wait(1500); // a press on what only just came does nothing
    await strip.getByRole("button", { name: "Fui eu", exact: true }).click({ timeout: 1000 }).catch(() => {});
    return (await strip.count()) === 0;
  });
  const stranger = await device({ width: 390, height: 844 });
  await stranger.goto(again);
  await stranger.getByRole("button", { name: "Entrar", exact: true }).click();
  await stranger.getByText("Outro aparelho já entrou com este link.").waitFor();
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
  await page.locator(".connection-banner").waitFor({ state: "detached" });
  await say(page, "Make a file called allowed.txt with a command.");
  const permission = await asked(page, "Posso rodar este comando?");
  assert.equal(await permission.locator(".facts .exact").innerText(), "echo 'My owner said yes' > allowed.txt && wc -c allowed.txt", "the command is not there whole");
  assert.deepEqual(await buttons(permission), ["Aprovar", "Negar", "Negar com um recado", "Cancelar a tarefa"]);
  assert.ok(!existsSync(join(project, "allowed.txt")), "it ran before the owner allowed it");
  await press(page, permission.getByRole("button", { name: "Aprovar", exact: true }));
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
  await phone.getByRole("button", { name: "Novo pedido, bot ou canal" }).click();
  await phone.getByRole("dialog").getByRole("button", { name: /^Novo bot/ }).click();
  await phone.getByRole("textbox", { name: "Nome" }).fill("Nuno");
  await phone.getByRole("textbox", { name: /^Função/ }).fill("Textos");
  await phone.getByRole("button", { name: /^Pasta/ }).click();
  await phone.locator(".rows .row").getByText("Projetos", { exact: true }).waitFor();
  const shown = (await phone.locator(".rows .row").allInnerTexts()).map(inLine);
  assert.ok(!shown.some((name) => /flutter/.test(name)), `the app shows a folder of programs: ${shown.join("; ")}`);
  tell(`8    the app shows these folders of the home: ${shown.join("; ")}`);
  await phone.getByRole("button", { name: "Voltar", exact: true }).click();
  await phone.getByRole("button", { name: "Criar bot", exact: true }).click();
  await phone.getByText(/^\u2068?Nuno\u2069? trabalha em/).waitFor();
  tell("     a bot was made in the app");
  await say(phone, "Make a file called hello.txt that says hello, and count its bytes with a command.");
  await answer(phone, "REHEARSAL-2");
  await rests(phone);
  assert.equal(readFileSync(join(home, "FoldBots/textos/hello.txt"), "utf8"), "Hello from the bot\n");
  assert.equal(pieces(), ranBefore, "something was started again");
  tell("     it answered its first message, and its file is in a new folder of the owner's");

  const all = await messages(page);
  assert.equal(all.filter(({ cut }) => cut !== null).length, 1, "another message was cut");
  await page.screenshot({ path: join(lab, "page.png") });
  tell("all of it is as the page for the owner says");

  // Section 10 of the page: a newer version, with this conversation in it, and then back.
  const answers = async (at, word) => (await messages(at)).filter(({ text, cut }) => cut === null && text.includes(word));
  const isNew = async (at) => (await at.locator('meta[name="rehearsal"]').count()) === 1;
  assert.ok(!(await isNew(page)), "the page is the new one before the update");
  await phone.getByRole("button", { name: "Voltar ao início" }).click();
  await open(phone, "Lia");
  // First by the button, on one device, with the bot in the middle of an answer to the other.
  const BUILD = 1_800_000;
  const conversation = page.url();
  const card = (head) => page.locator(".card").filter({ hasText: new RegExp(`^${head}`) });
  await page.goto(`${new URL(conversation).origin}/#/ajustes/atualizacao`);
  await card("Versão nova").getByText("A sentence of the rehearsal.").waitFor();
  const { offer, change1, more_changes: more } = state();
  assert.deepEqual([change1, more], ["A sentence of the rehearsal.", "0"], "what the offer says that changed");
  tell(`     the page offers the new version: "${inLine(await card("Versão nova").innerText())}"`);
  await page.screenshot({ path: join(lab, "offer.png") });
  const updating = Date.now();
  const yes = page.getByRole("button", { name: "Atualizar", exact: true });
  const sure = page.getByRole("button", { name: "Confirmar: atualizar", exact: true });
  await yes.click();
  await sure.waitFor();
  // The second press counts once the question stood still on screen for long enough, and a loaded machine takes its
  // time to see that. As `when` in central.mjs: press until the page has begun, and ask again if the question went.
  await until("the second press on the button", async () => {
    await wait(1100);
    if ((await card("Atualizando").count()) > 0) return true;
    for (const button of [sure, yes]) {
      if (!(await button.isVisible())) continue;
      await button.click({ timeout: WITHIN / 2 }).catch(() => {});
      break;
    }
    return false;
  }, 2 * WITHIN);
  // An update that failed says so at once: the wait for a step that never comes would be half an hour.
  const step = async (nth) => {
    const failed = card("Não atualizou");
    await card("Atualizando").filter({ hasText: `Passo ${nth} de 3` }).or(failed).first().waitFor({ timeout: BUILD });
    assert.ok(!(await failed.isVisible()), `the update failed before its step ${nth}`);
  };
  await step(2);
  await say(phone, "Tell me a story with no end.");
  await until("the endless story begins", async () => (await messages(phone)).some(({ text }) => text.includes("Part 4 of 5000")));
  await step(3);
  const away = Date.now();
  assert.deepEqual(await page.evaluate(() => window.steps), ["Passo 1 de 3", "Passo 2 de 3", "Passo 3 de 3"]);
  // Nobody loads a page: each does it itself.
  for (const at of [page, phone]) await at.locator('meta[name="rehearsal"]').waitFor({ state: "attached", timeout: BUILD });
  await card("Atualizado").getByText(/^O FoldBots está na versão de /).waitFor();
  const how = await until("the end of the update", () => state().phase === "idle" && state(), BUILD);
  assert.deepEqual([how.last_result, how.last_offer, how.last_run_order, how.running], ["updated", offer, "2", "2"]);
  assert.ok(!Object.values(how).some((value) => value.includes("/")), "the state holds a path");
  tell(`10   updated by the button, in ${Math.round((Date.now() - updating) / 1000)} s, of which everything was stopped for ${Math.round((Date.now() - away) / 1000)} s: "${inLine(await card("Atualizado").innerText())}"`);
  await page.goto(conversation);
  await open(page, "Lia");
  await answer(page, "REHEARSAL-6");
  // The model holds what the bot goes on with until the page shows the bot at work: only then does the service follow it.
  await page.locator(".conversation-header .situation").getByText(/^(Pensando|Trabalhando)$/).waitFor();
  writeFileSync(join(lab, "go-on"), "");
  await answer(page, "REHEARSAL-9");
  const story = await until("the cut story", async () => (await messages(page)).find(({ text, cut }) => cut !== null && text.includes("of 5000")));
  assert.equal(story.cut, "Parou antes de terminar esta mensagem. O serviço parou e começou de novo.");
  // A turn that ended before the new service began to read is no news to it, and the bot is "Livre" then.
  await rests(page, /^(Terminou|Livre)$/);
  tell("     the bot was cut in the middle of an answer, and went on with it by itself in the new version");
  await say(page, "Are you still there, after the update?");
  const remembers = await until("the answer after the update", async () => (await answers(page, "REHEARSAL-7"))[1]);
  assert.doesNotMatch(remembers.text, /I do not know/, "the bot forgot the conversation at the update");
  tell(`     the same device is in, the conversation is there, and the bot remembers: "${remembers.text}"`);
  const toNuno = async (at) => {
    await open(at, "Nuno");
    await answer(at, "REHEARSAL-2");
  };
  await toNuno(page);
  await say(page, "Are you still there?");
  await answer(page, "REHEARSAL-7");
  await rests(page);
  tell("     the bot made in the app is there too, with its conversation, and answers");

  assert.ok((await command("address")).includes(outside), "the update lost the address");

  const link2 = (await command("back", "--yes")).trim().split("\n").at(-1).replace(/^ready: /, "");
  for (const out of [page, phone]) {
    await out.goto(new URL(link2).origin);
    await out.getByText("Este aparelho foi removido.").waitFor();
  }
  const again2 = await device({ width: 1280, height: 860 });
  await enter(again2, link2);
  await open(again2, "Lia");
  // What the update cut goes on here too.
  await answer(again2, "REHEARSAL-9");
  await answer(again2, "REHEARSAL-7");
  assert.equal((await answers(again2, "REHEARSAL-7")).length, 1, "what was said after the update came back too");
  assert.ok(!(await isNew(again2)), "the page is still the new version's");
  await toNuno(again2);
  assert.equal((await answers(again2, "REHEARSAL-7")).length, 0, "what was said after the update to the bot made in the app came back too");
  tell("     back: both devices are out, a new link let one in, and the conversation is as it was at the update");

  const again3 = Date.now();
  await command("update", "--yes");
  await again2.locator('meta[name="rehearsal"]').waitFor({ state: "attached" });
  await open(again2, "Lia");
  await answer(again2, "REHEARSAL-7");
  tell(`     the same version once more, typed, in ${Math.round((Date.now() - again3) / 1000)} s, with no new link`);
} catch (error) {
  // What failed may quote the link, and with it its code.
  console.log(`FAIL ${error.stack}`.replace(/pair#[\w-]+/g, "pair#(cut)"));
  if (page) {
    console.log(`the page showed: ${await page.evaluate(() => document.body.innerText).catch(String)}`);
    await page.screenshot({ path: join(lab, "page.png") }).catch(() => {});
  }
  process.exitCode = 1;
} finally {
  await browser.close();
}
