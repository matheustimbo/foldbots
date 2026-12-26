// A bot that its owner changes, pauses and removes, as they do it: from its row, from its conversation and on its page,
// with what asks for a second press, what waits while it works, and what is there against a service that does less.
import { FolderPath, MessageId, PersonId, Timestamp, type Ability, type Message } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import type userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Clock } from "../../mock/clock.ts";
import { withPlaced } from "../../mock/making.ts";
import { DUNA, IRIS, KIKO, VEGA, channelOf } from "../../mock/scenario.ts";
import { OWNER, WAITING_MAX, type MockOptions, type MockSeed, type MockService } from "../../mock/service.ts";
import { RECONNECT_FIRST_MS } from "../core/client.ts";
import { LOST_ANSWER_MS } from "../core/edit-bot.ts";
import { HOLD_MS } from "./RowMenu.tsx";
import { ARM_MS } from "./second-press.ts";
import { BUSY, FREE, REMOVE, RENAME, armed, button, field, having, menuRows, noButton, open, page, passes, plain, rename, reopen, row, sees, sees_not, settled, talk, toast } from "./edit-bot.kit.tsx";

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
    // What was typed is not lost with one press.
    await user.click(button("Descartar"));
    expect(field(/^Função/).value).toBe(RENAME);
    await user.click(button("Confirmar: descartar"));
    await toast("Voltou ao que era.");
    expect(field(/^Função/).value).toBe("Alertas");
    noButton("Salvar");
    expect(service.received("editBot")).toEqual([]);
  });

  it("takes back at one press what was only chosen", async () => {
    const { user } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Modelo/ }));
    await user.click(screen.getByRole("radio", { name: /^Sonnet 5\.6/ }));
    await user.click(button("Descartar"));
    await toast("Voltou ao que era.");
  });

  it("asks again about Descartar when more was typed since", async () => {
    const { user } = await open({ at: page(IRIS) });
    await rename(user);
    await user.click(button("Descartar"));
    await user.type(field(/^Função/), "!");
    await user.click(button("Descartar"));
    expect(field(/^Função/).value).toBe(`${RENAME}!`);
  });

  it("works for another bot while the first one is being saved, and says Salvando on that one", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    service.hold("editBot");
    await rename(user);
    await user.click(button("Salvar"));
    act(() => {
      window.location.hash = page(KIKO);
    });
    await sees("Editar Kiko");
    await rename(user);
    expect(field(/^Função/).value).toBe(RENAME);
    act(() => {
      window.location.hash = page(IRIS);
    });
    await screen.findByRole("button", { name: "Salvando" });
    expect(field(/^Função/).value).toBe(RENAME);
    expect(button("Salvando").getAttribute("aria-disabled")).toBe("true");
    act(() => service.letGo());
    await toast("Salvo.");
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

  it("changes the face on its own page, and cancels uncommitted edits on back", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(button("Mudar o rosto"));
    await user.click(screen.getByRole("tab", { name: "Jeito" }));
    await user.click(screen.getByRole("radio", { name: /^Calmo/ }).closest("label") ?? document.body);
    await user.click(button("Voltar"));
    await vi.waitFor(() => expect(document.activeElement).toBe(button("Mudar o rosto")));
    noButton("Salvar");
    await user.click(button("Mudar o rosto"));
    await user.click(screen.getByRole("tab", { name: "Jeito" }));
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
    await user.click(screen.getByRole("radio", { name: /^Sonnet 5\.6/ }));
    service.emit({ type: "botActivityChanged", botId: IRIS, activity: "working" });
    await sees("Íris está trabalhando.");
    await user.click(button(/^Pasta no computador/));
    await user.click(button("Salvar"));
    expect(button(/^Modelo/).getAttribute("aria-expanded")).toBe("true");
    await settled();
    expect(service.received("editBot")).toEqual([]);
  });
});

describe("a bot that begins to work after its folder and its model were chosen", () => {
  it("has them set aside, and saves the rest", async () => {
    const { user, service } = await open({ at: page(IRIS) });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await moves(user);
    await user.click(await screen.findByRole("button", { name: /^Modelo/ }));
    await user.click(screen.getByRole("radio", { name: /^Sonnet 5\.6/ }));
    await rename(user);
    act(() => void service.emit({ type: "botActivityChanged", botId: IRIS, activity: "working" }));
    await sees("O que você escolheu aqui fica de lado até lá. O resto você já pode salvar.");
    await user.click(button("Salvar"));
    await toast("Salvo. O que está com cadeado continua de lado.");
    expect(service.received("editBot")).toEqual([{ type: "editBot", botId: IRIS, job: RENAME }]);
    expect(window.location.hash).toBe(page(IRIS));
    await user.click(button("Manter como está"));
    sees_not("O que você escolheu aqui");
    await user.click(button(/^Pasta no computador/));
    await user.click(button("Manter a pasta de antes"));
    noButton("Salvar");
  });
});

describe("an answer that was lost with the connection", () => {
  const lose = async (clock: Clock, service: MockService) => {
    await passes(clock, 100);
    act(() => service.dropConnections());
    await passes(clock, RECONNECT_FIRST_MS + 100);
  };

  it("is not known on the page until the time of the service is over, and then nothing changed", async () => {
    const clock = new Clock();
    const { user, service } = await open({ at: page(IRIS), clock });
    await passes(clock, 100);
    service.hold("editBot");
    await rename(user);
    await user.click(button("Salvar"));
    await lose(clock, service);
    await sees("A conexão caiu antes da resposta. Ainda não dá para saber se mudou.");
    sees_not("Nada mudou.");
    expect(button("Salvando")).toBeDefined();
    await passes(clock, LOST_ANSWER_MS);
    await sees("Nada mudou. O que você preencheu continua aqui.");
    sees_not("Ainda não dá para saber");
  });

  it("is told of when the change arrives after all, wherever the owner is", async () => {
    const clock = new Clock();
    const { user, service } = await open({ at: `${page(IRIS)}?c=${channelOf(IRIS)}`, clock });
    await passes(clock, 100);
    service.hold("editBot");
    await rename(user);
    await user.click(button("Salvar"));
    await user.click(button("Voltar"));
    await lose(clock, service);
    expect(document.querySelector(".toast")).toBeNull();
    act(() => service.letGo());
    await passes(clock, 100);
    await toast("Salvo.");
  });

  it("says of a bot that did not change which one it was, away from its page", async () => {
    const clock = new Clock();
    const { user, service } = await open({ at: `${page(IRIS)}?c=${channelOf(IRIS)}`, clock });
    await passes(clock, 100);
    service.hold("editBot");
    await rename(user);
    await user.click(button("Salvar"));
    await user.click(button("Voltar"));
    await lose(clock, service);
    await passes(clock, LOST_ANSWER_MS);
    await toast("As mudanças de Íris não foram salvas. O computador do FoldBots não respondeu.");
  });

  it("does not say that the bot stays while it may still leave, and says so when it does", async () => {
    const clock = new Clock();
    const { user, service } = await open({ at: page(IRIS), clock });
    await passes(clock, 100);
    service.hold("removeBot");
    await user.click(button(/^Remover/));
    await user.click(button(REMOVE));
    await user.click(button("Confirmar: remover"));
    await lose(clock, service);
    await sees("A conexão caiu antes da resposta. Ainda não dá para saber se o bot saiu.");
    expect(button("Removendo")).toBeDefined();
    await user.click(button("Voltar"));
    expect(document.querySelector(".toast")).toBeNull();
    act(() => service.letGo());
    await passes(clock, 100);
    await toast("Íris saiu. A conversa ficou para leitura.");
  });
});

it.each(["face", "folder"])("guards Save on return from the %s", async (part) => {
  const { user, service } = await open({ at: page(IRIS), guard: ARM_MS });
  if (part === "face") {
    await user.click(await screen.findByRole("button", { name: "Mudar o rosto" }));
    await user.click(screen.getByRole("tab", { name: "Jeito" }));
    await user.click(screen.getByRole("radio", { name: /^Calmo/ }));
    await user.click(button("Pronto"));
  } else {
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await moves(user, false);
  }
  button("Salvar").focus();
  await user.keyboard("{Enter}");
  await settled();
  expect(service.received("editBot")).toEqual([]);
  expect(button("Salvar")).toBeDefined();
  await armed();
  await user.click(button("Salvar"));
  if (part === "face") await toast("Salvo.");
  else expect(button("Confirmar: trocar a pasta")).toBeDefined();
});

describe("another folder", () => {
  it("is not thrown away, with the rest, by a double tap on Cancelar", async () => {
    const { user, service } = await open({ at: page(IRIS), guard: ARM_MS });
    await user.click(await screen.findByRole("button", { name: /^Pasta no computador/ }));
    await moves(user);
    await user.click(button("Salvar"));
    await user.click(button("Cancelar"));
    await user.click(button("Descartar"));
    expect(button("Descartar")).toBeDefined();
    expect(button("Manter a pasta de antes")).toBeDefined();
    await armed();
    await user.click(button("Descartar"));
    await toast("Voltou ao que era.");
    expect(service.received("editBot")).toEqual([]);
  });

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
    expect(panel()).not.toMatch(/Este pedido|Nos canais/);
    expect(panel()).toContain("Removido hoje");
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
async function moves(user: ReturnType<typeof userEvent.setup>, wait = true) {
  await user.click(button("Trocar a pasta"));
  await user.clear(await screen.findByRole("textbox"));
  await user.type(screen.getByRole("textbox"), "Projetos/cartazes");
  await user.click(await screen.findByRole("button", { name: /^Usar/ }, { timeout: 3000 }));
  await vi.waitFor(() => expect(button("Manter a pasta de antes")).toBeDefined());
  if (wait) await armed();
}

it("reads the folder on the first visit to the profile", async () => {
  const { user, service } = await open({ at: talk(IRIS), px: 390 });
  await user.click(await screen.findByRole("button", { name: /^Sobre Alertas, Íris/ }));
  await vi.waitFor(() => expect(service.received("readBotSettings")).toHaveLength(1));
  expect(await screen.findByText("Pasta")).toBeDefined();
});
