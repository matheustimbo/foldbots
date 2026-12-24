// The rules about a bot that is edited, paused or removed that a page breaks without a word: what stays closed, what is
// withdrawn, what is said of what waits, and what is not lost.
import { ChannelId, type Bot } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { CORAL, DUNA, IRIS, KIKO, channelOf } from "../../mock/scenario.ts";
import { WAITING_MAX, type MockService } from "../../mock/service.ts";
import { RECONNECT_FIRST_MS } from "../core/client.ts";
import { hasUnsent, newMemory } from "./memory.ts";
import { HOLD_MS } from "./RowMenu.tsx";
import { BUSY, FREE, REMOVE, button, field, having, menuRows, noButton, open, page, passes, rename, reopen, row, sees, sees_not, settled, talk, toast } from "./edit-bot.kit.tsx";

const waits = (ms: number) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
const botOf = (service: MockService, botId: string) => service.bots.find((b) => b.botId === botId) as Bot;
const changes = (service: MockService, over: Partial<Bot>) => act(() => void service.emit({ type: "botChanged", bot: { ...botOf(service, IRIS), ...over } }));
const works = (service: MockService, activity: Bot["activity"] = "working") => act(() => void service.emit({ type: "botActivityChanged", botId: IRIS, activity }));
const goes = (hash: string) =>
  act(async () => {
    window.location.hash = hash;
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
/** The two isolating marks around a name. */
const isolated = (name: string) => `\u2068${name}\u2069`;

describe("the question about a removal", () => {
  it.each([
    ["its name", (service: MockService) => changes(service, { name: "Iara" }), /^Remover .?Iara/],
    [
      "its channels",
      (service: MockService) => act(() => service.removeChannel(BUSY.channels.find((c) => c.name !== null && c.botIds.includes(IRIS))?.channelId ?? ChannelId("none"))),
      REMOVE,
    ],
  ])("is withdrawn when another device changes %s", async (_, change, asks) => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(button(/^Remover/));
    await user.click(button(REMOVE));
    expect(button("Confirmar: remover")).toBeDefined();
    change(service);
    await vi.waitFor(() => noButton("Confirmar: remover"));
    await user.click(button(asks));
    expect(service.received("removeBot")).toEqual([]);
    expect(button("Confirmar: remover")).toBeDefined();
  });

  it("keeps the direction of the bot's name to itself, on the button and in the notice of a pause", async () => {
    const { user } = await open({ at: page(IRIS), px: 1440 });
    await user.click(button(/^Remover/));
    expect(button(REMOVE).textContent).toBe(`Remover ${isolated("Íris")}`);
    await user.click(button(/^Pausar/));
    await vi.waitFor(() => expect(document.querySelector(".toast")?.textContent).toBe(`${isolated("Íris")} está em pausa.`));
  });
});

describe("the page that edits a bot", () => {
  it("offers no pause at a lock where the service pauses none", async () => {
    const { user } = await open({ seed: {}, at: page(IRIS), service: { abilities: ["makeBots", "existingFolders", "editBots", "changeFolder"] } });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await sees("Isto só muda com o trabalho terminado ou em pausa.");
    noButton("Pausar agora");
  });

  it("goes back with Escape", async () => {
    const { user } = await open({ at: page(IRIS) });
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(window.location.hash).toBe("#/"));
  });

  it("keeps the focus in the row whose choices the bot's work took away", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Modelo/ }));
    await user.click(screen.getByRole("radio", { name: /^Mais rápido/ }));
    works(service);
    await sees("Íris está trabalhando.");
    expect(document.activeElement).toBe(button(/^Modelo/));
  });

  it("does not take the focus of a row that never had it", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Modelo/ }));
    act(() => (document.activeElement as HTMLElement).blur());
    works(service);
    await sees("Íris está trabalhando.");
    expect(document.activeElement).toBe(document.body);
  });

  it.each([
    ["with changes", true, "Íris saiu do app. As mudanças que você fazia não foram salvas."],
    ["with none", false, "Íris saiu. A conversa ficou para leitura."],
  ])("says that another device removed the bot, %s", async (_, isChanged, says) => {
    const { user, service } = await open({ at: page(IRIS) });
    if (isChanged) await rename(user);
    act(() => service.removeBot(IRIS));
    await toast(says);
    await vi.waitFor(() => expect(window.location.hash).toBe("#/"));
  });

  it("has the browser ask before it loads the page again, only while there are changes", async () => {
    const { user, client } = await open({ at: page(IRIS) });
    const leaves = () => !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    expect(leaves()).toBe(false);
    expect(hasUnsent(newMemory(), client.getState())).toBe(false);
    await rename(user);
    expect(leaves()).toBe(true);
    expect(hasUnsent(newMemory(), client.getState())).toBe(true);
    await user.click(button("Descartar"));
    await user.click(button("Confirmar: descartar"));
    await toast("Voltou ao que era.");
    expect(leaves()).toBe(false);
  });
});

describe("a row that is held", () => {
  it("by the mouse opens nothing", async () => {
    await open({ px: 1440 });
    fireEvent.pointerDown(row(KIKO), { pointerType: "mouse", pointerId: 1 });
    await waits(HOLD_MS + 40);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("opens nothing once it is gone from the screen, and takes no press from what came after it", async () => {
    await open();
    fireEvent.pointerDown(row(KIKO), { pointerType: "touch", pointerId: 7 });
    await goes(talk(KIKO));
    expect(document.querySelector(".home")).toBeNull();
    await waits(HOLD_MS + 40);
    fireEvent.click(button("Voltar ao início"));
    await vi.waitFor(() => expect(document.querySelector(".home")).not.toBeNull());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("has its own menu in the place of the browser's, and keeps the browser's where it has none", async () => {
    await open({ px: 1440 });
    expect(fireEvent.contextMenu(row(KIKO))).toBe(false);
  });

  it("does not get its menu back when the owner goes forward and back", async () => {
    await open({ px: 390 });
    fireEvent.contextMenu(row(KIKO));
    expect(menuRows()).toContain("Editar");
    await goes(talk(KIKO));
    await goes("#/");
    await vi.waitFor(() => expect(document.querySelector(".home")).not.toBeNull());
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("the conversation of a bot that was removed", () => {
  it("has no menu on its row where the service removes none", async () => {
    const { service } = await open({ px: 1440, service: { abilities: ["makeBots", "existingFolders", "editBots", "pauseBots"] } });
    act(() => service.removeBot(KIKO));
    await vi.waitFor(() => expect(row(KIKO).dataset.removed).toBe(""));
    expect(fireEvent.contextMenu(row(KIKO))).toBe(true);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("does not say that a bot with nothing to read has arrived", async () => {
    const { service } = await open({ seed: { ...FREE, messages: BUSY.messages.filter((m) => m.channelId !== channelOf(IRIS)) }, at: talk(IRIS) });
    await sees("Peça a primeira coisa.");
    act(() => service.removeBot(IRIS));
    await sees("Íris saiu do app hoje.");
    sees_not("Peça a primeira coisa.");
  });

  it("sends nothing: a message that a full space refused has no Tentar de novo", async () => {
    const { user, service, client } = await open({ at: talk(IRIS) });
    act(() => service.fill(true));
    await user.type(field(/^Mensagem/), "Revise o convite{Enter}");
    await sees("Tentar de novo");
    act(() => {
      service.fill(false);
      service.removeBot(IRIS);
    });
    await sees("Íris saiu do app hoje.");
    noButton("Tentar de novo");
    await sees("Revise o convite");
    act(() => {
      for (const { textId } of client.getState().outgoing) client.retry(textId);
    });
    await settled();
    expect(service.received("postMessage")).toHaveLength(1);
  });

  it("still has the text that was in the field, or that a full queue gave back", async () => {
    const { user, service } = await open({ at: talk(IRIS), px: 1440 });
    await user.type(field(/^Mensagem/), "Uma ideia pela metade");
    act(() => service.removeBot(IRIS));
    await sees("Você escreveu isto e não enviou:Uma ideia pela metade");
    expect(screen.queryByRole("textbox", { name: /^Mensagem/ })).toBeNull();
  });

  it("shows a text that a full queue refused while the owner was elsewhere, and does not say that it is in a field", async () => {
    const { service, client } = await open();
    act(() => {
      service.setPaused(IRIS, true);
      service.fillQueue(IRIS);
      client.postMessage(channelOf(IRIS), "E as legendas?");
    });
    await vi.waitFor(() => expect(client.getState().outgoing.some((o) => o.status === "failed")).toBe(true));
    act(() => service.removeBot(IRIS));
    await goes(talk(IRIS));
    await sees("Íris saiu do app hoje.");
    await sees("E as legendas?");
    sees_not("O texto continua aqui.");
    noButton("Tentar de novo");
  });

  it("stays open through a new state that tells only of the last ones", async () => {
    const clock = new Clock();
    const { user, service } = await open({ clock });
    for (const botId of [IRIS, KIKO, DUNA]) act(() => service.removeBot(botId));
    await passes(clock, 100);
    await user.click(row(IRIS));
    await sees("Íris saiu do app hoje.");
    act(() => service.dropConnections());
    await passes(clock, RECONNECT_FIRST_MS + 100);
    await sees("Íris saiu do app hoje.");
    expect(window.location.hash).toBe(talk(IRIS));
  });
});

describe("as many messages waiting as the service keeps", () => {
  const FULL = `Já são ${WAITING_MAX} mensagens esperando, o máximo.`;

  it("with the bot in a pause and the computer away, do not go by resuming alone", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    act(() => {
      service.setPaused(IRIS, true);
      service.loseComputer(true);
      service.fillQueue(IRIS);
    });
    await user.type(field(/^Mensagem/), "E as legendas?{Enter}");
    await sees(`${FULL} O computador não responde. Elas seguem quando ele voltar e você retomar.`);
    sees_not("Retome para enviar mais.");
  });

  it("wait for the folder that is gone, which is said, and nothing is sent again", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    act(() => {
      service.loseFolder(IRIS);
      service.fillQueue(IRIS);
    });
    await user.type(field(/^Mensagem/), "E as legendas?{Enter}");
    await sees(`${FULL} Elas seguem quando a pasta voltar ou você escolher outra.`);
    await user.type(field(/^Mensagem/), "{Enter}");
    await settled();
    expect(service.received("postMessage")).toHaveLength(1);
    expect(field(/^Mensagem/).value).toBe("E as legendas?");
  });

  it("go once the computer is back, and more can be written", async () => {
    const { user, service } = await open({ at: talk(IRIS) });
    act(() => {
      service.loseComputer(true);
      service.fillQueue(IRIS);
    });
    await user.type(field(/^Mensagem/), "E as legendas?{Enter}");
    await sees(FULL);
    act(() => service.loseComputer(false));
    await vi.waitFor(() => sees_not("mensagens esperando"));
    // They went: when it is away again, there is room.
    act(() => service.loseComputer(true));
    await waits(100);
    sees_not("mensagens esperando");
    await user.type(field(/^Mensagem/), "{Enter}");
    await vi.waitFor(() => expect(service.received("postMessage")).toHaveLength(2));
  });
});

describe("a bot that has not answered", () => {
  it.each([-3, 3])("is counted on the service's clock, with this device's %s min off it", async (minutes) => {
    const { user } = await open({ at: talk(CORAL), service: { now: () => new Date(Date.now() - minutes * 60_000) } });
    await user.type(field(/^Mensagem/), "Escreva um convite{Enter}");
    await sees("Escreva um convite");
    await waits(60);
    sees_not("ainda não respondeu");
  });
});

describe("the bots of a page of messages that were removed", () => {
  it("have their names cleaned before they show", async () => {
    const named = new Set(BUSY.channels.filter((c) => c.name !== null).map((c) => c.channelId));
    const wrote = BUSY.messages.find((m) => named.has(m.channelId) && m.author.kind === "bot");
    if (wrote?.author.kind !== "bot") throw new Error("no channel where a bot wrote");
    const { botId } = wrote.author;
    const { service } = await open({ seed: having(botId, { name: "Ve\u202ega" }) });
    // Past the ones that a state tells of, its face comes with the messages alone.
    for (const each of [botId, ...[IRIS, KIKO, DUNA].filter((id) => id !== botId)]) act(() => service.removeBot(each));
    cleanup();
    const client = await reopen(service);
    expect(client.getState().removedBots?.some((b) => b.botId === botId)).toBe(false);
    await goes(`#/c/${wrote.channelId}`);
    await vi.waitFor(() => expect(client.getState().faces.has(botId)).toBe(true));
    await settled();
    expect(document.querySelector(".log")?.textContent).toContain("Ve ga");
    expect(document.body.textContent).not.toContain("\u202e");
  });
});

