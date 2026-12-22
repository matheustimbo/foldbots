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

const answers = (page) => page.evaluate(() => window.mock.service.received("answerBotRequest").map((c) => `${c.requestId} ${c.reply.answer}`));
const asks = (page, id, command) =>
  page.evaluate(
    ([id, command]) => window.mock.service.ask(window.mock.request(id, "bot-bento", new Date().toISOString(), { kind: "runCommand", command, directory: null, destination: [] })),
    [id, command],
  );
const button = (page, name) => page.getByRole("log").getByRole("button", { name, exact: true });
const middle = async (locator) => {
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
        await button(page, "Aprovar").nth(1).waitFor();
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
        // At this height the second letter fits while it is still being read, and not after.
        for (const tall of [780, 844, 900]) {
          const page = await anyPage(width, tall);
          await page.goto(`${base}?scenario=busy#/c/channel-bot-vega`);
          await button(page, "Dispensar a pergunta").waitFor();
          await steady(page);
          await page.evaluate(() => window.mock.service.ask(window.mock.request("request-more", "bot-vega", new Date().toISOString(), { kind: "questions", questions: [{ header: "", prompt: "Guardo?", options: [], multiple: false, ownWords: true, required: true }] })));
          await button(page, "Dispensar a pergunta").nth(1).waitFor();
          await steady(page);
          const [gap, sign] = [await page.getByRole("log").evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight), await page.locator(".news").count()];
          add(`${width} x ${tall}: a second question is on screen or announced`, gap <= 32 || sign === 1, true);
          await page.context().close();
        }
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
  await Promise.all(jobs.map((job) => job().catch((error) => add("runs to its end", error.message.slice(0, 200), null))));
  return checks.sort((a, b) => a.label.localeCompare(b.label));
}
