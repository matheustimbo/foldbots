// The pages of a channel, as the owner uses them: making one, changing it, removing it, what stops them, and what is
// there against a service that has no channels to make.
import { ChannelId, type Ability, type BotId, type Channel, type Event } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { IRIS, OTO, PIPA, SOL, VEGA, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, SPACE, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import type { Transport } from "../core/transport.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { ARM_MS } from "./second-press.ts";

const NEW = "#/novo-canal";
const SITE = ChannelId("channel-site");
const EDIT = `#/c/${SITE}/editar`;
const ABILITIES: readonly Ability[] = ["makeBots", "existingFolders", "channels"];
const clients: FoldClient[] = [];
let width = 390;

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value) });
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

async function open({ seed = {}, at = "#/", px = 390, service: served = {}, guard = 0 }: { seed?: Partial<MockSeed>; at?: string; px?: number; service?: MockOptions; guard?: number } = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const service = new MockService({ ...scenario("busy"), ...seed }, { schedule: () => {}, abilities: ABILITIES, ...served });
  let kept: string | null = null;
  /** The service that the next connection finds. */
  const wire = { to: service, /** The next frame with this in it never arrives. */ loses: null as string | null };
  const transport: Transport = {
    connect: (handlers, signal) =>
      wire.to.transport.connect(
        {
          ...handlers,
          frame: (text) => {
            if (wire.loses !== null && text.includes(wire.loses)) wire.loses = null;
            else handlers.frame(text);
          },
        },
        signal,
      ),
  };
  const load = async () => {
    cleanup();
    for (const client of clients.splice(0)) client.stop();
    const client = new FoldClient(transport, { newChannel: { read: () => kept, write: (text) => void (kept = text) }, random: () => 0.5 });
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
    return client;
  };
  const client = await load();
  return { service, client, load, wire, user: userEvent.setup() };
}

const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2068\u2069]/g, "").replaceAll("\u00a0", " ").replace(/\s+/g, " ").trim();
/** The page takes a while to connect again. */
const LATER = { timeout: 5000 };
const button = (name: string | RegExp) => screen.getByRole("button", { name: (label) => (typeof name === "string" ? plain(label) === name : name.test(plain(label))) });
const noButton = (name: string) => expect(screen.queryAllByRole("button").filter((b) => plain(b.textContent) === name)).toEqual([]);
const name = () => screen.getByRole("textbox", { name: /^Nome/ });
const bot = (label: string) => screen.getByRole<HTMLInputElement>("checkbox", { name: label });
const preview = () => plain(screen.getByRole("group", { name: "Como aparece no início" }).textContent);
const sees = (text: string) => vi.waitFor(() => expect(plain(document.body.textContent)).toContain(text));
const seesNot = (text: string) => expect(plain(document.body.textContent)).not.toContain(text);
const toast = (text: string, wait?: typeof LATER) => vi.waitFor(() => expect(plain(document.querySelector(".toast")?.textContent)).toBe(text), wait);
const at = (hash: string) => vi.waitFor(() => expect(window.location.hash).toBe(hash));
/** The words of the page as they are, with what keeps a name apart in them. */
const exact = (selector: string) => document.querySelector(selector)?.textContent;
const title = () => plain(screen.getAllByRole("heading", { level: 1 }).at(-1)?.textContent);
const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const labels = () => screen.getAllByRole<HTMLInputElement>("checkbox").map((c) => c.getAttribute("aria-label") ?? "");
/** The first `n` bots of the list. */
const pick = async (user: ReturnType<typeof userEvent.setup>, n: number) => {
  for (const label of labels().slice(0, n)) await user.click(bot(label));
};
const nameOf = (label: string) => label.split(", ").at(-1) ?? "";
/** The channel of these pages, with this in place of what it has. */
const siteWith = (has: Partial<Channel>): Partial<MockSeed> => ({ channels: scenario("busy").channels.map((c) => (c.channelId === SITE ? { ...c, ...has } : c)) });
const siteIs = (has: Partial<Channel>): Event => ({ type: "channelChanged", channel: { channelId: SITE, name: "site", botIds: [VEGA, OTO], unread: 0, readUpTo: null, lastMessage: null, spaceId: SPACE, ...has } });
const ask = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(button(/^Apagar o canal/));
  await user.click(button("Apagar #site"));
};
/** The page follows what another device made of the channel. */
const showsSite = ({ name: called = "site", botIds = [VEGA, OTO] }: Partial<Channel>) =>
  vi.waitFor(() => {
    expect(title()).toBe(`Editar #${called}`);
    expect(screen.getAllByRole<HTMLInputElement>("checkbox").flatMap((c) => (c.checked ? [c.value] : [])).sort()).toEqual([...botIds].sort());
  });
const only = (...botIds: readonly BotId[]): Partial<MockSeed> => {
  const busy = scenario("busy");
  return { bots: busy.bots.filter((b) => botIds.includes(b.botId)), channels: busy.channels.filter((c) => c.name === null && c.botIds.every((id) => botIds.includes(id))), messages: [], requests: [] };
};

describe("a new channel", () => {
  it("is made from the plus button: the page says what misses, shows the row of the home, and goes to the channel", async () => {
    const { user, service } = await open();
    await user.click(button("Novo pedido, bot ou canal"));
    await user.click(button(/^Novo canal/));
    await at(NEW);
    expect(title()).toBe("Novo canal");
    expect(preview()).toBe("#nomeNinguém ainda");
    await sees("Falta o nome e pelo menos dois bots.");
    await sees("0 de 8");
    await user.type(name(), "abertura");
    await sees("Escolha pelo menos dois bots.");
    const [a = "", b = "", c = "", d = ""] = labels();
    await user.click(bot(a));
    expect(preview()).toBe(`#abertura${nameOf(a)}`);
    await sees("Escolha mais um bot.");
    await user.click(bot(b));
    await user.click(bot(c));
    expect(preview()).toBe(`#abertura${nameOf(a)}, ${nameOf(b)} e ${nameOf(c)}`);
    seesNot("Escolha mais um bot.");
    await user.click(bot(d));
    expect(preview()).toBe(`#abertura${nameOf(a)}, ${nameOf(b)}, ${nameOf(c)} e mais 1`);
    await user.click(button("Criar canal"));
    await vi.waitFor(() => expect(title()).toBe("#abertura"));
    expect(service.received("makeChannel")).toHaveLength(1);
    await sees(`${nameOf(a)}, ${nameOf(b)}, ${nameOf(c)} e ${nameOf(d)} leem o que você escrever aqui.`);
    // Back goes to the list, and not to a page for one more.
    await user.click(button("Voltar ao início"));
    await sees("Nenhuma mensagem ainda.");
  });

  it("lists the bots by what they do, with none chosen", async () => {
    await open({ at: NEW });
    const all = labels();
    expect(all).toHaveLength(scenario("busy").bots.length);
    expect(all).toEqual([...all].sort((a, b) => a.localeCompare(b, "pt-BR")));
    expect(screen.getAllByRole<HTMLInputElement>("checkbox").some((c) => c.checked)).toBe(false);
  });

  it("takes eight bots, says so, and gives room again when one leaves", async () => {
    const { user } = await open({ at: NEW });
    await pick(user, 8);
    await sees("8 de 8");
    await sees("São oito bots, o máximo. Para colocar outro, tire um.");
    const [first = ""] = labels();
    const others = labels().slice(8);
    expect(others.every((label) => bot(label).disabled)).toBe(true);
    expect(bot(first).disabled).toBe(false);
    await user.click(bot(first));
    seesNot("São oito bots, o máximo.");
    expect(others.some((label) => bot(label).disabled)).toBe(false);
  });

  it("is not made while something misses: the button says what, and asks the service nothing", async () => {
    const { user, service } = await open({ at: NEW });
    await user.click(button("Criar canal"));
    await sees("Escreva um nome.");
    expect(document.activeElement).toBe(name());
    await user.type(name(), "abertura");
    seesNot("Escreva um nome.");
    await pick(user, 1);
    await user.click(button("Criar canal"));
    await toast("Escolha mais um bot.");
    expect(service.received("makeChannel")).toHaveLength(0);
  });

  it("does not take the name of another channel, whatever the case and the accents", async () => {
    const { user, service } = await open({ at: NEW });
    await user.type(name(), "VERSAO");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    await sees("Já existe um canal chamado #versão. Escolha outro nome.");
    expect(name().getAttribute("aria-invalid")).toBe("true");
    expect(service.received("makeChannel")).toHaveLength(0);
  });

  it("says how much of the name is left from 60 letters on, and stops at 80", async () => {
    const { user } = await open({ at: NEW });
    fireEvent.change(name(), { target: { value: "a".repeat(59) } });
    seesNot("de 80");
    await user.type(name(), "a");
    await sees("60 de 80");
    fireEvent.change(name(), { target: { value: "é".repeat(90) } });
    expect(name()).toHaveProperty("value", "é".repeat(80));
  });

  it("is one, however often the button is pressed, and waits for the answer with all of it as it was asked for", async () => {
    const { user, service } = await open({ at: NEW });
    service.hold("makeChannel");
    await user.type(name(), "abertura");
    await pick(user, 2);
    await user.dblClick(button("Criar canal"));
    await vi.waitFor(() => expect(plain(document.querySelector(".page-under")?.textContent)).toBe("Criando"));
    await user.click(button("Criando"));
    await user.type(name(), "x");
    await user.click(bot(labels()[4] ?? ""));
    expect(name()).toHaveProperty("value", "abertura");
    expect(screen.getAllByRole<HTMLInputElement>("checkbox").filter((c) => c.checked)).toHaveLength(2);
    act(() => {
      service.letGo();
    });
    await vi.waitFor(() => expect(title()).toBe("#abertura"));
    expect(service.received("makeChannel")).toHaveLength(1);
  });

  it("goes on in a page that is loaded again before the answer, and is still one", async () => {
    const { user, service, load } = await open({ at: NEW });
    service.hold("makeChannel");
    await user.type(name(), "abertura");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    await settled();
    service.letGo();
    const later = await load();
    await vi.waitFor(() => expect(title()).toBe("#abertura"));
    expect(later.getState().channels.filter((c) => c.name === "abertura")).toHaveLength(1);
  });

  it.each([
    ["nameTaken", "Já existe um canal chamado", null],
    ["tooMany", "Bots e canais já somam 100, o máximo.", "O canal não foi criado, e o que você preencheu continua aqui. Apague um canal ou remova um bot que você não usa mais. Depois, tente de novo."],
    ["notFound", "Um destes bots não está mais aqui.", "O canal não foi criado, e o que você preencheu continua aqui."],
    ["invalid", "O serviço não aceitou o conteúdo.", "O canal não foi criado, e o que você preencheu continua aqui."],
    ["notOffered", "Este serviço não cria nem muda canais agora.", "O canal não foi criado, e o que você preencheu continua aqui."],
  ] as const)("says what stopped it when the service answers %s, and keeps what was filled in", async (reason, says, what) => {
    const { user, service } = await open({ at: NEW });
    service.refuseNext(reason, "makeChannel");
    await user.type(name(), "abertura");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    if (what === null) {
      await sees("Esse nome já está em uso. Escolha outro.");
      expect(document.activeElement).toBe(name());
      return;
    }
    await sees(says);
    await sees(what);
    expect(name()).toHaveProperty("value", "abertura");
    await user.click(button("Tentar de novo"));
    await vi.waitFor(() => expect(title()).toBe("#abertura"));
  });

  it("is lost when the owner leaves the page, who hears it once, and a page with nothing filled in says nothing", async () => {
    const { user } = await open({ at: NEW });
    await user.click(button("Voltar"));
    await settled();
    expect(document.querySelector(".toast")).toBeNull();
    act(() => window.history.pushState(null, "", NEW));
    fireEvent.popState(window);
    await user.type(name(), "abertura");
    await user.keyboard("{Escape}");
    await toast("As mudanças não foram salvas.");
    act(() => window.history.pushState(null, "", NEW));
    fireEvent.popState(window);
    expect(name()).toHaveProperty("value", "");
  });

  it("says why it was not made when the owner is elsewhere by then", async () => {
    const { user, service } = await open({ at: NEW });
    service.hold("makeChannel");
    await user.type(name(), "abertura");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    await settled();
    await user.click(button("Voltar"));
    act(() => void service.emit({ type: "channelChanged", channel: { channelId: ChannelId("channel-other"), name: "Abertura", botIds: [PIPA, SOL], unread: 0, readUpTo: null, lastMessage: null, spaceId: SPACE } }));
    act(() => {
      service.letGo();
    });
    await toast("#abertura não foi criado. Esse nome já está em uso. Escolha outro.");
  });

  it("was made, and is told as removed, when another device removed it before the answer came", async () => {
    const { user, service, client } = await open({ at: NEW });
    service.loseNextReply("makeChannel");
    await user.type(name(), "abertura");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    const made = await vi.waitFor(() => client.getState().channels.find((c) => c.name === "abertura")?.channelId ?? expect.fail("not made"));
    act(() => service.removeChannel(made));
    await toast("#abertura foi apagado.", LATER);
    await at("#/");
    await vi.waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1, name: "Lume" })));
    expect(service.received("makeChannel")).toHaveLength(2);
    expect([client.getState().channelActs.size, client.getState().channelDraft]).toEqual([0, null]);
  });

  it("opens when the news of it was lost, and is not told as removed", async () => {
    const { user, wire } = await open({ at: NEW });
    await user.type(name(), "abertura");
    await pick(user, 2);
    wire.loses = '"channelChanged"';
    await user.click(button("Criar canal"));
    await vi.waitFor(() => expect(title()).toBe("#abertura"), LATER);
    expect(wire.loses).toBeNull();
    seesNot("foi apagado");
  });

  it("stays on the page while it is made, also when it takes the last place", async () => {
    const { user, service } = await open({ at: NEW, px: 1440 });
    service.hold("makeChannel");
    await user.type(name(), "abertura");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    const { channels } = scenario("busy");
    act(() => {
      for (let n = channels.length; n < 100; n++) service.emit(siteIs({ channelId: ChannelId(`channel-more-${n}`), name: `canal ${n}` }));
    });
    await sees("#canal 99"); // the list beside it has them all
    seesNot("Bots e canais já somam 100, o máximo.");
    expect(name()).toHaveProperty("value", "abertura");
  });
});

describe("what the owner asked for, and left", () => {
  const asks = {
    makeChannel: async (user: ReturnType<typeof userEvent.setup>) => {
      await user.type(name(), "abertura");
      await pick(user, 2);
      await user.click(button("Criar canal"));
    },
    editChannel: async (user: ReturnType<typeof userEvent.setup>) => {
      await user.type(name(), "s");
      await user.click(button("Salvar"));
    },
    removeChannel: async (user: ReturnType<typeof userEvent.setup>) => {
      await ask(user);
      await user.click(button("Confirmar: apagar"));
    },
  };
  const NOT_OFFERED = "Este serviço não cria nem muda canais agora.";

  it.each([
    ["makeChannel", "notOffered", `#abertura não foi criado. ${NOT_OFFERED}`],
    ["makeChannel", "tooMany", "#abertura não foi criado. Bots e canais já somam 100, o máximo."],
    ["editChannel", "invalid", "As mudanças de #site não foram salvas. O serviço não aceitou o conteúdo."],
    ["editChannel", "notOffered", `As mudanças de #site não foram salvas. ${NOT_OFFERED}`],
    ["removeChannel", "invalid", "#site não foi apagado. O serviço não aceitou o conteúdo."],
    ["removeChannel", "notOffered", `#site não foi apagado. ${NOT_OFFERED}`],
  ] as const)("is told of where they are when %s fails with %s, and leaving loses nothing before that", async (type, reason, says) => {
    const { user, service, client } = await open({ at: type === "makeChannel" ? NEW : EDIT });
    service.hold(type);
    service.refuseNext(reason, type);
    await asks[type](user);
    await vi.waitFor(() => expect(service.received(type)).toHaveLength(1));
    await user.click(button("Voltar"));
    await settled();
    expect(document.querySelector(".toast"), "it is not known yet").toBeNull();
    const here = window.location.hash;
    act(() => {
      service.letGo();
    });
    await toast(says);
    expect(window.location.hash).toBe(here);
    expect(client.getState().channelActs.size, "it is told once").toBe(0);
  });

  it.each([
    ["makeChannel", "of version 4", `#abertura não foi criado. ${NOT_OFFERED}`, "#/"],
    ["makeChannel", "without channels", `#abertura não foi criado. ${NOT_OFFERED}`, "#/"],
    ["editChannel", "of version 4", `As mudanças de #site não foram salvas. ${NOT_OFFERED}`, `#/c/${SITE}`],
    ["editChannel", "without channels", `As mudanças de #site não foram salvas. ${NOT_OFFERED}`, `#/c/${SITE}`],
    ["removeChannel", "of version 4", "#site não foi apagado. O computador do FoldBots não respondeu.", `#/c/${SITE}`],
    ["removeChannel", "without channels", "#site não foi apagado. O computador do FoldBots não respondeu.", `#/c/${SITE}`],
  ] as const)("is told of when the service has %s in the air and comes back %s: the page goes, and so does its address", async (type, how, says, leads) => {
    const { user, service, client, wire } = await open({ at: type === "makeChannel" ? NEW : EDIT });
    service.hold(type);
    await asks[type](user);
    await vi.waitFor(() => expect(service.received(type)).toHaveLength(1));
    service.letGo = () => {}; // what it had is lost with the connection
    act(() => {
      wire.to = new MockService(scenario("busy"), { schedule: () => {}, ...(how === "of version 4" ? { version: 4 } : { abilities: ["makeBots", "existingFolders"] }) });
      service.dropConnections();
    });
    await toast(says, LATER);
    await at(leads);
    expect(screen.queryByRole("textbox", { name: /^Nome/ })).toBeNull();
    expect(client.getState().channelActs.size, "it is told once").toBe(0);
  });
});

describe("with too few bots, or too many conversations", () => {
  it("says what a channel is with one bot in the space, and leads to a new one", async () => {
    const { user } = await open({ at: NEW, seed: only(IRIS) });
    await sees("Um canal junta dois bots ou mais.");
    await sees("Por enquanto só Íris está aqui. Crie outro bot e volte.");
    expect(screen.queryByRole("textbox")).toBeNull();
    await user.click(button("Novo bot"));
    await at("#/novo-bot");
  });

  it("opens the form with two", async () => {
    await open({ at: NEW, seed: only(IRIS, PIPA) });
    expect(labels()).toHaveLength(2);
  });

  it("counts a hundred, and says so before the form", async () => {
    const { service, user } = await open({ at: NEW });
    const { channels } = scenario("busy");
    const [first] = channels;
    if (first === undefined) throw new Error("no channel");
    act(() => {
      for (let n = channels.length; n < 100; n++) service.emit({ type: "channelChanged", channel: { ...first, channelId: ChannelId(`channel-more-${n}`), name: `canal ${n}`, lastMessage: null, spaceId: SPACE } });
    });
    await sees("Bots e canais já somam 100, o máximo.");
    await sees("Contam os de todos os espaços. Apague um canal ou remova um bot que você não usa mais.");
    expect(screen.queryByRole("textbox")).toBeNull();
    act(() => service.removeBot(VEGA));
    await vi.waitFor(() => expect(name()).toBeTruthy());
    await user.keyboard("{Escape}");
    await at("#/");
  });
});

describe("a channel that is there", () => {
  it("opens as it is, and saves only what changed", async () => {
    const { user, service } = await open({ at: EDIT });
    expect(title()).toBe("Editar #site");
    await sees("Você e mais 2 bots");
    noButton("Salvar");
    await user.clear(name());
    await sees("Falta o nome.");
    await user.type(name(), "páginas");
    await user.click(button("Salvar"));
    await toast("Canal salvo.");
    await at(`#/c/${SITE}`);
    expect(title()).toBe("#páginas");
    expect(service.received("editChannel")).toEqual([{ type: "editChannel", channelId: SITE, name: "páginas" }]);
  });

  it("goes back to what it was", async () => {
    const { user } = await open({ at: EDIT });
    await user.type(name(), "s");
    await user.click(button("Descartar"));
    await toast("Voltou ao que era.");
    expect(name()).toHaveProperty("value", "site");
    noButton("Descartar");
  });

  it("goes back to its conversation, or to the list it was opened from", async () => {
    const { user } = await open({ at: EDIT });
    await user.click(button("Voltar"));
    await at(`#/c/${SITE}`);
    act(() => window.history.replaceState("#/", "", EDIT));
    fireEvent.popState(window);
    const back = vi.spyOn(window.history, "back").mockImplementation(() => {});
    await user.click(button("Voltar"));
    expect(back).toHaveBeenCalledOnce();
  });

  it("goes to its conversation once it is saved, wherever it was opened from", async () => {
    const { user } = await open({ at: "#/" });
    act(() => window.history.replaceState("#/", "", EDIT));
    fireEvent.popState(window);
    await user.type(name(), "s");
    await user.click(button("Salvar"));
    await at(`#/c/${SITE}`);
  });

  it("says why it was not saved, and keeps the change", async () => {
    const { user, service } = await open({ at: EDIT });
    service.refuseNext("invalid", "editChannel");
    await user.type(name(), "s");
    await user.click(button("Salvar"));
    await sees("O serviço não aceitou o conteúdo.");
    await sees("As mudanças não foram salvas, e continuam aqui.");
    expect(name()).toHaveProperty("value", "sites");
  });

  it.each([
    ["the name alone", async (user: ReturnType<typeof userEvent.setup>) => user.type(name(), "s"), "Este canal não está mais aqui."],
    ["its bots", async (user: ReturnType<typeof userEvent.setup>) => user.click(bot(labels().find((label) => !bot(label).checked) ?? "")), "Este canal, ou um destes bots, não está mais aqui."],
  ])("says only what is known when the service does not find it for a change of %s", async (_, change, says) => {
    const { user, service } = await open({ at: EDIT });
    service.refuseNext("notFound", "editChannel");
    await change(user);
    await user.click(button("Salvar"));
    await sees(says);
  });

  it("has nothing to save, nor to lose, for spaces that came in its name", async () => {
    const { user } = await open({ at: EDIT, seed: siteWith({ name: "site  de fora " }) });
    noButton("Salvar");
    await user.click(button("Voltar"));
    await settled();
    expect(document.querySelector(".toast")).toBeNull();
  });

  it("asks before the page is loaded again, when something in it changed", async () => {
    const { user, service } = await open({ at: EDIT });
    await user.type(name(), "s");
    act(() => {
      service.refuseNext("unsupportedVersion", "hello");
      service.dropConnections();
    });
    const reload = await screen.findByRole("button", { name: "Recarregar" }, LATER);
    await user.click(reload);
    expect(reload.textContent).toBe("Recarregar?");
  });

  it("has a page of its own only: not of a bot's conversation, nor of a channel that is not there", async () => {
    await open({ at: `#/c/${channelOf(PIPA)}/editar` });
    expect(screen.queryByRole("textbox", { name: /^Nome/ })).toBeNull();
    cleanup();
    await open({ at: "#/c/channel-none/editar" });
    expect(screen.queryByRole("textbox", { name: /^Nome/ })).toBeNull();
  });

  it("gives way when another device removes it", async () => {
    const { service } = await open({ at: EDIT });
    act(() => service.removeChannel(SITE));
    await toast("#site foi apagado.");
    await at("#/");
  });
});

describe("removing a channel", () => {
  it("says what goes and what stays, asks for a second press, and leaves the bots", async () => {
    const { user, service, client } = await open({ at: EDIT });
    await user.click(button(/^Apagar o canal/));
    await sees("O canal e toda a conversa dele. Não dá para trazer de volta.");
    await sees("Os 2 bots, com as pastas e as conversas deles com você.");
    await user.click(button("Apagar #site"));
    expect(service.received("removeChannel")).toHaveLength(0);
    await user.click(button("Confirmar: apagar"));
    await toast("#site foi apagado.");
    await at("#/");
    expect(service.received("removeChannel")).toHaveLength(1);
    expect(client.getState().bots.filter((b) => b.botId === VEGA || b.botId === OTO)).toHaveLength(2);
  });

  it("does nothing at a nervous double tap", async () => {
    const { user, service } = await open({ at: EDIT, guard: ARM_MS });
    await user.click(button(/^Apagar o canal/));
    await user.dblClick(button("Apagar #site"));
    await settled();
    expect(service.received("removeChannel")).toHaveLength(0);
    expect(button("Confirmar: apagar")).toBeTruthy();
  });

  it("is taken back by the button, by Escape and by closing the row, and the page stays", async () => {
    const { user, service } = await open({ at: EDIT });
    await ask(user);
    await user.click(button("Cancelar"));
    expect(document.activeElement).toBe(button("Apagar #site"));
    await user.click(button("Apagar #site"));
    await user.keyboard("{Escape}");
    expect(button("Apagar #site")).toBeTruthy();
    expect(window.location.hash).toBe(EDIT);
    await user.click(button("Apagar #site"));
    await user.click(button(/^Apagar o canal/));
    await user.click(button(/^Apagar o canal/));
    expect(button("Apagar #site")).toBeTruthy();
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it("is taken back by Escape from anywhere on the page, with what was changed and the focus as they are", async () => {
    const { user, service } = await open({ at: EDIT });
    await user.type(name(), "s");
    await ask(user);
    await user.click(name());
    await user.keyboard("{Escape}");
    expect(button("Apagar #site")).toBeTruthy();
    expect([window.location.hash, document.activeElement]).toEqual([EDIT, name()]);
    expect(name()).toHaveProperty("value", "sites");
    await user.keyboard("{Escape}");
    await at(`#/c/${SITE}`);
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it.each([
    ["has another name, and then its own again", [{ name: "outro" }, {}]],
    ["has another bot in the place of one", [{ botIds: [VEGA, PIPA] }]],
    ["has one bot more", [{ botIds: [VEGA, OTO, PIPA] }]],
  ])("asks again when the channel %s between the two presses", async (_, changes) => {
    const { user, service } = await open({ at: EDIT });
    await ask(user);
    for (const has of changes) {
      act(() => void service.emit(siteIs(has)));
      await showsSite(has);
    }
    noButton("Confirmar: apagar");
    await user.click(button("Apagar #site"));
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it("goes on asking when only the order of the bots is another", async () => {
    const { user, service } = await open({ at: EDIT });
    await ask(user);
    act(() => void service.emit(siteIs({ botIds: [OTO, VEGA] })));
    await vi.waitFor(() => expect(preview()).toBe("#siteOto e Vega"));
    expect(button("Confirmar: apagar")).toBeTruthy();
  });

  it("is not done by a key that is held down", async () => {
    const { user, service } = await open({ at: EDIT });
    await ask(user);
    expect(fireEvent.keyDown(button("Confirmar: apagar"), { key: "Enter", repeat: true }), "the browser makes no click of it").toBe(false);
    expect(fireEvent.keyDown(button("Confirmar: apagar"), { key: "Enter" })).toBe(true);
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it("asks no more when its button moved, and the focus stays on it", async () => {
    const place = { low: 0 };
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(() => new DOMRect(10, 100 + place.low, 200, 46));
    const { user, service } = await open({ at: EDIT, guard: ARM_MS });
    await ask(user);
    await act(() => new Promise((resolve) => setTimeout(resolve, 200)));
    act(() => button("Cancelar").focus());
    place.low = 60;
    await vi.waitFor(() => expect(button("Apagar #site")).toBeTruthy());
    noButton("Cancelar");
    expect(document.activeElement).toBe(button("Apagar #site"));
    await sees("Sem a confirmação, nada foi feito.");
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it.each([["on a phone", 390], ["beside the list", 1440]])("leaves the focus on the name of the space, %s", async (_, px) => {
    const { user } = await open({ at: EDIT, px });
    await ask(user);
    await user.click(button("Confirmar: apagar"));
    await at("#/");
    await vi.waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1, name: "Lume" })));
  });

  it.each([["here", true], ["on another device", false]])("takes what was written there and not sent, when it is removed %s", async (_, here) => {
    const { user, service, client } = await open({ at: `#/c/${SITE}` });
    await user.type(screen.getByRole("textbox"), "Ainda não enviei");
    act(() => window.history.replaceState(null, "", EDIT));
    fireEvent.popState(window);
    if (here) {
      await ask(user);
      await user.click(button("Confirmar: apagar"));
    } else act(() => service.removeChannel(SITE));
    await at("#/");
    act(() => service.dropConnections("deviceRemoved"));
    expect(client.getState().entry, "nothing of the owner's is lost with the page").toMatchObject({ step: "refused", lostText: false });
  });

  it("asks again when the channel gets another name between the two presses", async () => {
    const { user, service } = await open({ at: EDIT });
    await ask(user);
    act(() => void service.emit(siteIs({ name: "outro" })));
    await vi.waitFor(() => button("Apagar #outro"));
    await user.click(button("Apagar #outro"));
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it("says that it was not removed, and how to try again", async () => {
    const { user, service } = await open({ at: EDIT });
    service.refuseNext("invalid", "removeChannel");
    await ask(user);
    await user.click(button("Confirmar: apagar"));
    await sees("O canal não foi apagado. O serviço não aceitou o conteúdo.");
    await user.click(button("Tentar de novo: apagar"));
    await user.click(button("Confirmar: apagar"));
    await at("#/");
  });

  it("is not removed without a connection, and is not later either", async () => {
    const { user, service } = await open({ at: EDIT });
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await sees("Sem conexão. Tentando de novo…");
    await ask(user);
    await user.click(button("Confirmar: apagar"));
    await sees("O canal não foi apagado. O computador do FoldBots não respondeu.");
    expect(service.received("removeChannel")).toHaveLength(0);
  });

  it("waits for the answer with nothing else to press", async () => {
    const { user, service } = await open({ at: EDIT });
    service.hold("removeChannel");
    await ask(user);
    await user.click(button("Confirmar: apagar"));
    await vi.waitFor(() => expect(button("Apagando").getAttribute("aria-disabled")).toBe("true"));
    await user.type(name(), "x");
    expect(name()).toHaveProperty("value", "site");
    act(() => {
      service.letGo();
    });
    await at("#/");
  });

  it("says of a channel that lost its bots only what is true", async () => {
    const { user } = await open({ at: EDIT, seed: siteWith({ botIds: [VEGA] }) });
    await user.click(button(/^Apagar o canal/));
    await sees("O bot, com a pasta e a conversa dele com você.");
  });
});

describe("a name that others chose", () => {
  /** It turns the text after it around, and hides a letter. */
  const TRICK = "sa\u202Eite\u200B";
  const apart = (text: string) => `\u2068${text}\u2069`;

  it("is shown in the row of the home with nothing in it that a reader may not see", async () => {
    const { user } = await open({ at: EDIT, seed: siteWith({ name: TRICK }) });
    expect(exact(".preview .fb-text-strong")).toBe("#sa ite");
    await user.clear(name());
    fireEvent.change(name(), { target: { value: "a\u202Eb\u2066c" } });
    expect(exact(".preview .fb-text-strong")).toBe("#a b c");
  });

  it("is clean and apart in each sentence of the page", async () => {
    const { user, service } = await open({ at: EDIT, seed: siteWith({ name: TRICK }) });
    const called = apart("#sa ite");
    expect(screen.getAllByRole("heading", { level: 1 }).at(-1)?.textContent).toBe(`Editar ${called}`);
    await user.click(button(/^Apagar o canal/));
    expect(exact(".channel-actions .wraps")).toBe(`Apagar ${called}`);
    act(() => service.removeChannel(SITE));
    await vi.waitFor(() => expect(exact(".toast")).toBe(`${called} foi apagado.`));
  });

  it("is clean and apart in what is said of a name that is taken, and of what failed after the owner left", async () => {
    const { user, service } = await open({ at: NEW, seed: siteWith({ name: "vitrine\u202E" }) });
    await user.type(name(), "vitrine");
    await pick(user, 2);
    await user.click(button("Criar canal"));
    await vi.waitFor(() => expect(exact("#channel-name-wrong")).toContain(`chamado ${apart("#vitrine")}. `));
    service.hold("makeChannel");
    service.refuseNext("invalid", "makeChannel");
    fireEvent.change(name(), { target: { value: TRICK } });
    await user.click(button("Criar canal"));
    await vi.waitFor(() => expect(service.received("makeChannel")).toHaveLength(1));
    await user.click(button("Voltar"));
    act(() => {
      service.letGo();
    });
    await vi.waitFor(() => expect(exact(".toast")).toBe(`${apart("#sa ite")} não foi criado. O serviço não aceitou o conteúdo.`));
  });

  it("keeps the direction of a bot's name inside it: in the row of the home, in a channel with nothing in it, and with one bot in the space", async () => {
    const hebrew = "\u05D0\u05D1";
    const bots = scenario("busy").bots.map((b) => (b.botId === VEGA ? { ...b, name: `${hebrew}\u202E` } : b));
    const oto = bots.find((b) => b.botId === OTO)?.name ?? "";
    await open({ at: EDIT, seed: { bots } });
    expect(exact(".preview .row-hint")).toBe(`${apart(hebrew)} e ${apart(oto)}`);
    cleanup();
    await open({ at: `#/c/${SITE}`, seed: { bots, messages: [] } });
    expect(exact(".arrived p")).toBe(`${apart(hebrew)} e ${apart(oto)} leem o que você escrever aqui.`);
    cleanup();
    await open({ at: NEW, seed: { ...only(VEGA), bots: bots.filter((b) => b.botId === VEGA) } });
    expect(exact(".one-card p")).toContain(`só ${apart(hebrew)} está aqui.`);
  });
});

describe("a service that makes channels and no bots", () => {
  const service: MockOptions = { abilities: ["channels"] };

  it("has them in the menu of the plus button, where a bot is still missing", async () => {
    const { user } = await open({ service });
    await user.click(button("Novo pedido, bot ou canal"));
    await user.click(button(/^Novo bot/));
    await toast("Novo bot: ainda não existe nesta versão.");
    await at("#/");
    await user.click(button("Novo pedido, bot ou canal"));
    await user.click(button(/^Novo canal/));
    await at(NEW);
    expect(title()).toBe("Novo canal");
  });

  it("does not send the owner to make a bot when a channel needs one more", async () => {
    const { user } = await open({ at: NEW, seed: only(IRIS), service });
    await sees("Por enquanto só Íris está aqui.");
    seesNot("Crie outro bot e volte.");
    noButton("Novo bot");
    await user.click(button("Ver o início"));
    await at("#/");
  });
});

describe("a service that makes no channels", () => {
  it.each([
    ["version 4", { version: 4 }],
    ["version 5 with no abilities", { abilities: [] }],
    ["version 5 with bots alone", { abilities: ["makeBots", "existingFolders"] }],
  ] as [string, MockOptions][])("of %s has no page for them: each address leads home", async (_, service) => {
    for (const address of [NEW, EDIT]) {
      await open({ at: address, service });
      expect(screen.queryByRole("textbox", { name: /^Nome/ })).toBeNull();
      expect(screen.queryByText("Novo canal")).toBeNull();
      await sees("Precisam de você");
      cleanup();
    }
  });

  it("leaves the menu as it was", async () => {
    const { user } = await open({ service: { abilities: ["makeBots", "existingFolders"] } });
    await user.click(button("Novo pedido, bot ou canal"));
    await user.click(button(/^Novo canal/));
    await toast("Novo canal: ainda não existe nesta versão.");
    await at("#/");
  });

  it("shows a channel with nothing in it as before", async () => {
    await open({ at: `#/c/${SITE}`, seed: { messages: [] }, service: { abilities: ["makeBots"] } });
    await sees("Nenhuma mensagem ainda.");
    seesNot("leem o que você escrever aqui.");
  });
});

describe("beside the list", () => {
  it("has its buttons at the top, and the row of the channel stays marked", async () => {
    const { user } = await open({ at: EDIT, px: 1440 });
    await user.type(name(), "s");
    const header = document.querySelector<HTMLElement>(".page-header");
    if (header === null) throw new Error("no header");
    expect(within(header).getAllByRole("button").map((b) => plain(b.textContent)).filter((text) => text !== "")).toEqual(["Descartar", "Salvar"]);
    expect(document.querySelector(".page-foot")).toBeNull();
    expect(plain(document.querySelector(".row[aria-current]")?.textContent)).toContain("#site");
  });
});
