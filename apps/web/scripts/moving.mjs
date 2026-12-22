// Letters that move under the pointer, in a real browser: a click where a button was a moment ago
// answers nothing the owner did not mean, and what arrives below an open letter is only announced.
import { setTimeout as wait } from "node:timers/promises";

/** Until the letters stand still long enough for a click on them to count. */
export const steady = (page) => page.waitForFunction(() => document.querySelector("[role=log]") !== null && document.querySelector("[data-moved]") === null, null, { polling: 50 });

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

/** Asks for the buttons back where they are not armed, as the owner does. In every letter and message on the page. */
export async function rearm(page) {
  const instead = page.locator(".rearm");
  while ((await instead.count()) > 0) {
    const left = await instead.count();
    await steady(page);
    await instead.first().evaluate((el) => el.click()); // the mouse would scroll to it
    await page.waitForFunction((left) => document.querySelectorAll(".rearm").length < left, left, { polling: 50 });
  }
  await steady(page);
}

/** The conversation is open. On a slow machine a letter may come after the one over it was seen, and move it. */
const opened = async (page) => {
  await steady(page);
  await rearm(page);
};
/** The page has drawn what it shows. Then it counts its buttons as seen. */
const drawn = (page) => page.evaluate(async () => { for (let i = 0; i < 4; i++) await new Promise((done) => requestAnimationFrame(done)); });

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

/** A loaded machine took more than the second a check is about: it says nothing, and is done again. */
class Late extends Error {}
/** Call before the presses that are to come within the second. */
const hurries = (page) =>
  page.evaluate(() => {
    window.late = false;
    // The page's own handlers come after this one: it sees the lock as the press finds it.
    window.addEventListener("click", () => (window.late ||= document.querySelector("[data-moved]") === null), true);
  });
/** Call after them. */
const inTime = async (page) => {
  if (await page.evaluate(() => window.late)) throw new Late("a press came after the second, or there was no lock");
};
/** Runs it, again when it was late. A lock that is not there makes it late each time, and that is a failure. */
async function inTheEnd(job, tries = 4) {
  for (let left = tries; ; left--) {
    try {
      return await job();
    } catch (error) {
      if (!(error instanceof Late) || left === 1) throw error;
    }
  }
}

/** `anyPage(width, height)` opens a page of its own context. Returns checks for the report. */
export async function movingLetters(anyPage, base) {
  const checks = [];
  const add = (label, actual, expected) => checks.push({ label: `moving letters: ${label}`, actual, expected });
  const open = async (width, height, scenario) => {
    const page = await anyPage(width, height);
    await page.goto(`${base}?scenario=${scenario}#/c/channel-bot-bento`);
    await page.locator(".answer-approves:enabled").first().waitFor({ state: "attached" });
    await page.evaluate(() => document.fonts.ready);
    await opened(page);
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
      ...["another device", "the owner", "the owner, before the page counts it as still"].flatMap((who) => [0, 1, 2].map((nth) => async () => {
        // Three letters open, in a window with room for one. The one on screen goes, and the others are not to
        // come to where the pointer is with their answers.
        const page = await anyPage(width, 640);
        // A slow machine: the frames the page waits for come long after the owner sees the buttons.
        if (who.includes("before")) await page.addInitScript(() => (window.requestAnimationFrame = (then) => setTimeout(() => then(performance.now()), 60_000)));
        await page.goto(`${base}?scenario=pair`);
        await page.waitForFunction(() => window.mock !== undefined);
        await asks(page, "request-force", "git push --force");
        await page.evaluate(() => (location.hash = "#/c/channel-bot-bento"));
        await page.locator("[data-asks] .answers").nth(2).waitFor();
        await page.evaluate(() => document.fonts.ready);
        await opened(page);
        await page.getByRole("log").evaluate((log, nth) => {
          log.scrollTop += log.querySelectorAll("[data-asks]")[nth].getBoundingClientRect().bottom - log.getBoundingClientRect().bottom;
        }, nth);
        await wait(500);
        // Those over it may lose their buttons to the scroll: when the end of this one is read, its line goes.
        await opened(page);
        const letter = page.locator("[data-asks]").nth(nth);
        const id = await letter.getAttribute("data-asks");
        const spots = [];
        for (const name of ["Negar", "Cancelar a tarefa"]) spots.push(await middle(letter.getByRole("button", { name, exact: true })));
        // With the mouse: `click` waits for frames.
        if (who !== "another device") await again(page, spots[0]);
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
        await hurries(page);
        for (const spot of spots) if (spot[1] > 0 && spot[1] < height) await again(page, spot);
        await inTime(page);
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
  jobs.push(...shortConversations(anyPage, base, add), ...whatStays(anyPage, base, add));
  await Promise.all(jobs.map((job) => inTheEnd(job).catch((error) => add("runs to its end", `${error.message.slice(0, 200)} ${(error.stack.match(/moving.mjs:\d+/g) ?? []).join(" ")}`, null))));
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
  await page.locator(".answer-approves:enabled").first().waitFor({ state: "attached" });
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
    await opened(page);
    return page;
  };
  const arrived = (page) => page.waitForFunction(() => document.querySelectorAll(".letter.request-card").length === 2);
  // Of the first letter, also when its buttons are off.
  const places = (page) =>
    page.locator("[data-asks]").first().evaluate((letter) =>
      ["Aprovar", "Negar", "Cancelar a tarefa"].map((name) => {
        const { x, y, width, height } = [...letter.querySelectorAll("button")].find((el) => el.textContent === name).getBoundingClientRect();
        return [Math.round(x + width / 2), Math.round(y + height / 2)];
      }),
    );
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
        // Within the second, the click goes before anything is measured.
        if (ms < 1000) {
          await hurries(page);
          await again(page, spot);
          await inTime(page);
        }
        add(`${at}: ${ms} ms after a request arrives, the open one is where it was`, near(await places(page), before), true);
        add(`${at}: ${ms} ms after, the new one shows no answer`, await button(page, "Aprovar").count(), 1);
        if (ms > 1000) await again(page, spot);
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
          await button(page, "Negar").last().waitFor();
          await hurries(page);
          // The key again, and a click on the new letter: its buttons are not steady yet.
          await page.keyboard.press("Enter");
          await again(page, await middle(button(page, "Negar").last()));
          await inTime(page);
          add(`${at}: opened by the keyboard, it takes no answer at once`, await answers(page), []);
          await steady(page);
          const shown = await page.locator(".request-card").last().evaluate((el) => el.getBoundingClientRect().bottom <= el.closest(".log").getBoundingClientRect().bottom + 1);
          add(`${at}: and it is on screen`, shown, true);
          await button(page, "Negar").last().click();
          await wait(200);
          add(`${at}: a moment later it does`, await answers(page), ["request-remove deny"]);
        }
        await page.context().close();
      },
    ];
  });
}

/** What is armed and what is not, by the word on it: the letters in order. */
const armed = (page) => page.evaluate(() => [...document.querySelectorAll("[data-asks]")].map((el) => el.querySelector(".rearm") === null));
/** Where each button of the letters is, in px. */
const every = (page) => page.evaluate(() => [...document.querySelectorAll("[data-asks] .answers button:not(.rearm)")].map((el) => { const r = el.getBoundingClientRect(); return [r.left, r.top].map(Math.round); }));

/** What must stay as it was while something else comes, goes or moves. */
function whatStays(anyPage, base, add) {
  const open = async (width, height, commands) => {
    const page = await anyPage(width, height);
    await page.goto(`${base}?scenario=busy`);
    await page.waitForFunction(() => window.mock !== undefined);
    for (const [i, command] of commands.entries()) await runs(page, `request-${i}`, command);
    await page.waitForFunction((n) => document.querySelector(`.row-name`) !== null && window.mock.service.received("readState").length > 0 && n > 0, commands.length);
    await wait(150);
    await page.evaluate(() => (location.hash = "#/c/channel-bot-kiko"));
    await page.waitForFunction((n) => document.querySelectorAll(".answer-approves").length === 2 * n, commands.length);
    await page.evaluate(() => document.fonts.ready);
    await opened(page);
    await drawn(page);
    await page.evaluate(() => document.activeElement.blur()); // the letter with the focus is the one that is held
    return page;
  };
  const blinks = async (page) => {
    await page.evaluate(() => { window.mock.service.refuseConnections(true); window.mock.service.dropConnections(); });
    await page.locator(".connection-banner").waitFor();
    const during = await every(page);
    await page.evaluate(() => window.mock.service.refuseConnections(false));
    await page.locator(".connection-banner").waitFor({ state: "detached" });
    return during;
  };
  const fills = async (page) => {
    await page.evaluate(() => window.mock.service.fill(true));
    await page.getByText("O espaço está cheio.").first().waitFor({ state: "attached" });
    const during = await every(page);
    await page.evaluate(() => window.mock.service.fill(false));
    await page.getByText("O espaço está cheio.").first().waitFor({ state: "detached" });
    return during;
  };
  const leftOver = (page) => page.evaluate(() => { const { marginTop, paddingBottom } = document.querySelector(".column").style; return [marginTop, paddingBottom]; });
  return [
    ...[[390, 844], [412, 915], [1920, 1080]].flatMap(([width, height]) => [["the connection blinks", blinks], ["the space is full and has room again", fills]].flatMap(([what, happens]) => [
      async () => {
        const page = await open(width, height, ["ls -la"]);
        const before = await every(page);
        const during = await happens(page);
        await wait(300);
        const at = `${width} x ${height}: ${what}`;
        add(`${at}: no button moves meanwhile`, during, before);
        add(`${at}: nor after, and it is still armed, with no space left over`, [await every(page), await armed(page), await leftOver(page)], [before, [true], ["", ""]]);
        await page.context().close();
      },
      async () => {
        const page = await open(width, height, ["ls -la", "git push --force"]);
        const before = await every(page);
        await happens(page);
        await wait(300);
        add(`${width} x ${height}: with two letters, ${what}: every button is back, with no space left over`, [await every(page), await leftOver(page)], [before, ["", ""]]);
        add(`${width} x ${height}: with two letters, ${what}: the last is still armed`, (await armed(page)).at(-1), true);
        await page.context().close();
      },
      async () => {
        const page = await open(width, height, ["ls -la"]);
        await runs(page, "request-more", "rm -rf ~/projetos/lume/tiles");
        await page.locator(".letter-closed").waitFor({ state: "attached" });
        await steady(page);
        const before = await every(page);
        const during = await happens(page);
        await wait(300);
        add(`${width} x ${height}: after a request arrived, ${what}: no button moves, and it is still armed`, [during, await every(page), await armed(page)], [before, before, [true]]);
        await page.context().close();
      },
    ])),
    ...[[390, 844], [1440, 900], [1920, 1080]].flatMap(([width, height]) => [
      async () => {
        // With more than fills the log: here only the scroll keeps the letter, and the sign takes room under it.
        const page = await open(width, height, ["ls -la"]);
        await page.evaluate(() => { for (let i = 0; i < 40; i++) window.mock.service.post("channel-bot-kiko", { kind: "bot", botId: "bot-kiko" }, `Mais uma nota, a ${i + 1}`); });
        await page.getByText("Mais uma nota, a 40").waitFor({ state: "attached" });
        await steady(page);
        const before = await every(page);
        await runs(page, "request-more", "rm -rf ~/projetos/lume/tiles");
        await page.locator(".news").waitFor();
        add(`${width} x ${height}: in a long conversation, a request that arrives moves no button, and leaves the letter armed`, [await every(page), await armed(page)], [before, [true]]);
        await page.context().close();
      },
      async () => {
        // Pressed by the page itself, in the very moment the button is there, and in each frame after it.
        const page = await open(width, height, ["ls -la"]);
        await page.evaluate(() => (location.hash = "#/"));
        await page.locator(".conversation").waitFor({ state: "detached" });
        await page.evaluate(() => {
          const press = () => document.querySelectorAll("[data-asks] .answers button:not([disabled])").forEach((el) => el.click());
          const seen = new MutationObserver(press);
          seen.observe(document.body, { childList: true, subtree: true });
          const until = performance.now() + 500;
          const frame = () => { press(); if (performance.now() < until) requestAnimationFrame(frame); else seen.disconnect(); };
          location.hash = "#/c/channel-bot-kiko";
          requestAnimationFrame(frame);
        });
        await page.locator("[data-asks] .answers").waitFor();
        await wait(300);
        add(`${width} x ${height}: a conversation that just opened takes no answer`, await answers(page), []);
        await page.context().close();
      },
      async () => {
        const page = await open(width, height, ["ls -la"]);
        await runs(page, "request-more", "rm -rf ~/projetos/lume/tiles");
        const closed = page.locator(".letter-closed");
        await closed.waitFor({ state: "attached" });
        if (await page.locator(".news").count()) await page.locator(".news").click();
        await steady(page);
        const spot = await middle(closed.getByRole("button"));
        // Another arrives under it, and one more over nothing: the first closed one may be anywhere now.
        await runs(page, "request-last", "ls");
        await page.waitForFunction(() => document.querySelectorAll(".letter-closed").length === 2);
        await hurries(page);
        await again(page, spot);
        await page.evaluate(() => document.querySelectorAll(".letter-closed button").forEach((el) => el.click()));
        await inTime(page);
        await wait(100);
        add(`${width} x ${height}: right after a request arrives, no closed one opens`, await closed.count(), 2);
        await page.context().close();
      },
    ]),
    ...[[1920, 1080], [390, 844]].map(([width, height]) => async () => {
      // The owner types in the form of the third while the second is answered on another device.
      const page = await open(width, height, ["ls -la", "git push --force"]);
      const parts = [1, 2].map((n) => ({ header: "", prompt: `Parte ${n}?`, options: [], multiple: false, ownWords: true, required: false }));
      await page.evaluate((questions) => window.mock.service.ask(window.mock.request("request-form", "bot-kiko", new Date().toISOString(), { kind: "questions", questions })), parts);
      await unfold(page);
      const words = page.locator('[data-asks="request-form"] textarea').first();
      await words.waitFor();
      await steady(page);
      await words.click();
      await page.keyboard.type("antes ");
      const first = await page.locator('[data-asks="request-0"]').evaluate((el) => [el.getBoundingClientRect().top, el.querySelector(".rearm") === null]);
      await page.evaluate(() => window.mock.service.resolve("request-1", { by: "client", clientId: "client-of-the-phone", answer: "deny" }));
      await page.locator(".request-ended").waitFor({ state: "attached" });
      await page.keyboard.type("e depois");
      add(`${width} x ${height}: what is typed in a letter goes on in it when another goes`, [await words.inputValue(), await words.evaluate((el) => el === document.activeElement)], ["antes e depois", true]);
      const now = await page.locator('[data-asks="request-0"]').evaluate((el) => [el.getBoundingClientRect().top, el.querySelector(".rearm") === null]);
      if (Math.abs(now[0] - first[0]) < 1) add(`${width} x ${height}: and a letter that did not move keeps its buttons`, now[1], first[1]);
      await page.context().close();
    }),
    ...[[390, 844], [412, 915], [1440, 900]].map(([width, height]) => async () => {
      // The owner reads higher up. The sign takes them to the end, where a letter has its buttons under the pointer.
      const page = await open(width, height, ["ls -la"]);
      await page.evaluate(() => { for (let i = 0; i < 40; i++) window.mock.service.post("channel-bot-kiko", { kind: "bot", botId: "bot-kiko" }, `Mais uma nota, a ${i + 1}`); });
      await page.getByText("Mais uma nota, a 40").waitFor({ state: "attached" });
      await page.getByRole("log").evaluate((log) => (log.scrollTop -= 900));
      await page.waitForFunction(() => document.querySelector("[data-asks]").getBoundingClientRect().top > window.innerHeight);
      await page.evaluate(() => window.mock.service.post("channel-bot-kiko", { kind: "bot", botId: "bot-kiko" }, "A última nota"));
      const sign = page.locator(".news");
      await sign.waitFor();
      await steady(page);
      // The sign, and then all that came to where it was or near it.
      await page.mouse.click(...(await middle(sign)));
      await page.waitForFunction(() => document.querySelector(".news") === null);
      const spots = await Promise.all(["Aprovar", "Negar", "Cancelar a tarefa"].map((name) => middle(button(page, name))));
      await hurries(page);
      for (const spot of spots) await again(page, spot);
      await inTime(page);
      await wait(100);
      add(`${width} x ${height}: right after the sign took the owner to a letter, no click answers it`, await answers(page), []);
      await press(page, button(page, "Negar"));
      await wait(100);
      add(`${width} x ${height}: a moment later it does, with no more to press`, await answers(page), ["request-0 deny"]);
      await page.context().close();
    }),
    ...[[390, 844], [720, 844], [1440, 900]].map(([width, height]) => async () => {
      // The page hears of a scroll a frame late. One that goes to a closed letter is no scroll away from it.
      const page = await open(width, height, ["ls -la"]);
      await runs(page, "request-more", "rm -rf ~/projetos/lume/tiles");
      const opener = page.locator(".letter-closed button");
      await opener.waitFor({ state: "attached" });
      await steady(page);
      await opener.evaluate((el) => { document.querySelector("[role=log]").scrollTop += 1000; el.click(); });
      const answers = page.locator('[data-asks="request-more"] .answers');
      await answers.waitFor({ state: "attached" });
      await drawn(page);
      add(`${width} x ${height}: a letter opened right after a scroll is shown to its end`, await answers.evaluate((el) => el.getBoundingClientRect().bottom <= el.closest("[role=log]").getBoundingClientRect().bottom), true);
      await page.context().close();
    }),
    async () => {
      // The buttons go, whatever moved them, and one brings them back. It does nothing else, and a second later they work.
      const page = await open(390, 844, ["ls -la"]);
      const refuse = button(page, "Negar");
      await refuse.focus();
      await page.locator(".column").evaluate((el) => (el.style.translate = "0 -54px"));
      await page.keyboard.press("Enter");
      await page.getByText("Os botões saíram do lugar. Nada foi feito.").waitFor();
      const rearm = page.locator(".rearm");
      add("a letter that moved: the key answers nothing, one button stands for all, and has the focus", [await answers(page), await page.locator("[data-asks] .answers").getByRole("button").count(), await rearm.evaluate((el) => el === document.activeElement)], [[], 1, true]);
      // It stands where the button was: the second half of a double press does not reach it.
      await hurries(page);
      await page.keyboard.press("Enter");
      await wait(100);
      await inTime(page);
      add("a letter that moved: right after, not even that one does anything", await rearm.count(), 1);
      await steady(page);
      await page.keyboard.press("Enter");
      await refuse.waitFor();
      await hurries(page);
      add("a letter that moved: with its buttons back, the letter has the focus", await page.evaluate(() => document.activeElement.dataset.asks), "request-0");
      await page.mouse.click(...(await middle(refuse)));
      await inTime(page);
      add("a letter that moved: what brings the buttons back answers nothing, nor does a click right after", await answers(page), []);
      await press(page, refuse);
      await wait(100);
      add("a letter that moved: a second later the button works", await answers(page), ["request-0 deny"]);
      await page.context().close();
    },
  ];
}
