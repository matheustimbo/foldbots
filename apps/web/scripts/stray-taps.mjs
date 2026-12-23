// Taps that land on what the owner did not see there, on the screens of their devices (ui/still.ts): a notice that comes
// or gives way to the next, a button that moves with the list, a card that shrinks. None may do what cannot be taken
// back. Then that what takes a removal back is in view as it comes, and that a long name keeps off the buttons.
import { setTimeout as wait } from "node:timers/promises";
import { arm, remove } from "./designed.mjs";
import { middle } from "./moving.mjs";

const SIZES = [[390, 844], [1440, 900]];
const AT_ONCE = 6;
/** What a nervous second tap takes, in ms. */
const SECOND = 120;
/** Under the least time of each (`ARM_MS`, `ANSWER_GUARD_MS`), in ms: a tap made later than this on a busy machine is one the owner may have meant. */
const SOON = { removal: 420, other: 900 };
const TRIES = 8;
/** Longer than any press has to wait to count (`ANSWER_GUARD_MS`), in ms. */
const COUNTS = 1300;
const DEVICES = "#/ajustes/aparelhos";

const sent = (page, type) => page.evaluate((of) => window.mock.service.received(of).length, type);
const letIn = (page, name) => page.evaluate((called) => window.mock.service.letIn(called, window.mock.service.devices[0].clientId), name);
const at = (page, [x, y]) => page.evaluate(([left, top]) => document.elementFromPoint(left, top)?.closest("button")?.textContent ?? "", [x, y]);
/** What came with the page was drawn. */
const still = async (page) => {
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await wait(200);
};
const button = (page, name) => page.getByRole("button", { name, exact: true });
const twice = async (page, spot) => {
  await page.mouse.click(...spot);
  await wait(SECOND);
  await page.mouse.click(...spot);
  await wait(300);
};

/** Runs in the page: how long what is under the finger had been as it was when each press began. */
function watch() {
  let was = "";
  let since = 0;
  const look = () => {
    const now = [...document.querySelectorAll(".strip b, .strip-answers button, [data-asks], .after .answers button")].map((el) => `${el.textContent} ${Object.values(el.getBoundingClientRect().toJSON()).join()}`).join("|");
    if (now !== was) [was, since] = [now, performance.now()];
    requestAnimationFrame(look);
  };
  look();
  window.addEventListener("pointerdown", (e) => (window.stoodFor = e.timeStamp - since), true);
}

/** Each: how soon its tap has to come, where, what the owner does, and what it gives. */
const TAPS = [
  ["other", "two taps on \"Fui eu\", with three new devices: one is known", "devices=threeNew", "", async (page) => {
    const mine = button(page, "Fui eu");
    await mine.waitFor();
    await still(page);
    await wait(COUNTS);
    const spot = await middle(mine);
    await twice(page, spot);
    return [await sent(page, "noticeDevice"), await at(page, spot)];
  }, [1, "Fui eu"]],
  ["other", "a tap where the notice of a new device just came: none is known", "devices=four", "", async (page) => {
    await page.locator(".home .row").first().waitFor();
    await still(page);
    await letIn(page, "Aparelho de alguém");
    const mine = button(page, "Fui eu");
    await mine.waitFor();
    await page.mouse.click(...(await middle(mine)));
    await wait(300);
    return [await sent(page, "noticeDevice"), await mine.count()];
  }, [0, 1]],
  ["removal", "a tap on \"Cancelar\" as another device moves the list: nothing is removed", "devices=four", DEVICES, async (page) => {
    await arm(page, "Tablet da cozinha");
    await wait(COUNTS);
    const spot = await middle(button(page, "Cancelar"));
    const ask = page.locator("[data-asks]");
    const before = (await ask.boundingBox()).y;
    await letIn(page, "Aparelho de alguém");
    await page.getByText("Aparelho de alguém").first().waitFor();
    const by = (await ask.boundingBox()).y - before;
    await wait(SECOND);
    // Where the question is now, at the same point or not: the tap comes too soon after it moved.
    const on = /^Confirmar/.test(await at(page, spot)) ? spot : await middle(ask);
    await page.mouse.click(...on);
    await wait(300);
    return [by > 20, await sent(page, "removeDevice"), await ask.count()];
  }, [true, 0, 1]],
  ["other", "two taps on \"Confirmar\" in the card: who is left is not kept", "devices=twelve", DEVICES, async (page) => {
    await remove(page, "Celular do escritório");
    const card = page.locator(".after");
    await card.getByRole("button", { name: /^Remover/ }).last().click();
    await wait(COUNTS);
    const spot = await middle(card.locator("[data-asks]"));
    await twice(page, spot);
    return [await sent(page, "removeDevice"), await card.locator("li").count()];
  }, [2, 1]],
];

/** What takes the question back is wholly in view, for each device, wherever the list was. */
const inView = async (page) => {
  const rows = page.locator(".device-row");
  await rows.first().waitFor();
  const out = [];
  for (let i = 0; i < (await rows.count()); i++) {
    await rows.nth(i).click();
    await page.locator(".device-detail .remove").click();
    const cut = await page.locator(".take-back").evaluate((el) => {
      const [own, view] = [el.getBoundingClientRect(), el.closest(".page-scroll").getBoundingClientRect()];
      return own.top < view.top || own.bottom > view.bottom;
    });
    if (cut) out.push(await rows.nth(i).locator(".row-text > :first-child").textContent());
    await page.locator(".take-back").click();
    await rows.nth(i).click();
  }
  return out;
};

/** In the card, no name goes under a button, asking or not, nor is squeezed beside it to a letter in each line. */
const apart = async (page) => {
  await page.locator(".devices").waitFor();
  const { clientId } = await page.evaluate(() => window.mock.service.devices.find((d) => d.name === "Celular do escritório"));
  await page.evaluate((by) => window.mock.service.letIn("ComputadorDaEquipeDeMontagemDaRecepcao", by), clientId);
  await remove(page, "Celular do escritório");
  const over = () => page.locator(".after li").evaluateAll((all) => all.filter((li) => {
    const name = document.createRange();
    name.selectNodeContents(li.querySelector("b"));
    const [text, act] = [name.getBoundingClientRect(), li.querySelector(".device-actions").getBoundingClientRect()];
    const letters = parseFloat(getComputedStyle(li.querySelector("b")).fontSize);
    return text.width < 4 * letters || text.right > act.left && text.left < act.right && text.bottom > act.top && text.top < act.bottom;
  }).length);
  const rests = await over();
  await page.locator(".after .remove").last().click();
  return [rests, await over(), await page.evaluate(() => document.querySelector(".page-scroll").scrollWidth > document.querySelector(".page-scroll").clientWidth)];
};

/** `anyPage(width, height)` opens a page of its own context. Returns checks for the report. */
export async function strayTaps(anyPage, base) {
  const jobs = [
    ...SIZES.flatMap((size) => TAPS.map(([soon, label, query, hash, does, expected]) => ({ size, soon: SOON[soon], label, query, hash, does, expected }))),
    ...[[320, 568], ...SIZES].map((size) => ({ size, label: "\"Cancelar\" is in view as it comes, for each of twelve devices", query: "devices=twelve", hash: DEVICES, does: inView, expected: [] })),
    ...[16, 32].map((font) => ({ size: [320, 568], font, label: `a font of ${font} px: in the card, a name with no spaces keeps off the buttons, and can be read`, query: "devices=twelve", hash: DEVICES, does: apart, expected: [0, 0, false] })),
  ];
  const checks = [];
  const work = async () => {
    for (let job = jobs.shift(); job !== undefined; job = jobs.shift()) {
      const { size, font, soon = Infinity, tried = 1, label, query, hash, does, expected } = job;
      const page = await anyPage(...size);
      try {
        if (font !== undefined) await (await page.context().newCDPSession(page)).send("Page.setFontSizes", { fontSizes: { standard: font, fixed: font } });
        await page.goto(`${base}?scenario=busy&${query}${hash}`);
        await page.waitForFunction(() => window.mock !== undefined && document.querySelector("h1") !== null);
        await page.evaluate(() => document.fonts.ready);
        await page.evaluate(watch);
        const actual = await does(page);
        if ((await page.evaluate(() => window.stoodFor)) > soon) {
          if (tried === TRIES) throw new Error(`the machine was too slow to tap in time, ${TRIES} times`);
          jobs.push({ ...job, tried: tried + 1 });
          continue;
        }
        checks.push({ label: `${size.join(" x ")}, ${label}`, actual, expected });
      } catch (error) {
        checks.push({ label: `${size.join(" x ")}, ${label}`, actual: error.message.slice(0, 200), expected });
      } finally {
        await page.context().close();
      }
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  return checks.sort((a, b) => a.label.localeCompare(b.label));
}
