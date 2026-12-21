#!/usr/bin/env node
// The visual check: serves the mock build, captures every screen and state at 390 x 844 and
// 1440 x 900, measures the layout against the tokens, and walks it by keyboard.
// Usage: pnpm build:mock && node scripts/capture.mjs <out dir> [chromium path]
// Writes PNGs and measures.json to <out dir>. Never writes inside the repository.
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";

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
    return context.newPage();
  };
  const shot = async (p, name) => {
    await p.evaluate(() => document.fonts.ready);
    await p.screenshot({ path: join(out, `${name}.png`) });
  };
  const box = (p, selector) => p.locator(selector).first().boundingBox();
  const style = (p, selector, property) => p.locator(selector).first().evaluate((el, prop) => getComputedStyle(el)[prop], property);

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
  await phone.getByText("Bento pede sua resposta").waitFor();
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
  await phone.getByRole("dialog").getByRole("button", { name: "Aprovar" }).click();
  await phone.getByText("Você aprovou").waitFor();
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
  await desk.getByText("Bento pede sua resposta").waitFor();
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

  await desk.getByRole("region", { name: "Posso enviar a correção de HEIC?" }).getByRole("button", { name: "Negar" }).click();
  await desk.getByText("Você negou").waitFor();
  await desk.getByRole("log").getByText(/^Tudo bem, não envio\. A correção fica no branch até você decidir\.$/).waitFor();
  await shot(desk, "desktop-02-denied-streamed");

  await desk.getByRole("button", { name: "Abrir conversa com Coral" }).click();
  await desk.getByRole("heading", { level: 1, name: "Coral" }).waitFor();
  await shot(desk, "desktop-03-other-conversation");

  await desk.goto(`${base}?scenario=ordinary`);
  await desk.getByRole("heading", { level: 1, name: "Bento" }).waitFor();
  await shot(desk, "desktop-04-ordinary");

  // Reduced motion: the sheet does not slide.
  const still = await page(390, 844, { reducedMotion: "reduce" });
  await still.goto(`${base}#/c/channel-bot-bento`);
  await still.getByRole("button", { name: "Ver respostas" }).click();
  checks.push({ label: "reduced motion: sheet animation", actual: await style(still, ".sheet-body", "animationName"), expected: "none" });
  await still.context().close();
} finally {
  await browser.close();
  process.kill(-server.pid, "SIGTERM");
}

writeFileSync(join(out, "measures.json"), JSON.stringify({ checks, measures }, null, 2));
for (const c of checks) {
  const ok = c.ok ?? String(c.actual) === String(c.expected);
  console.log(`${ok ? "ok  " : "DIFF"} ${c.label}: ${JSON.stringify(c.actual)} (expected ${JSON.stringify(c.expected)})`);
}
