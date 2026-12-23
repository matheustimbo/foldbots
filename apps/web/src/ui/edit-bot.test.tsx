// A bot that its owner changes, pauses and removes, as they do it: from its row, from its conversation and on its page,
// with what asks for a second press, what waits while it works, and what is there against a service that does less.
import { FolderPath, MessageId, PersonId, Timestamp, type Ability, type Bot, type Message } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { devicesOf } from "../../mock/devices.ts";
import { withPlaced } from "../../mock/making.ts";
import { DUNA, IRIS, KIKO, VEGA, channelOf, scenario } from "../../mock/scenario.ts";
import { BOT_ABILITIES, MockService, OWNER, WAITING_MAX, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { HOLD_MS } from "./RowMenu.tsx";
import { ARM_MS } from "./second-press.ts";

const clients: FoldClient[] = [];
let width = 390;

beforeEach(() => {
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
  vi.stubGlobal("matchMedia", (query: string) => {
    const least = /min-width: (\d+)px/.exec(query)?.[1];
    return { matches: least !== undefined && width >= Number(least), addEventListener: () => {}, removeEventListener: () => {} };
  });
  Element.prototype.scrollIntoView = () => {};
});
afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  window.history.replaceState(null, "", "/");
  fireEvent.blur(window);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const BUSY = scenario("busy");
/** The busy space with one bot as `over` has it. */
const having = (botId: Bot["botId"], over: Partial<Bot>): Partial<MockSeed> => ({ bots: BUSY.bots.map((b) => (b.botId === botId ? { ...b, ...over } : b)) });
const FREE = having(IRIS, { activity: "idle" });
const page = (botId: string) => `#/bot/${botId}`;
const talk = (botId: Bot["botId"]) => `#/c/${channelOf(botId)}`;

interface Opened {
  seed?: Partial<MockSeed>;
  at?: string;
  px?: number;
  service?: MockOptions;
  /** How long a button has to be on screen before a press counts, in ms. */
  guard?: number;
}

async function open({ seed = FREE, at = "#/", px = 390, service: served, guard = 0 }: Opened = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const service = new MockService({ ...BUSY, devices: devicesOf("four", "cel"), ...seed }, { schedule: () => {}, abilities: BOT_ABILITIES, ...served });
  const client = new FoldClient(service.transport, { random: () => 0.5 });
  clients.push(client);
  client.start();
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={botReactions()}>
        <GuardContext value={guard}>
          <App />
        </GuardContext>
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  await settled();
  return { service, client, user: userEvent.setup() };
}

/** The text without the marks that keep each name's direction to itself. */
const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2068\u2069]/g, "").replaceAll("\u00a0", " ").replace(/\s+/g, " ").trim();
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const noButton = (name: string | RegExp) => expect(screen.queryByRole("button", { name })).toBeNull();
const field = (name: string | RegExp) => screen.getByRole<HTMLInputElement>("textbox", { name });
const sees = (text: string) => vi.waitFor(() => expect(plain(document.body.textContent)).toContain(text));
const sees_not = (text: string) => expect(plain(document.body.textContent)).not.toContain(text);
const toast = (text: string) => vi.waitFor(() => expect(plain(document.querySelector(".toast")?.textContent)).toBe(text));
const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const armed = () => act(() => new Promise((resolve) => setTimeout(resolve, ARM_MS + 60)));
const row = (botId: Bot["botId"]) => {
  const found = document.querySelector<HTMLElement>(`.home [data-channel="${channelOf(botId)}"]`);
  if (found === null) throw new Error(`no row of ${botId}`);
  return found;
};
const menuRows = () => within(screen.getByRole("dialog")).getAllByRole("button").map((b) => plain(b.textContent));
/** The name stands between two marks that keep its direction to itself. */
const REMOVE = /^Remover .?Íris/;
const RENAME = "Texto novo";
const rename = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.clear(field(/^Função/));
  await user.type(field(/^Função/), RENAME);
};
describe("the menu of a bot's row", () => {
  it.each([
    ["the right button", (el: HTMLElement) => fireEvent.contextMenu(el)],
    ["the menu key", (el: HTMLElement) => fireEvent.keyDown(el, { key: "ContextMenu" })],
    ["Shift+F10", (el: HTMLElement) => fireEvent.keyDown(el, { key: "F10", shiftKey: true })],
  ])("opens by %s, and gives the focus back to the row", async (_, opens) => {
    const { user } = await open({ px: 1440 });
    opens(row(KIKO));
    expect(menuRows()).toEqual(["Abrir a conversa", "Editar", "Pausar"]);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await vi.waitFor(() => expect(document.activeElement).toBe(row(KIKO)));
  });

  it("opens when a finger holds the row, which is then no press, and not when the list scrolls or the finger leaves", async () => {
    await open();
    const wait = (ms: number) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
    const down = () => fireEvent.pointerDown(row(KIKO), { pointerType: "touch", pointerId: 7 });
    down();
    await wait(HOLD_MS / 3);
    fireEvent.pointerUp(row(KIKO), { pointerId: 7 });
    await wait(HOLD_MS);
    down();
    fireEvent.pointerCancel(row(KIKO), { pointerId: 7 });
    await wait(HOLD_MS + 40);
    expect(screen.queryByRole("dialog")).toBeNull();
    down();
    await wait(HOLD_MS + 40);
    expect(screen.getByRole("dialog")).toBeDefined();
    fireEvent.click(row(KIKO));
    expect(window.location.hash).toBe("#/");
  });

  it("opens the conversation, and the page that edits the bot", async () => {
    const { user } = await open();
    fireEvent.contextMenu(row(KIKO));
    await user.click(button("Abrir a conversa"));
    expect(window.location.hash).toBe(talk(KIKO));
    await user.click(button("Voltar ao início"));
    await vi.waitFor(() => expect(document.querySelector(".home")).not.toBeNull());
    fireEvent.contextMenu(row(KIKO));
    await user.click(button("Editar"));
    expect(window.location.hash).toBe(page(KIKO));
    expect(plain(screen.getByRole("heading", { level: 1 }).textContent)).toBe("Editar Kiko");
  });

  it("pauses with one press and stays in the list, which says so, and then resumes", async () => {
    const { user, service } = await open({ px: 1440 });
    fireEvent.contextMenu(row(KIKO));
    await user.click(button(/^Pausar/));
    await toast("Kiko está em pausa.");
    expect(service.received("pauseBot")).toEqual([{ type: "pauseBot", botId: KIKO }]);
    expect(row(KIKO).textContent).toContain("Em pausa");
    fireEvent.contextMenu(row(KIKO));
    await user.click(button(/^Retomar/));
    await toast("Kiko voltou.");
    expect(row(KIKO).textContent).not.toContain("Em pausa");
  });

  it("says that a bot at work stops now, and that nothing changed when the service refuses", async () => {
    const { user, service } = await open({ seed: {}, px: 1440 });
    await user.click(button(/^Trabalhando/));
    fireEvent.contextMenu(row(IRIS));
    expect(menuRows()).toContain("PausarPara agora. O que já foi feito fica na pasta.");
    service.refuseNext("busy", "pauseBot");
    service.refuseNext("computerUnreachable", "pauseBot");
    service.refuseConnections(true);
    service.dropConnections();
    await settled();
    await user.click(button(/^Pausar/));
    await vi.waitFor(() => expect(plain(document.querySelector(".toast")?.textContent)).toMatch(/^Nada mudou\. /));
  });
});

describe("what the service does not do", () => {
  it.each([
    ["does nothing about bots", { abilities: [] }],
    ["only makes them", { abilities: ["makeBots", "existingFolders"] }],
    ["speaks version 4", { version: 4 }],
  ] as [string, MockOptions][])("shows no way to it when it %s, and no address leads there", async (_, service) => {
    const { user } = await open({ at: page(KIKO), service, px: 1440 });
    await vi.waitFor(() => expect(window.location.hash).toBe("#/"));
    expect(document.querySelector("[data-menu]")).toBeNull();
    expect(fireEvent.contextMenu(row(KIKO))).toBe(true); // the browser's own menu
    fireEvent.keyDown(row(KIKO), { key: "ContextMenu" });
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(row(KIKO));
    noButton(/^Editar/);
    expect(field(/^Mensagem/)).toBeDefined();
  });

  it.each([
    [["pauseBots"], ["Abrir a conversa", "Pausar"], null],
    [["makeBots", "editBots"], ["Abrir a conversa", "Editar"], ["Função", "Pasta no computador", "Modelo"]],
    [["removeBots"], ["Abrir a conversa", "Editar"], ["Remover"]],
  ] as [Ability[], string[], string[] | null][])("with only %j, shows only that", async (abilities, menu, has) => {
    const { user } = await open({ service: { abilities }, px: 1440 });
    fireEvent.contextMenu(row(KIKO));
    expect(menuRows()).toEqual(menu);
    if (has === null) return;
    await user.click(button("Editar"));
    await settled();
    const shown = plain(document.querySelector(".side")?.textContent);
    expect(["Função", "Pasta no computador", "Modelo", "Remover", "Pausar"].filter((part) => shown.includes(part))).toEqual(has);
    // No heading stands over nothing.
    expect(shown.includes("Este bot")).toBe(has.includes("Remover"));
  });

  it("does not edit a bot written in a file, which is still talked to and paused", async () => {
    const { user } = await open({ seed: having(KIKO, { madeInFile: true }), at: `${page(KIKO)}?c=${channelOf(KIKO)}`, px: 1440 });
    await vi.waitFor(() => expect(window.location.hash).toBe(talk(KIKO)));
    noButton(/^Editar/);
    fireEvent.contextMenu(row(KIKO));
    expect(menuRows()).toEqual(["Abrir a conversa", "Pausar"]);
    await user.click(button(/^Pausar/));
    await sees("Em pausa. O que você escrever espera.");
  });
});

describe("the page that edits a bot", () => {
  it("opens from the pencil, saves only what changed, and gives the focus back to the pencil", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    await user.click(button(/^Editar/));
    noButton("Salvar");
    noButton("Descartar");
    await rename(user);
    await user.click(button("Salvar"));
    await toast("Salvo.");
    expect(service.received("editBot")).toEqual([{ type: "editBot", botId: IRIS, job: RENAME }]);
    await vi.waitFor(() => expect(window.location.hash).toBe(talk(IRIS)));
    expect(document.activeElement).toBe(button(/^Editar/));
    await sees(RENAME);
  });

  it("goes back to what the bot is with Descartar", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await rename(user);
    await user.click(button("Descartar"));
    await toast("Voltou ao que era.");
    expect(field(/^Função/).value).toBe("Alertas");
    noButton("Salvar");
    expect(service.received("editBot")).toEqual([]);
  });

  it("says that the changes were lost when it is left without saving", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    await user.click(button(/^Editar/));
    await rename(user);
    await user.click(button("Voltar"));
    await toast("As mudanças não foram salvas.");
    expect(service.received("editBot")).toEqual([]);
    await user.click(button(/^Editar/));
    expect(field(/^Função/).value).toBe("Alertas");
  });

  it("says nothing when nothing had changed", async () => {
    const { user } = await open({ at: talk(IRIS) });
    await user.click(button(/^Editar/));
    await user.click(button("Voltar"));
    await vi.waitFor(() => expect(window.location.hash).toBe(talk(IRIS)));
    expect(document.querySelector(".toast")).toBeNull();
  });

  it("changes the face on its own page", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(button("Mudar o rosto"));
    await user.click(screen.getByRole("radio", { name: /^Calmo/ }).closest("label") ?? document.body);
    await user.click(button("Pronto"));
    await vi.waitFor(() => expect(document.activeElement).toBe(button("Mudar o rosto")));
    await user.click(button("Salvar"));
    await toast("Salvo.");
    expect(service.received("editBot")).toMatchObject([{ look: { temperament: "calm" } }]);
  });

  it.each([
    ["nameTaken", "Esse nome já está em uso. Escolha outro."],
    ["computerUnreachable", "Nada mudou. O que você preencheu continua aqui. Veja se o computador está ligado e tente de novo."],
    ["notFound", "Nada mudou. O que você preencheu continua aqui."],
  ] as const)("refused with %s keeps what was filled in", async (reason, says) => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.type(field("Nome"), " Maria");
    service.refuseNext(reason, "editBot");
    await user.click(button("Salvar"));
    await sees(says);
    expect(field("Nome").value).toBe("Íris Maria");
    expect(window.location.hash).toBe(page(IRIS));
  });

  it("does not save a name that another bot has, nor an empty one", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.clear(field("Nome"));
    await user.click(button("Salvar"));
    expect(document.activeElement).toBe(field("Nome"));
    await user.type(field("Nome"), "Vega");
    await user.click(button("Salvar"));
    await sees("Já existe um bot chamado Vega. Escolha outro nome.");
    expect(service.received("editBot")).toEqual([]);
  });

  it("says when how the bot works cannot be read, and reads it again", async () => {
    const { user, service } = await open({ seed: FREE });
    service.refuseNext("computerUnreachable", "readBotSettings");
    fireEvent.contextMenu(row(KIKO));
    await user.click(button("Editar"));
    await user.click(await screen.findByRole("button", { name: "Tentar de novo" }));
    await screen.findByRole("button", { name: /^Pasta no computador/ });
  });
});

describe("a bot at work", () => {
  it("takes at once its name and what it publishes, and has a lock on the rest", async () => {
    const { user, service } = await open({ seed: {}, at: page(IRIS) });
    await sees("Íris está trabalhando. O que está com cadeado espera o trabalho terminar. O resto muda na hora.");
    for (const part of [/^Pasta no computador/, /^Modelo/, /^Como age/]) {
      await user.click(await screen.findByRole("button", { name: part }));
      expect(plain(document.querySelector(".fold-inside")?.textContent)).toBe("Íris está trabalhando. Isto só muda com o trabalho terminado ou em pausa.Pausar agora");
    }
    await user.click(button(/^Para publicar/));
    expect(screen.getAllByRole("radio").length).toBeGreaterThan(0);
    await rename(user);
    await user.click(button("Salvar"));
    await toast("Salvo.");
    expect(service.received("editBot")).toHaveLength(1);
  });

  it("opens what was locked once it is paused, with Pausar agora", async () => {
    const { user, service } = await open({ seed: {}, at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await user.click(button("Pausar agora"));
    await toast("Íris está em pausa.");
    expect(service.received("pauseBot")).toHaveLength(1);
    expect(button("Trocar a pasta")).toBeDefined();
    sees_not("O que está com cadeado");
  });

  it("does not save what waits: the page shows why", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Modelo/ }));
    await user.click(screen.getByRole("radio", { name: /^Mais rápido/ }));
    service.emit({ type: "botActivityChanged", botId: IRIS, activity: "working" });
    await sees("Íris está trabalhando.");
    await user.click(button(/^Pasta no computador/));
    await user.click(button("Salvar"));
    expect(button(/^Modelo/).getAttribute("aria-expanded")).toBe("true");
    await settled();
    expect(service.received("editBot")).toEqual([]);
  });
});

describe("another folder", () => {
  it("says before what is forgotten, and asks for a second press that is no double tap", async () => {
    const { user, service } = await open({ at: page(IRIS), guard: ARM_MS });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await sees("Se você trocar a pasta, Íris esquece o que vocês conversaram. Os arquivos ficam onde estão.");
    await moves(user);
    await sees("Íris vai esquecer o que vocês conversaram. Voltar para a pasta antiga não traz a memória de volta.");
    await user.click(button("Salvar"));
    const confirm = button("Confirmar: trocar a pasta");
    await user.click(confirm);
    await settled();
    expect(service.received("editBot")).toEqual([]);
    await armed();
    await user.click(button("Confirmar: trocar a pasta"));
    await toast("Salvo. Íris começa do zero na pasta nova.");
    expect(service.received("editBot")).toEqual([{ type: "editBot", botId: IRIS, folder: { kind: "use", path: FolderPath("Projetos/cartazes") } }]);
  });

  it("asks nothing for a bot that keeps its folder", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await moves(user);
    await user.click(button("Manter a pasta de antes"));
    noButton("Salvar");
    await rename(user);
    await user.click(button("Salvar"));
    await toast("Salvo.");
    expect(service.received("editBot")).toEqual([{ type: "editBot", botId: IRIS, job: RENAME }]);
  });

  it.each([
    ["Escape", (user: ReturnType<typeof userEvent.setup>) => user.keyboard("{Escape}")],
    ["Cancelar", (user: ReturnType<typeof userEvent.setup>) => user.click(button("Cancelar"))],
  ])("is not asked about any more after %s, and the page stays with what was filled in", async (_, takesBack) => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await moves(user);
    await user.click(button("Salvar"));
    await takesBack(user);
    expect(button("Salvar")).toBeDefined();
    expect(window.location.hash).toBe(page(IRIS));
    await settled();
    expect(service.received("editBot")).toEqual([]);
  });
});

describe("a bot that starts to work between the two presses", () => {
  const starts = (service: MockService) => service.emit({ type: "botActivityChanged", botId: IRIS, activity: "working" });

  it("does not move: the question is withdrawn, and the next press does nothing", async () => {
    const { user, service } = await open({ at: page(IRIS), guard: ARM_MS });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await moves(user);
    await user.click(button("Salvar"));
    await armed();
    act(() => {
      starts(service);
    });
    await sees("Íris está trabalhando.");
    noButton("Confirmar: trocar a pasta");
    await user.click(button("Salvar"));
    await armed();
    expect(service.received("editBot")).toEqual([]);
  });

  it("is not removed: the question is withdrawn, says what changed, and has to be asked again", async () => {
    const { user, service } = await open({ at: page(IRIS), guard: ARM_MS });
    await user.click(button(/^Remover/));
    sees_not("O trabalho de agora para.");
    await user.click(button(REMOVE));
    await armed();
    act(() => {
      starts(service);
    });
    await sees("O trabalho de agora para.");
    noButton("Confirmar: remover");
    await user.click(button(REMOVE));
    expect(service.received("removeBot")).toEqual([]);
    await armed();
    await user.click(button("Confirmar: remover"));
    await vi.waitFor(() => expect(service.received("removeBot")).toHaveLength(1));
  });
});

describe("a bot that is removed", () => {
  it("says before what goes and what stays, and is removed only at a second press that is no double tap", async () => {
    const { user, service } = await open({ at: page(IRIS), guard: ARM_MS });
    await user.click(button(/^Remover/));
    expect(plain(document.querySelector(".what-goes")?.textContent)).toBe(
      "SaiO bot, a memória dele e as rotinas que você deu a ele. Também sai do canal #suporte.FicaA pasta, com todos os arquivos.FicaA conversa, só para leitura.",
    );
    await user.dblClick(button(REMOVE));
    await settled();
    expect(service.received("removeBot")).toEqual([]);
    await armed();
    await user.click(button("Confirmar: remover"));
    await toast("Íris saiu. A conversa ficou para leitura.");
    expect(service.received("removeBot")).toHaveLength(1);
    await vi.waitFor(() => expect(window.location.hash).toBe("#/"));
    expect(row(IRIS).dataset.removed).toBe("");
    expect(row(IRIS).textContent).toContain("Removido");
  });

  it("leaves a conversation to be read, with no field and no pencil", async () => {
    const { user, service, client } = await open({ at: talk(IRIS) });
    act(() => service.removeBot(IRIS));
    await sees("Íris saiu do app hoje. A conversa ficou só para leitura.");
    await sees("Removido hoje");
    await sees("Dois alertas repetidos. Vou ver a origem.");
    expect(screen.queryByRole("textbox")).toBeNull();
    noButton(/^Editar/);
    await user.click(button("Voltar ao início"));
    await vi.waitFor(() => expect(document.querySelector(".home")).not.toBeNull());
    fireEvent.contextMenu(row(IRIS));
    expect(menuRows()).toEqual(["Abrir a conversa"]);
    expect(client.getState().bots.some((b) => b.botId === IRIS)).toBe(false);
  });

  it("says beside the conversation of no request that waits, and of no channel", async () => {
    const { service } = await open({ at: talk(VEGA), px: 1440 });
    const panel = () => plain(document.querySelector(".panel")?.textContent);
    await vi.waitFor(() => expect(panel()).toMatch(/Este pedido.*Nos canais/));
    act(() => service.removeBot(VEGA));
    await sees("Vega saiu do app hoje.");
    expect(panel()).toBe("");
  });

  it.each([
    ["{Escape}", (user: ReturnType<typeof userEvent.setup>) => user.keyboard("{Escape}")],
    ["Cancelar", (user: ReturnType<typeof userEvent.setup>) => user.click(button("Cancelar"))],
  ])("stays when the owner takes it back with %s", async (_, takesBack) => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(button(/^Remover/));
    await user.click(button(REMOVE));
    await takesBack(user);
    expect(document.activeElement).toBe(button(REMOVE));
    expect(window.location.hash).toBe(page(IRIS));
    expect(service.received("removeBot")).toEqual([]);
  });

  it("is said to be there still when the service refuses", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(button(/^Remover/));
    await user.click(button(REMOVE));
    service.refuseNext("computerUnreachable", "removeBot");
    await user.click(button("Confirmar: remover"));
    await sees("Nada foi removido.");
    expect(button(REMOVE)).toBeDefined();
  });

  it("removed on another device, takes the owner from its page to its conversation", async () => {
    const { service } = await open({ at: `${page(IRIS)}?c=${channelOf(IRIS)}` });
    act(() => service.removeBot(IRIS));
    await sees("Íris saiu do app hoje.");
    expect(window.location.hash).toBe(talk(IRIS));
  });

  it("is found in the list with those removed before it", async () => {
    const { user, service } = await open();
    for (const botId of [KIKO, DUNA, IRIS]) act(() => service.removeBot(botId));
    cleanup();
    const again = await reopen(service);
    expect(document.querySelectorAll("[data-removed]")).toHaveLength(2);
    await user.click(button("Ver mensagens anteriores"));
    await vi.waitFor(() => expect(document.querySelectorAll("[data-removed]")).toHaveLength(3));
    noButton("Ver mensagens anteriores");
    expect(again.getState().bots.some((b) => b.botId === KIKO)).toBe(false);
  });
});

describe("a bot in a pause", () => {
  it("says over the field that what is written waits, and resumes there", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    act(() => service.setPaused(IRIS, true));
    await sees("Em pausa. O que você escrever espera.");
    await user.type(field(/^Mensagem/), "Revise a entrada{Enter}");
    await vi.waitFor(() => expect(service.received("postMessage")).toHaveLength(1));
    await user.click(button("Retomar"));
    await toast("Íris voltou.");
    sees_not("O que você escrever espera.");
  });

  it("with no room for one more message, gives the text back to the field and says so", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    act(() => {
      service.setPaused(IRIS, true);
      service.fillQueue(IRIS);
    });
    await user.type(field(/^Mensagem/), "E as legendas da sala 3?{Enter}");
    await toast("A mensagem não foi enviada. O texto continua aqui.");
    await sees(`Já são ${WAITING_MAX} mensagens esperando, o máximo. Retome para enviar mais.`);
    expect(field(/^Mensagem/).value).toBe("E as legendas da sala 3?");
    await user.type(field(/^Mensagem/), "{Enter}");
    await settled();
    expect(service.received("postMessage")).toHaveLength(1);
    expect(field(/^Mensagem/).value).toBe("E as legendas da sala 3?");
    await user.click(button("Retomar"));
    await vi.waitFor(() => sees_not("mensagens esperando"));
  });

  it("with the computer away, offers nothing to resume", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    act(() => {
      service.loseComputer(true);
      service.fillQueue(IRIS);
    });
    await user.type(field(/^Mensagem/), "Revise também o texto da entrada{Enter}");
    await sees(`Já são ${WAITING_MAX} mensagens esperando, o máximo. O computador não responde. Quando ele voltar, elas seguem.`);
    noButton("Retomar");
    expect(field(/^Mensagem/).value).toBe("Revise também o texto da entrada");
  });
});

describe("a bot whose folder is gone", () => {
  it("is among those that need the owner, and leads to another folder", async () => {
    const { user, service } = await open();
    act(() => service.loseFolder(IRIS));
    await sees("Sem pasta no computador");
    expect(row(IRIS).closest('[data-rows="waiting"]')).not.toBeNull();
    await user.click(row(IRIS));
    await sees("Íris está sem pasta.");
    await sees("A pasta Documentos›Textos das salas foi apagada, movida ou mudou de nome no computador.");
    sees_not("parou no meio");
    await user.click(button("Escolher outra pasta"));
    expect(window.location.hash).toBe(`${page(IRIS)}?c=${channelOf(IRIS)}`);
    expect(button("Trocar a pasta")).toBeDefined();
    act(() => service.loseFolder(IRIS, false));
    await user.click(button("Voltar"));
    await vi.waitFor(() => sees_not("está sem pasta"));
  });

  it("says that what the owner writes waits for the folder", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    await user.type(field(/^Mensagem/), "Antes disso{Enter}");
    await sees("Antes disso");
    sees_not("Sua mensagem espera a pasta.");
    act(() => service.loseFolder(IRIS));
    await sees("Íris está sem pasta.");
    await user.type(field(/^Mensagem/), "Revise o convite{Enter}");
    await sees("Sua mensagem espera a pasta.");
    await sees("Revise o convite");
    expect(field(/^Mensagem/).value).toBe("");
  });

  it("offers no other folder where none can be chosen", async () => {
    const { service } = await open({ at: talk(IRIS), service: { abilities: ["makeBots", "existingFolders", "pauseBots"] } });
    act(() => service.loseFolder(IRIS));
    await sees("Íris está sem pasta.");
    noButton("Escolher outra pasta");
  });
});

describe("a bot that does not answer", () => {
  const asked = (minutes: number): Partial<MockSeed> => ({
    ...FREE,
    messages: [
      ...BUSY.messages,
      { messageId: MessageId("message-asked"), channelId: channelOf(IRIS), author: { kind: "person", personId: PersonId(OWNER) }, sentAt: Timestamp(new Date(Date.now() - minutes * 60_000).toISOString()), text: "Escreva um convite", attachments: [], state: "complete" } satisfies Message,
    ],
  });

  it("is said so two minutes after the owner wrote, in its row and its conversation", async () => {
    const { user, service } = await open({ seed: asked(3) });
    expect(plain(row(IRIS).textContent)).toContain("Ainda sem resposta");
    await user.click(row(IRIS));
    await sees("Íris ainda não respondeu.");
    act(() => {
      service.emit({ type: "botActivityChanged", botId: IRIS, activity: "thinking" });
    });
    await vi.waitFor(() => sees_not("ainda não respondeu"));
  });

  it("is not said before, nor of a bot in a pause", async () => {
    const { service } = await open({ seed: asked(1), at: talk(IRIS) });
    sees_not("ainda não respondeu");
    cleanup();
    await open({ seed: { ...asked(3), bots: BUSY.bots.map((b) => (b.botId === IRIS ? { ...b, paused: true, activity: "paused" } : b)) }, at: talk(IRIS) });
    sees_not("ainda não respondeu");
    expect(service.received("editBot")).toEqual([]);
  });
});

describe("bots that another device put in folders of the owner's", () => {
  it("are paused together on the page about them", async () => {
    const { user, service } = await open({ seed: withPlaced(BUSY, 3), at: "#/pasta-sua", px: 1440 });
    await user.click(button(/^Pausar os 3 bots/));
    await sees("Os bots estão em pausaNada começa até você retomar.");
    expect(service.received("pauseBot")).toHaveLength(3);
    noButton(/^Pausar os/);
  });

  it("have no such row where the service pauses none", async () => {
    await open({ seed: withPlaced(BUSY, 1), at: "#/pasta-sua", service: { abilities: ["makeBots", "existingFolders"] } });
    await sees("Não foi você");
    noButton(/^Pausar/);
  });
});

/** From the page of the folder, the bot goes to one of the owner's. */
async function moves(user: ReturnType<typeof userEvent.setup>) {
  await user.click(button("Trocar a pasta"));
  await user.clear(await screen.findByRole("textbox"));
  await user.type(screen.getByRole("textbox"), "Projetos/cartazes");
  await user.click(await screen.findByRole("button", { name: /^Usar/ }, { timeout: 3000 }));
  await vi.waitFor(() => expect(button("Manter a pasta de antes")).toBeDefined());
}

/** The page is loaded again on the same service. */
async function reopen(service: MockService): Promise<FoldClient> {
  const client = new FoldClient(service.transport, { random: () => 0.5 });
  clients.push(client);
  client.start();
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={botReactions()}>
        <GuardContext value={0}>
          <App />
        </GuardContext>
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  await settled();
  return client;
}
