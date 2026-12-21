#!/usr/bin/env node
// The visual check: serves the mock build, captures every screen and state at 390 x 844 and
// 1440 x 900, measures the layout against the tokens, and walks it by keyboard. Then the text bots
// choose: an unbroken run, a very long request, an override, at 390 px, at 200% zoom, and with a
// large default font. Then the approval lock at many window sizes (approval-lock.mjs).
// Usage: pnpm build:mock && node scripts/capture.mjs <out dir> [chromium path]
// Writes PNGs and measures.json to <out dir>. Never writes inside the repository.
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { approvalLock, readWhole } from "./approval-lock.mjs";

const [out, executablePath = "/usr/bin/chromium"] = process.argv.slice(2);
if (!out) throw new Error("usage: capture.mjs <out dir> [chromium path]");
mkdirSync(out, { recursive: true });
const tokens = JSON.parse(readFileSync(new URL("../../../design/tokens.json", import.meta.url), "utf8"));

const port = 4700 + Math.floor(Math.random() * 200);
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
const measures = {};
const checks = [];
const expectEqual = (label, actual, expected) => {
  const ok = Math.abs(actual - expected) < 0.51;
  checks.push({ label, actual, expected, ok });
};

try {
  const page = async (width, height, options = {}) => {
    const context = await browser.newContext({
      viewport: { width, height },
      deviceScaleFactor: 1,
      locale: "pt-BR",
      timezoneId: "America/Sao_Paulo",
      colorScheme: "dark",
      ...options,
    });
    context.setDefaultTimeout(8000); // everything is local: a longer wait is a failure
    return context.newPage();
  };
  const shot = async (p, name) => {
    await p.evaluate(() => document.fonts.ready);
    await p.screenshot({ path: join(out, `${name}.png`) });
  };
  const box = (p, selector) => p.locator(selector).first().boundingBox();
  const style = (p, selector, property) => p.locator(selector).first().evaluate((el, prop) => getComputedStyle(el)[prop], property);
  /** Every element holding chosen text that leaves its parent's box, and a page that scrolls sideways. */
  const overflows = (p) =>
    p.evaluate(() => {
      const bad = [];
      for (const el of document.querySelectorAll(".said, .wraps")) {
        const r = el.getBoundingClientRect();
        const box = el.parentElement.getBoundingClientRect();
        if (r.width > 0 && (r.right > box.right + 1 || r.left < box.left - 1)) {
          bad.push(`${el.className}: ${Math.round(r.width)} px in ${Math.round(box.width)} px, "${el.textContent.slice(0, 24)}"`);
        }
      }
      // Boxes the app draws must not cover one another: the away notice's text, the pinned avatars.
      const inside = (child, parent) => {
        const c = child.getBoundingClientRect();
        const p = parent.getBoundingClientRect();
        return c.top >= p.top - 1 && c.bottom <= p.bottom + 1;
      };
      for (const text of document.querySelectorAll(".away > span")) {
        if (!inside(text, text.parentElement)) bad.push(`away notice: "${text.textContent}" leaves its box`);
      }
      const avatars = [...document.querySelectorAll(".pinned .avatar")].map((a) => a.getBoundingClientRect());
      for (let i = 1; i < avatars.length; i++) {
        if (avatars[i].left < avatars[i - 1].right - 1) bad.push(`pinned avatars ${i - 1} and ${i} overlap`);
      }
      const page = document.documentElement.scrollWidth;
      if (page > window.innerWidth) bad.push(`the page is ${page} px wide in ${window.innerWidth} px`);
      // The columns, the log, and the sheet scroll; the page and the dialog never do.
      for (const still of [document.documentElement, ...document.querySelectorAll("dialog")]) {
        if (still.scrollHeight > still.clientHeight + 1) bad.push(`${still.tagName} scrolls: ${still.scrollHeight} px in ${still.clientHeight} px`);
      }
      const end = document.querySelector("[role=log]");
      if (end && end.scrollHeight - end.scrollTop - end.clientHeight > 32) bad.push("the log does not open at its end");
      return bad;
    });
  const expectNoOverflow = async (p, label) => checks.push({ label: `${label}: no chosen text leaves its box`, actual: await overflows(p), expected: [] });

  // Phone
  const phone = await page(390, 844);
  await phone.goto(base);
  await phone.getByText("Esperam você").waitFor();
  await shot(phone, "phone-01-home-away");
  const row = await box(phone, ".request-row");
  const balloon = await box(phone, ".request-row-balloon");
  const search = await box(phone, ".search");
  const recentRow = await box(phone, ".recent-row");
  const pinned = await box(phone, ".pinned .avatar");
  measures.phoneHome = { row, balloon, search, recentRow, pinned };
  expectEqual("request row height", row.height, tokens.size.requestRow);
  expectEqual("request balloon starts after the margin", balloon.x - tokens.size.listMargin, tokens.size.requestBalloonStart);
  expectEqual("search height", search.height, tokens.size.searchHeight);
  expectEqual("recent row pitch", recentRow.height, tokens.size.rowPitch);
  expectEqual("pinned avatar on a phone", pinned.width, tokens.avatar.pinnedPhone);
  expectEqual("list margin", row.x, tokens.size.listMargin);
  checks.push({ label: "request name font", actual: await style(phone, ".request-row .fb-text-request-name", "font"), expected: "600 18px / 23.4px Geist, \"Geist Variable\", system-ui, sans-serif" });
  checks.push({ label: "balloon color (peach)", actual: await style(phone, ".request-row-balloon", "backgroundColor"), expected: "rgb(45, 34, 29)" });
  checks.push({
    label: "fonts bundled and loaded",
    actual: await phone.evaluate(() => [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family).join(", ")),
    expected: "Geist Variable, Geist Mono Variable",
  });

  // Keyboard order on the phone home.
  const order = [];
  await phone.keyboard.press("Tab");
  checks.push({ label: "visible focus outline on a button", actual: await phone.evaluate(() => { const s = getComputedStyle(document.activeElement); return `${s.outlineStyle} ${s.outlineWidth} ${s.outlineColor}`; }), expected: "solid 2px rgb(180, 240, 106)" });
  await shot(phone, "phone-02-home-keyboard-focus");
  for (let i = 0; i < 7; i++) {
    order.push(await phone.evaluate(() => document.activeElement?.getAttribute("aria-label") || document.activeElement?.textContent?.trim().slice(0, 40) || document.activeElement?.tagName));
  }
  measures.phoneTabOrder = order;
  await phone.getByRole("searchbox").focus();
  checks.push({ label: "search field shows focus with a lime border", actual: await style(phone, ".search", "borderColor"), expected: "rgb(180, 240, 106)" });

  await phone.goto(`${base}?scenario=ordinary`);
  await phone.getByText("Recentes").waitFor();
  await shot(phone, "phone-03-home-ordinary");

  await phone.goto(`${base}#/c/channel-bot-bento`);
  await phone.getByText(/pede sua resposta/).first().waitFor();
  await shot(phone, "phone-04-conversation-request");
  measures.phoneConversationCard = { balloon: await box(phone, ".request-card-balloon"), card: await box(phone, ".request-card") };
  expectEqual("conversation avatar", (await box(phone, ".message-bot .avatar")).width, tokens.avatar.conversation);
  expectEqual("card balloon starts 64 below the card's top", measures.phoneConversationCard.balloon.y - measures.phoneConversationCard.card.y, tokens.size.requestConversationBalloonTop);

  await phone.getByRole("button", { name: "Ver respostas" }).click();
  const dialog = phone.getByRole("dialog");
  await dialog.waitFor();
  await phone.waitForTimeout(400);
  await shot(phone, "phone-05-sheet");
  const approve = await box(phone, ".sheet .button-primary");
  const deny = await box(phone, ".sheet .button-secondary");
  const sheet = await box(phone, ".sheet-body");
  expectEqual("sheet primary button height", approve.height, tokens.size.primaryButton);
  expectEqual("sheet secondary button height", deny.height, tokens.size.secondaryButton);
  expectEqual("sheet margin", approve.x - sheet.x, tokens.size.sheetMargin);
  expectEqual("sheet button gap", deny.y - (approve.y + approve.height), tokens.size.buttonGap);
  checks.push({ label: "sheet top radius", actual: await style(phone, ".sheet-body", "borderTopLeftRadius"), expected: `${tokens.radius.sheet}px` });
  checks.push({ label: "focus inside the sheet on open", actual: await phone.evaluate(() => Boolean(document.activeElement?.closest("dialog"))), expected: true });
  await phone.keyboard.press("Escape");
  checks.push({ label: "Escape closes the sheet (real dialog)", actual: await dialog.count(), expected: 0 });

  await phone.getByRole("button", { name: "Ver respostas" }).click();
  await phone.getByRole("dialog").getByRole("button", { name: "Aprovar", exact: true }).click();
  await phone.getByText("Você aprovou").waitFor();
  checks.push({
    label: "focus after answering from the sheet",
    actual: await phone.evaluate(() => document.activeElement?.classList[0]),
    expected: "request-ended",
  });
  await phone.getByText(/^Obrigado\. Enviei/).waitFor();
  await phone.waitForTimeout(150);
  await shot(phone, "phone-06-answered-streaming");
  await phone.getByText("Obrigado. Enviei a correção e abri o PR. Estou de olho no CI.").waitFor();
  await shot(phone, "phone-07-answered-streamed");

  await phone.getByRole("textbox", { name: "Mensagem para Bento" }).fill("Pode abrir o PR como rascunho?");
  await phone.keyboard.press("Enter");
  await phone.getByText(/^Certo\./).waitFor();
  await shot(phone, "phone-08-owner-message-streaming");

  // Desktop
  const desk = await page(1440, 900);
  await desk.goto(base);
  await desk.getByText(/pede sua resposta/).first().waitFor();
  await shot(desk, "desktop-01-away-request");
  const list = await box(desk, ".desktop-list");
  const conversation = await box(desk, ".desktop-conversation");
  const panel = await box(desk, ".bot-panel");
  measures.desktop = { list, conversation, panel };
  expectEqual("desktop list width", list.width, tokens.size.desktopList);
  expectEqual("desktop conversation width", conversation.width, tokens.size.desktopConversation);
  expectEqual("desktop panel width", panel.width, tokens.size.desktopPanel);
  expectEqual("pinned avatar on a desktop", (await box(desk, ".pinned .avatar")).width, tokens.avatar.pinnedDesktop);
  expectEqual("panel avatar", (await box(desk, ".bot-panel .avatar")).width, tokens.avatar.panel);
  checks.push({ label: "open conversation's card outlined in lime", actual: await style(desk, ".request-row-balloon[aria-current]", "outlineColor"), expected: "rgb(180, 240, 106)" });

  await desk.getByRole("region", { name: /Posso enviar a correção de HEIC\?/ }).getByRole("button", { name: "Negar", exact: true }).click();
  await desk.getByRole("log").getByText("Você negou").waitFor();
  await desk.getByRole("log").getByText(/^Tudo bem, não envio\. A correção fica no branch até você decidir\.$/).waitFor();
  await shot(desk, "desktop-02-denied-streamed");

  await desk.getByRole("button", { name: "Abrir conversa com Coral" }).click();
  await desk.getByRole("heading", { level: 1, name: "Coral" }).waitFor();
  await shot(desk, "desktop-03-other-conversation");

  await desk.goto(`${base}?scenario=ordinary`);
  await desk.getByRole("heading", { level: 1, name: "Bento" }).waitFor();
  await shot(desk, "desktop-04-ordinary");

  // Every kind of request, a channel with two bots, and a message that stopped.
  const kinds = [
    ["bento", "command", "Aprovar"],
    ["pipa", "change-files", "Aprovar"],
    ["vega", "read-files", "Aprovar"],
    ["iris", "app-permission", "Aprovar"],
    ["musgo", "app-access", "Aprovar"],
    ["coral", "questions", "Enviar resposta"],
    ["tome", "unknown-kind", "Negar"],
  ];
  const ask = await page(390, 844);
  await ask.goto(`${base}?scenario=requests`);
  await ask.getByText("Esperam você").waitFor();
  await shot(ask, "requests-00-home");
  await expectNoOverflow(ask, "requests home 390");
  for (const [bot, kind, answer] of kinds) {
    await ask.goto(`${base}?scenario=requests#/c/channel-bot-${bot}`);
    await ask.getByRole("button", { name: "Ver respostas" }).click();
    await ask.getByRole("dialog").getByRole("button", { name: answer, exact: true }).waitFor();
    await ask.waitForTimeout(300);
    await shot(ask, `requests-phone-${kind}`);
    await expectNoOverflow(ask, `${kind} sheet 390`);
    checks.push({
      label: `${kind}: every answer stays in view on a phone`,
      actual: await ask.locator(".sheet .answers button").evaluateAll((all) => all.every((b) => b.getBoundingClientRect().bottom <= window.innerHeight)),
      expected: true,
    });
    await desk.goto(`${base}?scenario=requests#/c/channel-bot-${bot}`);
    await desk.getByRole("log").getByRole("button", { name: answer, exact: true }).waitFor();
    await shot(desk, `requests-desktop-${kind}`);
    await expectNoOverflow(desk, `${kind} card 1440`);
  }
  checks.push({
    label: "an unknown kind offers no approval",
    actual: await ask.locator(".sheet .answers button").allTextContents(),
    expected: ["Negar", "Negar com um recado", "Cancelar a tarefa"],
  });
  await ask.getByRole("button", { name: "Negar com um recado" }).click();
  await ask.getByRole("textbox", { name: /^Recado para/ }).fill("Me explica antes o que isso faz.");
  await shot(ask, "requests-phone-note");
  await ask.goto(`${base}?scenario=requests#/c/channel-team`);
  await ask.getByText("Vou combinar com a Pipa.").waitFor();
  await shot(ask, "requests-phone-channel");
  await ask.context().close();

  await desk.goto(`${base}?scenario=requests#/c/channel-bot-coral`);
  await desk.getByRole("log").getByRole("button", { name: "Enviar resposta" }).waitFor();
  await readWhole(desk);
  await desk.getByRole("log").getByRole("button", { name: "Enviar resposta" }).click();
  await desk.getByText("Falta responder esta pergunta.").waitFor();
  await shot(desk, "requests-desktop-question-missing");
  await desk.goto(`${base}?scenario=requests#/c/channel-team`);
  await desk.getByText("Vou combinar com a Pipa.").waitFor();
  await shot(desk, "requests-desktop-channel");
  await desk.goto(`${base}?scenario=requests&refuse=notShown#/c/channel-bot-bento`);
  await desk.getByRole("log").getByRole("button", { name: "Aprovar", exact: true }).click();
  await desk.getByRole("log").getByText(/^Sua resposta não foi aceita/).waitFor();
  await shot(desk, "requests-desktop-refused-answer");

  // Reduced motion: the sheet does not slide.
  const still = await page(390, 844, { reducedMotion: "reduce" });
  await still.goto(`${base}#/c/channel-bot-bento`);
  await still.getByRole("button", { name: "Ver respostas" }).click();
  checks.push({ label: "reduced motion: sheet animation", actual: await style(still, ".sheet-body", "animationName"), expected: "none" });
  await still.context().close();

  // Text bots choose, at 390 x 844.
  const hostile = await page(390, 844);
  await hostile.goto(`${base}?scenario=hostile`);
  await hostile.getByText("Esperam você").waitFor();
  await shot(hostile, "hostile-01-home");
  await expectNoOverflow(hostile, "hostile home 390");
  checks.push({
    label: "a name with invisible and control characters shows cleaned",
    actual: await hostile.locator(".pinned .fb-text-pinned-name").first().textContent(),
    expected: "Be nto",
  });
  await hostile.goto(`${base}?scenario=hostile#/c/channel-bot-bento`);
  await hostile.getByRole("log").waitFor();
  await hostile.waitForTimeout(200);
  await shot(hostile, "hostile-02-conversation");
  await expectNoOverflow(hostile, "hostile conversation 390");
  const override = hostile.getByRole("log").locator("p.said", { hasText: "odasivA" });
  checks.push({ label: "an override stays inside its message", actual: await override.evaluate((el) => `${el.dir} ${getComputedStyle(el).unicodeBidi}`), expected: "auto isolate" });
  const card = await box(hostile, ".request-card-balloon");
  checks.push({ label: "card with an unbroken run fits the phone", actual: card.x + card.width <= 390, expected: true });

  // Follow the stream only from the end: scrolled up, the owner stays where they are.
  await hostile.getByRole("button", { name: "Ver respostas" }).click();
  const hostileSheet = hostile.getByRole("dialog");
  await hostileSheet.waitFor();
  await hostile.waitForTimeout(300);
  await shot(hostile, "hostile-03-sheet-unbroken");
  const summary = await hostile.locator(".sheet .request-detail").evaluate((el) => ({ scrollWidth: el.scrollWidth, clientWidth: el.clientWidth }));
  checks.push({ label: "sheet: the unbroken request wraps, no sideways scroll", actual: summary.scrollWidth <= summary.clientWidth, expected: true });
  await expectNoOverflow(hostile, "hostile sheet 390");
  await readWhole(hostile);
  await hostileSheet.getByRole("button", { name: "Aprovar", exact: true }).click();
  // A window short enough for the conversation to scroll.
  await hostile.getByRole("dialog").waitFor({ state: "detached" });
  await hostile.setViewportSize({ width: 390, height: 480 });
  await hostile.getByRole("log").evaluate((log) => (log.scrollTop = 0));
  await hostile.getByText(/^Obrigado\. Enviei a correção e abri o PR\. Estou de olho no CI\.$/).waitFor({ state: "attached" });
  checks.push({ label: "scrolled up, a streamed reply leaves the owner where they are", actual: await hostile.getByRole("log").evaluate((log) => log.scrollTop), expected: 0 });
  await hostile.getByRole("textbox").fill("Pode seguir.");
  await hostile.keyboard.press("Enter");
  await hostile.getByText(/^Certo\. Assim que você responder ao pedido eu sigo com o envio\.$/).waitFor();
  await hostile.waitForTimeout(100);
  checks.push({
    label: "at the end, the log follows the stream",
    actual: await hostile.getByRole("log").evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight <= 32),
    expected: true,
  });
  checks.push({
    label: "a finished reply is read out once",
    actual: await hostile.waitForFunction(() => document.querySelector("p[aria-live=polite]")?.textContent.startsWith("Be nto: Certo."), null, { timeout: 4000 }).then(() => true, () => false),
    expected: true,
  });

  await hostile.setViewportSize({ width: 390, height: 844 });
  // The very long request in the sheet: the whole of it scrolls above the answers, which stay in view.
  await hostile.goto(`${base}?scenario=hostile#/c/channel-bot-coral`);
  await hostile.getByRole("button", { name: "Ver respostas" }).click();
  await hostile.getByRole("dialog").waitFor();
  await hostile.waitForTimeout(300);
  await shot(hostile, "hostile-04-sheet-long");
  const long = await hostile.locator(".sheet .request-detail").evaluate((el) => ({ scrolls: el.scrollHeight > el.clientHeight, style: getComputedStyle(el).overflowY }));
  checks.push({ label: "sheet: a very long request scrolls in its own region", actual: `${long.scrolls} ${long.style}`, expected: "true auto" });
  const approveLong = await box(hostile, ".sheet .button-primary");
  const denyLong = await box(hostile, ".sheet .button-secondary");
  checks.push({ label: "sheet: the answers stay in view below a very long request", actual: denyLong.y + denyLong.height <= 844 && approveLong.y > 0, expected: true });
  await hostile.locator(".sheet .request-detail").focus();
  await hostile.keyboard.press("End");
  await hostile.waitForTimeout(100);
  checks.push({
    label: "sheet: the keyboard reaches the end of the request",
    actual: await hostile.locator(".sheet .request-detail").evaluate((el) => Math.abs(el.scrollHeight - el.clientHeight - el.scrollTop) <= 1),
    expected: true,
  });
  await shot(hostile, "hostile-05-sheet-long-end");
  await hostile.context().close();

  // A refused command shows as failed, and the owner can drop it.
  const refused = await page(390, 844);
  await refused.goto(`${base}?refuse=invalid#/c/channel-bot-coral`);
  await refused.getByRole("textbox").fill("Uma mensagem que o serviço recusa");
  await refused.keyboard.press("Enter");
  await refused.getByText("Não enviada. O serviço não aceitou o conteúdo.").waitFor();
  await shot(refused, "phone-09-refused-message");
  checks.push({ label: "a refused message does not leave the connection retrying", actual: await refused.locator(".connection-banner").count(), expected: 0 });
  await refused.context().close();

  // 200% zoom on a 390 px phone is a 195 px layout viewport at twice the pixels.
  const zoom = await page(195, 422, { deviceScaleFactor: 2 });
  for (const [name, url] of [
    ["zoom-01-home", `${base}?scenario=hostile`],
    ["zoom-02-conversation", `${base}?scenario=hostile#/c/channel-bot-bento`],
  ]) {
    await zoom.goto(url);
    await zoom.getByRole("heading", { level: 1 }).first().waitFor();
    await zoom.waitForTimeout(200);
    await shot(zoom, name);
    await expectNoOverflow(zoom, name);
  }
  await zoom.getByRole("button", { name: "Ver respostas" }).click();
  await zoom.waitForTimeout(300);
  await shot(zoom, "zoom-03-sheet");
  await expectNoOverflow(zoom, "zoom-03-sheet");
  await zoom.context().close();

  // A reader whose default font is 32 px instead of 16: every text size follows.
  const large = await page(390, 844);
  const cdp = await large.context().newCDPSession(large);
  await cdp.send("Page.setFontSizes", { fontSizes: { standard: 32, fixed: 32 } });
  await large.goto(base);
  await large.getByText("Esperam você").waitFor();
  checks.push({ label: "large default font: a request name follows it (18 -> 36 px)", actual: await style(large, ".request-row .fb-text-request-name", "fontSize"), expected: "36px" });
  await shot(large, "large-font-01-home");
  await expectNoOverflow(large, "large-font home");
  const largeRow = await box(large, ".request-row");
  checks.push({ label: "large default font: the request row grows with its text", actual: largeRow.height > tokens.size.requestRow, expected: true });
  await large.goto(`${base}#/c/channel-bot-bento`);
  await large.getByRole("log").waitFor();
  await shot(large, "large-font-02-conversation");
  await expectNoOverflow(large, "large-font conversation");
  await large.getByRole("button", { name: "Ver respostas" }).click();
  await large.waitForTimeout(300);
  await shot(large, "large-font-03-sheet");
  await expectNoOverflow(large, "large-font sheet");
  await large.context().close();

  // Last, and alone: it opens several windows at once.
  checks.push(...(await approvalLock(page, base)));
} finally {
  await browser.close();
  process.kill(-server.pid, "SIGTERM");
}

writeFileSync(join(out, "measures.json"), JSON.stringify({ checks, measures }, null, 2));
let diffs = 0;
for (const c of checks) {
  const ok = c.ok ?? JSON.stringify(c.actual) === JSON.stringify(c.expected);
  if (!ok) diffs++;
  console.log(`${ok ? "ok  " : "DIFF"} ${c.label}: ${JSON.stringify(c.actual)} (expected ${JSON.stringify(c.expected)})`);
}
console.log(`${checks.length - diffs}/${checks.length} checks ok`);
