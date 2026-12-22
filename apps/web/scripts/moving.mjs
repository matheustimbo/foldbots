// Letters that move under the pointer, in a real browser: a click where a button was a moment ago
// answers nothing the owner did not mean, and what arrives below an open letter is only announced.
import { setTimeout as wait } from "node:timers/promises";

/** Until the letters stand still long enough for a click on them to count. */
export const steady = (page) => page.waitForFunction(() => document.querySelector("[role=log]") !== null && document.querySelector("[data-moved]") === null);

/** Presses an answer of a letter, once its buttons work. */
export async function press(page, locator) {
  await locator.waitFor();
  await steady(page);
  await locator.click();
}

/** Opens a request that arrived closed, as the owner does. The newest, or the one that says `title`. */
export async function unfold(page, title) {
  const closed = page.locator(".letter-closed");
  await closed.last().waitFor({ state: "attached" });
  await steady(page);
  const sign = page.locator(".news");
  if (await sign.count()) await sign.click();
  await press(page, (title === undefined ? closed : closed.filter({ hasText: title })).last().getByRole("button"));
}

const answers = (page) => page.evaluate(() => window.mock.service.received("answerBotRequest").map((c) => `${c.requestId} ${c.reply.answer}`));
const asks = (page, id, command) =>
  page.evaluate(
    ([id, command]) => window.mock.service.ask(window.mock.request(id, "bot-bento", new Date().toISOString(), { kind: "runCommand", command, directory: null, destination: [] })),
    [id, command],
  );
const button = (page, name) => page.getByRole("log").getByRole("button", { name, exact: true });
/** Where the middle of it is. A click there with the mouse goes at once: `click` would wait for a button that says it waits. */
export const middle = async (locator) => {
  const { x, y, width, height } = await locator.boundingBox();
  return [x + width / 2, y + height / 2];
};
/** The same place in the window, whatever is there now. */
const again = (page, at) => page.mouse.click(...at);

/** `anyPage(width, height)` opens a page of its own context. Returns checks for the report. */
export async function movingLetters(anyPage, base) {
  const checks = [];
  const add = (label, actual, expected) => checks.push({ label: `moving letters: ${label}`, actual, expected });
  const open = async (width, height, scenario) => {
    const page = await anyPage(width, height);
    await page.goto(`${base}?scenario=${scenario}#/c/channel-bot-bento`);
    await page.locator(".answer-approves:enabled").first().waitFor();
    await page.evaluate(() => document.fonts.ready);
    await steady(page);
    return page;
  };
  const jobs = [[390, 844], [1440, 900]].flatMap(([width, height]) => {
    const at = `${width} x ${height}`;
    return [
      async () => {
        const page = await open(width, height, "away");
        const spot = await middle(button(page, "Aprovar"));
        await asks(page, "request-force", "git push --force");
        await page.locator(".letter-closed").waitFor();
        await wait(200);
        const now = await middle(button(page, "Aprovar").first());
        add(`${at}: a request that arrives leaves the open letter where it was`, now.map((n, i) => Math.abs(n - spot[i]) <= 1), [true, true]);
        await again(page, spot);
        await wait(300);
        add(`${at}: a click where Aprovar was, 200 ms after another request arrived, does not approve that one`, (await answers(page)).filter((a) => a.startsWith("request-force")), []);
        await page.context().close();
      },
      async () => {
        const page = await open(width, height, "away");
        await asks(page, "request-force", "git push --force");
        const sign = page.getByRole("button", { name: "Chegou outro pedido" });
        add(`${at}: what arrived below is announced`, await sign.waitFor({ timeout: 2000 }).then(() => true, () => false), true);
        if (await sign.count()) {
          await sign.click();
          await steady(page);
          add(`${at}: the sign goes there, and is gone`, [await page.getByRole("log").evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight <= 32), await sign.count()], [true, 0]);
        }
        await page.context().close();
      },
      async () => {
        // At some of these heights there is room for one letter and not for the line of another.
        for (const tall of [780, 844, 900]) {
          const page = await anyPage(width, tall);
          await page.goto(`${base}?scenario=busy#/c/channel-bot-vega`);
          await button(page, "Dispensar a pergunta").waitFor();
          await steady(page);
          await page.evaluate(() => window.mock.service.ask(window.mock.request("request-more", "bot-vega", new Date().toISOString(), { kind: "questions", questions: [{ header: "", prompt: "Guardo?", options: [], multiple: false, ownWords: true, required: true }] })));
          await page.locator(".letter-closed").waitFor({ state: "attached" });
          await steady(page);
          const [gap, sign] = [await page.getByRole("log").evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight), await page.locator(".news").count()];
          add(`${width} x ${tall}: a second question is on screen or announced`, gap <= 32 || sign === 1, true);
          await page.context().close();
        }
      },
      ...["another device", "the owner"].flatMap((who) => [0, 1, 2].map((nth) => async () => {
        // Three letters open, in a window with room for one. The one on screen goes, and the others are not to
        // come to where the pointer is with their answers.
        const page = await anyPage(width, 640);
        await page.goto(`${base}?scenario=pair`);
        await page.waitForFunction(() => window.mock !== undefined);
        await asks(page, "request-force", "git push --force");
        await page.evaluate(() => (location.hash = "#/c/channel-bot-bento"));
        await button(page, "Negar").nth(2).waitFor();
        await page.evaluate(() => document.fonts.ready);
        await page.getByRole("log").evaluate((log, nth) => {
          log.scrollTop += log.querySelectorAll("[data-asks]")[nth].getBoundingClientRect().bottom - log.getBoundingClientRect().bottom;
        }, nth);
        await wait(100);
        await steady(page);
        const id = await page.locator("[data-asks]").nth(nth).getAttribute("data-asks");
        const spots = [];
        for (const name of ["Negar", "Cancelar a tarefa"]) spots.push(await middle(button(page, name).nth(nth)));
        if (who === "the owner") await button(page, "Negar").nth(nth).click();
        else await page.evaluate((id) => window.mock.service.resolve(id, { by: "client", clientId: "client-of-the-phone", answer: "deny" }), id);
        await page.locator(".request-ended").waitFor({ state: "attached" });
        await wait(1500);
        for (const spot of spots) await again(page, spot);
        await wait(200);
        add(`${width} wide: answered by ${who}, request ${nth + 1} of 3 leaves no other under a later click`, (await answers(page)).filter((a) => !a.startsWith(id)), []);
        await page.context().close();
      })),
      async () => {
        // The browser says a scroll a frame late: here, that of the log's own move, after the letter grew.
        const page = await open(width, height, "away");
        const [short, moved] = await page.getByRole("log").evaluate(async (log) => {
          log.querySelector(".request-detail p").style.paddingBottom = "60px";
          log.dispatchEvent(new Event("scroll"));
          await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
          return [log.scrollHeight - log.scrollTop - log.clientHeight, log.dataset.moved !== undefined];
        });
        add(`${at}: a letter that grows as a late scroll event comes stays whole on screen, and is held`, [short <= 32, moved], [true, true]);
        await page.context().close();
      },
      ...["Negar", "Cancelar a tarefa"].map((name) => async () => {
        const page = await open(width, height, "pair");
        const last = button(page, name).last();
        await last.scrollIntoViewIfNeeded();
        await steady(page);
        const spot = await middle(last);
        await page.mouse.dblclick(...spot, { delay: 30 });
        await wait(200);
        await again(page, spot);
        await wait(300);
        add(`${at}: a double click on ${name}, and one more, answer one request`, (await answers(page)).length, 1);
        await page.context().close();
      }),
      async () => {
        const page = await open(width, height, "pair");
        await page.getByRole("log").evaluate((log) => (log.scrollTop = log.scrollHeight));
        await steady(page);
        const spots = await Promise.all((await button(page, "Negar").all()).map(middle));
        await page.evaluate(() => window.mock.service.resolve("request-tags-push", { by: "client", clientId: "client-of-the-phone", answer: "deny" }));
        await page.locator(".request-ended").waitFor();
        for (const spot of spots) if (spot[1] > 0 && spot[1] < height) await again(page, spot);
        await wait(300);
        add(`${at}: a request answered on another device moves no answer under a click`, await answers(page), []);
        await steady(page);
        await button(page, "Negar").click();
        await wait(100);
        add(`${at}: a moment later the click counts`, (await answers(page)).length, 1);
        await page.context().close();
      },
    ];
  });
  jobs.push(...shortConversations(anyPage, base, add));
  await Promise.all(jobs.map((job) => job().catch((error) => add("runs to its end", error.message.slice(0, 200), null))));
  return checks.sort((a, b) => a.label.localeCompare(b.label));
}

/** The bot of a conversation of one message asks to run a command. */
const runs = (page, id, command) =>
  page.evaluate(([id, command]) => window.mock.service.ask(window.mock.request(id, "bot-kiko", new Date().toISOString(), { kind: "runCommand", command, directory: null, destination: [] })), [id, command]);
/** From the list: that conversation, opened with one request in it. */
async function openShort(page) {
  await page.waitForFunction(() => window.mock !== undefined);
  await runs(page, "request-list", "ls -la");
  await page.evaluate(() => (location.hash = "#/c/channel-bot-kiko"));
  await page.locator(".answer-approves:enabled").first().waitFor();
}
/** The same, with one more that arrived since. */
export async function arrivesInShort(page) {
  await openShort(page);
  await steady(page);
  await runs(page, "request-remove", "rm -rf ~/projetos/lume/tiles");
  await page.locator(".letter-closed").waitFor({ state: "attached" });
}

/**
 * A conversation that does not fill the screen, with one request open in it. There is nothing to scroll, so
 * the space around the letters is what must keep the open one in its place.
 */
function shortConversations(anyPage, base, add) {
  const newer = (page) => runs(page, "request-remove", "rm -rf ~/projetos/lume/tiles");
  const open = async (width, height) => {
    const page = await anyPage(width, height);
    await page.goto(`${base}?scenario=busy`);
    await openShort(page);
    await page.evaluate(() => document.fonts.ready);
    await steady(page);
    return page;
  };
  const arrived = (page) => page.waitForFunction(() => document.querySelectorAll(".letter.request-card").length === 2);
  const places = async (page) => Promise.all(["Aprovar", "Negar", "Cancelar a tarefa"].map(async (name) => (await middle(button(page, name).first())).map(Math.round)));
  const near = (a, b) => a.every((at, i) => at.every((n, j) => Math.abs(n - b[i][j]) <= 1));

  return [[1920, 1080], [1440, 900], [1024, 768], [720, 844], [390, 844]].flatMap(([width, height]) => {
    const at = `short conversation, ${width} x ${height}`;
    return [
      ...[200, 1500].map((ms) => async () => {
        const page = await open(width, height);
        const before = await places(page);
        const spot = await middle(button(page, "Aprovar"));
        await newer(page);
        await arrived(page);
        await wait(ms);
        add(`${at}: ${ms} ms after a request arrives, the open one is where it was`, near(await places(page), before), true);
        add(`${at}: ${ms} ms after, the new one shows no answer`, await button(page, "Aprovar").count(), 1);
        await again(page, spot);
        await wait(200);
        add(`${at}: a click where Aprovar was, ${ms} ms after`, await answers(page), ms < 1000 ? [] : ["request-list approveOnce"]);
        await page.context().close();
      }),
      async () => {
        const page = await open(width, height);
        const before = await places(page);
        await newer(page);
        await arrived(page);
        // Messages stand before the letters, and push them down.
        await page.evaluate(() => { for (let i = 0; i < 6; i++) window.mock.service.post("channel-bot-kiko", { kind: "bot", botId: "bot-kiko" }, `Mais uma nota, a ${i + 1}`); });
        await page.getByRole("log").getByText("Mais uma nota, a 6").waitFor({ state: "attached" });
        add(`${at}: messages that arrive leave the open letter where it was`, near(await places(page), before), true);
        await page.evaluate(() => window.mock.service.resolve("request-remove", { by: "withdrawn" }));
        await page.locator(".request-ended").waitFor({ state: "attached" });
        add(`${at}: so does a request that ends`, near(await places(page), before), true);
        await page.context().close();
      },
      async () => {
        const page = await open(width, height);
        await newer(page);
        await arrived(page);
        const sign = page.locator(".news");
        if (await sign.count()) await sign.click();
        await steady(page);
        const opener = page.locator(".letter-closed").getByRole("button");
        add(`${at}: a request that arrived is closed, with one way to open it`, await opener.count(), 1);
        if (await opener.count()) {
          await opener.focus();
          await page.keyboard.press("Enter");
          await button(page, "Negar").nth(1).waitFor();
          // The key again, and a click on the new letter: its buttons are not steady yet.
          await page.keyboard.press("Enter");
          await again(page, await middle(button(page, "Negar").nth(1)));
          add(`${at}: opened by the keyboard, it takes no answer at once`, await answers(page), []);
          await steady(page);
          const shown = await page.locator(".request-card").last().evaluate((el) => el.getBoundingClientRect().bottom <= el.closest(".log").getBoundingClientRect().bottom + 1);
          add(`${at}: and it is on screen`, shown, true);
          await button(page, "Negar").nth(1).click();
          await wait(200);
          add(`${at}: a moment later it does`, await answers(page), ["request-remove deny"]);
        }
        await page.context().close();
      },
    ];
  });
}
