// The states of the design of the pages of a channel, by the design's own names: the address of each in the mock build,
// and what brings the page to it. After them, those that the contract brings and the design does not draw.
import { pressSeen } from "./designed.mjs";

const OFFERED = "abilities=makeBots,existingFolders,channels";
const NEW = "#/novo-canal";
const SITE = "channel-site";
const EDIT = `#/c/${SITE}/editar`;
const query = `scenario=busy&${OFFERED}`;
const press = (page, name) => page.getByRole("button", { name }).first().click();
const says = (page, text) => page.getByText(text).first().waitFor();
/** The page has the service as `mock` a moment after its first words. */
const service = async (page, does, arg) => {
  await page.waitForFunction(() => globalThis.mock !== undefined);
  return page.evaluate(does, arg);
};
const field = (page) => page.getByRole("textbox", { name: /^Nome/ });

const pick = async (page, n) => {
  for (let i = 0; i < n; i++) await page.locator(".member").nth(i).click();
};
const fill = async (page, name, bots) => {
  await field(page).fill(name);
  await pick(page, bots);
};
const asks = async (page) => {
  await press(page, /^Apagar o canal/);
  await page.locator(".goes-stays").waitFor();
};
const refused = (reason) => async (page) => {
  await service(page, (why) => globalThis.mock.service.refuseNext(why, "makeChannel"), reason);
  await fill(page, "abertura", 3);
  await press(page, "Criar canal");
  await page.locator(".not-made").waitFor();
};

export const channels = [
  { name: "canal", query, hash: NEW },
  { name: "canal-metade", query, hash: NEW, ready: (page) => fill(page, "abertura", 3) },
  {
    name: "canal-nome",
    query,
    hash: NEW,
    ready: async (page) => {
      await fill(page, "versao", 3);
      await press(page, "Criar canal");
      await says(page, /Já existe um canal/);
    },
  },
  { name: "canal-cheio", query, hash: NEW, ready: (page) => fill(page, "abertura", 8) },
  {
    name: "canal-poucos",
    query,
    hash: NEW,
    ready: async (page) => {
      await service(page, () => [...document.querySelectorAll(".member input")].map((box) => box.value).filter((id) => id !== "bot-iris").forEach((id) => globalThis.mock.service.removeBot(id)));
      await says(page, "Um canal junta dois bots ou mais.");
    },
  },
  {
    name: "canal-criado",
    query,
    hash: NEW,
    ready: async (page) => {
      await fill(page, "abertura", 3);
      await press(page, "Criar canal");
      await page.locator(".arrived").waitFor();
    },
  },
  { name: "canal-editar", query, hash: EDIT },
  { name: "canal-apagar", query, hash: EDIT, ready: asks },
  {
    name: "canal-apagar-confirma",
    query,
    hash: EDIT,
    ready: async (page) => {
      await asks(page);
      await press(page, /^Apagar .?#site/);
      await page.locator(".channel-actions [data-asks]").waitFor();
    },
  },
  { name: "canais", proto: "lim-canais", query: `${query}&filled=conversations`, hash: NEW },
  {
    name: "mais-canal",
    query,
    ready: async (page) => {
      await press(page, "Novo pedido, bot ou canal");
      await page.getByRole("dialog").waitFor();
    },
  },
  // Not drawn
  { name: "canal-mudou", query, hash: EDIT, ready: (page) => field(page).fill("páginas da mostra") },
  {
    name: "canal-criando",
    query,
    hash: NEW,
    ready: async (page) => {
      await service(page, () => globalThis.mock.service.hold("makeChannel"));
      await fill(page, "abertura", 3);
      await press(page, "Criar canal");
      await page.locator(".page-under").waitFor();
    },
  },
  { name: "canal-recusado", query, hash: NEW, ready: refused("tooMany") },
  { name: "canal-sem-bot", query, hash: NEW, ready: refused("notFound") },
  {
    name: "canal-nao-apagado",
    query,
    hash: EDIT,
    ready: async (page) => {
      await service(page, () => {
        globalThis.mock.service.refuseConnections(true);
        globalThis.mock.service.dropConnections();
      });
      await asks(page);
      await press(page, /^Apagar .?#site/);
      await page.locator(".channel-actions [data-asks]").waitFor();
      await pressSeen(page, "Confirmar: apagar");
      await says(page, /O canal não foi apagado/);
    },
  },
  {
    name: "canal-comprido",
    query: `${query}&long`,
    hash: NEW,
    ready: (page) => fill(page, "legendas e textos das paredes de todas as salas da exposição de inverno, parte 2", 8),
  },
  {
    name: "canal-no-inicio",
    query,
    hash: NEW,
    ready: async (page) => {
      await fill(page, "abertura", 3);
      await press(page, "Criar canal");
      await page.locator(".arrived").waitFor();
      await page.evaluate(() => {
        window.history.replaceState(null, "", "#/");
        window.dispatchEvent(new PopStateEvent("popstate"));
      });
      await page.locator(".row", { hasText: "#abertura" }).scrollIntoViewIfNeeded();
    },
  },
];
