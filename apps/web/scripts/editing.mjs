// The states of the design of editing, pausing and removing a bot, by the design's own names: the address of each in
// the mock build, and what brings the page to it. After them, those that the contract brings and the design does not draw.
import { pressSeen } from "./designed.mjs";
const press = (page, name) => page.getByRole("button", { name }).first().click();
const says = (page, text) => page.getByText(text).first().waitFor();
const service = (page, does, arg) => page.evaluate(does, arg);
const talk = (bot) => `#/c/channel-bot-${bot}`;
const edit = (bot) => `#/bot/bot-${bot}`;
/** A question is answered only this long after it was asked (ui/second-press.ts), in ms. */
const ARMED = 700;

const FOLDER = /^Pasta no computador/;
const REMOVE = /^Remover .?(Vega|Íris)/;
const read = (page) => page.getByRole("button", { name: FOLDER }).waitFor();
const editing = (name, query, bot, ready) => ({
  name,
  query,
  hash: edit(bot),
  ready: async (page) => {
    await read(page);
    await ready?.(page);
  },
});
const job = (page, text) => page.getByRole("textbox", { name: /^Função/ }).fill(text);
const save = (page) => press(page, "Salvar");
/** The bot is given another folder of the owner's, through its page. */
async function moves(page, ...path) {
  await press(page, FOLDER);
  await press(page, "Trocar a pasta");
  await page.locator("#folder-path").fill(path.join("/"));
  await press(page, /^Usar/);
  await says(page, /^Voltar para a pasta antiga|vai esquecer o que vocês conversaram/);
}
const FREE = "scenario=busy&idle=iris";
const writes = async (page, text) => {
  await page.locator(".composer textarea").fill(text);
  await page.keyboard.press("Enter");
  await says(page, /mensagens esperando, o máximo\./);
  await page.locator(".toast").waitFor({ state: "hidden" }); // it stands over the sentence for a while
};
const menuOf = (bot) => async (page) => {
  await page.locator(`.home [data-channel="channel-bot-${bot}"]`).dispatchEvent("contextmenu");
  await page.getByRole("dialog").waitFor();
};
const removal = async (page) => {
  await press(page, /^Remover/);
  await page.locator(".what-goes").waitFor();
};

export const editings = [
  { name: "atalho", query: "scenario=busy", ready: menuOf("kiko") },
  { name: "conversa-lapis", query: "scenario=busy", hash: talk("coral") },
  editing("editar", FREE, "iris"),
  editing("editar-mudou", FREE, "iris", async (page) => {
    await job(page, "Revisão final");
    await page.locator(".page h1").focus();
  }),
  editing("editar-trabalhando", "scenario=busy", "vega", (page) => press(page, FOLDER)),
  editing("editar-pasta", FREE, "iris", (page) => moves(page, "Documentos", "Contratos")),
  editing("editar-pasta-confirma", FREE, "iris", async (page) => {
    await moves(page, "Documentos", "Contratos");
    await pressSeen(page, "Salvar");
    await page.getByRole("button", { name: "Confirmar: trocar a pasta" }).waitFor();
  }),
  editing("editar-longo", `${FREE}&long`, "iris"),
  editing("pausado", "scenario=busy&paused=vega", "vega"),
  { name: "pausado-conversa", query: "scenario=busy&paused=vega", hash: talk("vega"), ready: (page) => says(page, /^Em pausa\. O que/) },
  editing("remover-bot", "scenario=busy", "vega", removal),
  editing("remover-confirma", "scenario=busy", "vega", async (page) => {
    await removal(page);
    await press(page, REMOVE);
    await page.getByRole("button", { name: "Confirmar: remover" }).waitFor();
  }),
  editing("removido", "scenario=busy", "vega", async (page) => {
    await removal(page);
    await press(page, REMOVE);
    await page.waitForTimeout(ARMED);
    await press(page, "Confirmar: remover");
    await says(page, /saiu\. A conversa ficou para leitura\.$/);
  }),
  { name: "removido-conversa", query: "scenario=busy&removed=vega", hash: talk("vega"), ready: (page) => says(page, /saiu do app hoje\./) },
  { name: "fila-cheia", query: "scenario=busy&paused=vega&waiting=vega", hash: talk("vega"), ready: (page) => writes(page, "E as legendas da sala 3?") },
  { name: "fila-sem-contato", query: `${FREE}&computerAway&waiting=iris`, hash: talk("iris"), ready: (page) => writes(page, "Revise também o texto da entrada") },
  { name: "sem-pasta", query: "scenario=busy&folderGone=kiko", ready: (page) => says(page, "Sem pasta no computador") },
  { name: "sem-pasta-conversa", query: "scenario=busy&folderGone=kiko", hash: talk("kiko"), ready: (page) => page.locator(".log .folder-trail").waitFor() },
  { name: "sem-resposta", query: "scenario=busy&asked=3", hash: talk("coral"), ready: (page) => says(page, /ainda não respondeu\.$/) },
  editing("av-proprio", "scenario=busy&devices=blue&this=blue&placed=1", "nuno", (page) => press(page, FOLDER)),

  // Not drawn
  { name: "x-silent-row", query: "scenario=busy&asked=3", ready: (page) => says(page, "Ainda sem resposta") },
  { name: "x-removed-menu", query: "scenario=busy&removed=vega", ready: menuOf("vega") },
  { name: "x-older-removed", query: "scenario=busy&removed=vega,iris,kiko", ready: (page) => page.getByRole("button", { name: "Ver mensagens anteriores" }).scrollIntoViewIfNeeded() },
  { name: "x-only-pause", query: "scenario=busy&abilities=pauseBots", ready: menuOf("kiko") },
  { name: "x-only-remove", query: "scenario=busy&abilities=removeBots", hash: edit("kiko"), ready: (page) => press(page, /^Remover/) },
  editing("x-only-edit", "scenario=busy&abilities=makeBots,editBots", "pipa", (page) => press(page, FOLDER)),
  { name: "x-in-file", query: "scenario=busy&inFile=kiko", ready: menuOf("kiko") },
  { name: "x-no-abilities", query: "scenario=busy&abilities=none", hash: talk("coral") },
  { name: "x-version-4", query: "scenario=busy&version=4", hash: talk("coral") },
  {
    name: "x-settings-unread",
    query: "scenario=busy",
    ready: async (page) => {
      await service(page, () => globalThis.mock.service.refuseNext("computerUnreachable", "readBotSettings"));
      await menuOf("kiko")(page);
      await press(page, "Editar");
      await page.getByRole("button", { name: "Tentar de novo" }).waitFor();
    },
  },
  editing("x-saving", FREE, "iris", async (page) => {
    await service(page, () => globalThis.mock.service.hold("editBot"));
    await job(page, "Revisão final");
    await save(page);
    await page.getByRole("button", { name: "Salvando" }).waitFor();
  }),
  editing("x-not-saved", FREE, "iris", async (page) => {
    await service(page, () => globalThis.mock.service.refuseNext("computerUnreachable", "editBot"));
    await job(page, "Revisão final");
    await save(page);
    await says(page, /^Nada mudou\. O que você preencheu continua aqui\./);
  }),
  editing("x-folder-refused", FREE, "iris", async (page) => {
    await service(page, () => globalThis.mock.service.refuseNext("folderRefused", "editBot", { folderProblem: "othersCanWrite" }));
    await moves(page, "Documentos", "Contratos");
    await pressSeen(page, "Salvar");
    await page.waitForTimeout(ARMED);
    await press(page, "Confirmar: trocar a pasta");
    await says(page, /^Outras pessoas deste computador/);
  }),
  editing("x-not-removed", FREE, "iris", async (page) => {
    await service(page, () => globalThis.mock.service.refuseNext("computerUnreachable", "removeBot"));
    await removal(page);
    await press(page, REMOVE);
    await page.waitForTimeout(ARMED);
    await press(page, "Confirmar: remover");
    await says(page, /^Nada foi removido/);
  }),
  editing("x-not-known-yet", FREE, "iris", async (page) => {
    await service(page, () => globalThis.mock.service.hold("editBot"));
    await job(page, "Revisão final");
    await save(page);
    await page.getByRole("button", { name: "Salvando" }).waitFor();
    await service(page, () => globalThis.mock.service.dropConnections());
    await says(page, /^A conexão caiu antes da resposta\./);
  }),
  editing("x-set-aside", FREE, "iris", async (page) => {
    await press(page, /^Modelo/);
    await page.getByRole("radio", { name: /^Sonnet 5\.6/ }).check();
    await job(page, "Revisão final");
    await service(page, () => globalThis.mock.service.emit({ type: "botActivityChanged", botId: "bot-iris", activity: "working" }));
    await says(page, /^O que você escolheu aqui fica de lado/);
  }),
  editing("x-confirm-discard", FREE, "iris", async (page) => {
    await job(page, "Revisão final");
    await page.waitForTimeout(ARMED);
    await press(page, "Descartar");
    await page.getByRole("button", { name: "Confirmar: descartar" }).waitFor();
  }),
  { name: "x-full-paused-away", query: "scenario=busy&paused=vega&computerAway&waiting=vega", hash: talk("vega"), ready: (page) => writes(page, "E as legendas da sala 3?") },
  { name: "x-full-no-folder", query: "scenario=busy&folderGone=kiko&waiting=kiko", hash: talk("kiko"), ready: (page) => writes(page, "E as legendas da sala 3?") },
  {
    name: "x-removed-unsent",
    query: FREE,
    hash: talk("iris"),
    ready: async (page) => {
      await page.locator(".composer textarea").fill("Revise também o texto da entrada, e me diga o que mudou na sala 3");
      await service(page, () => globalThis.mock.service.removeBot("bot-iris"));
      await says(page, "Você escreveu isto e não enviou:");
    },
  },
];
