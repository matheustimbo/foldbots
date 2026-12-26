// Making a bot, as the owner does it: the page of the first one, the page of the next, the face, the folder, what
// stops it, what the other devices show, and what is there against a service that cannot make one.
import { BotId, ChannelId, ClientId, FolderName, FolderNoticeId, Timestamp, type Ability, type FolderProblem } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { devicesOf } from "../../mock/devices.ts";
import { PIPA, channelOf, scenario } from "../../mock/scenario.ts";
import { BOT_ABILITIES, MockService, THIS_CLIENT, type MockOptions, type MockSeed, type SeedNotice } from "../../mock/service.ts";
import { ANSWER_GUARD_MS, FoldClient } from "../core/client.ts";
import { App } from "./App.tsx";
import { READ_AFTER_MS } from "./BotFolder.tsx";
import { ClientContext } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";

const NEW_BOT = "#/novo-bot";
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

const EMPTY: Partial<MockSeed> = { bots: [], channels: [], messages: [], requests: [], away: null, hadBots: false };
const FOLDERS = { [PIPA]: "Projetos/convites-da-mostra", "bot-jade": "Documentos/Exposição de inverno/Áudios da visita" };

interface Opened {
  seed?: Partial<MockSeed>;
  at?: string;
  px?: number;
  service?: MockOptions;
  /** How long a button has to be on screen before a press counts, in ms. */
  guard?: number;
}

async function open({ seed = {}, at = "#/", px = 390, service: served, guard = 0 }: Opened = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const service = new MockService({ ...scenario("busy"), folders: FOLDERS, devices: devicesOf("four", "cel"), ...seed }, { schedule: () => {}, ...served });
  let kept: string | null = null;
  const load = async () => {
    cleanup();
    for (const client of clients.splice(0)) client.stop();
    const client = new FoldClient(service.transport, { newBot: { read: () => kept, write: (text) => void (kept = text) }, random: () => 0.5 });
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
  return { service, client, load, user: userEvent.setup() };
}

/** The text without the marks that keep each name's direction to itself. */
const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2068\u2069]/g, "").replaceAll("\u00a0", " ").replace(/\s+/g, " ").trim();
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const field = (name: string | RegExp) => screen.getByRole("textbox", { name });
const sees = (text: string) => vi.waitFor(() => expect(plain(document.body.textContent)).toContain(text));
const sees_not = (text: string) => expect(plain(document.body.textContent)).not.toContain(text);
const asks = (text: string) => vi.waitFor(() => expect(plain(document.querySelector("#question")?.textContent)).toBe(text));
const toast = (text: string) => vi.waitFor(() => expect(plain(document.querySelector(".toast")?.textContent)).toBe(text));
const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const looked = () => act(() => new Promise((resolve) => setTimeout(resolve, READ_AFTER_MS + 60)));

describe("the plus button", () => {
  it("opens what can be made, takes the focus, and gives it back", async () => {
    const { user } = await open();
    const plus = button("Novo pedido, bot ou canal");
    await user.click(plus);
    const menu = screen.getByRole("dialog", { name: "Criar" });
    expect(button("Fechar")).toBeDefined();
    expect(document.activeElement).toBe(menu);
    expect(within(menu).getAllByRole("button").map((b) => plain(b.textContent))).toEqual(["Novo pedidoPara um bot ou um canal", "Novo botUm nome e uma função bastam", "Novo canalUma conversa com vários bots"]);
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(document.activeElement?.textContent).toContain("Novo bot");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await vi.waitFor(() => expect(document.activeElement).toBe(plus));
    await user.click(plus);
    await user.click(button(/^Novo canal/));
    await toast("Novo canal: ainda não existe nesta versão.");
    await user.click(plus);
    await user.click(button(/^Novo bot/));
    expect(window.location.hash).toBe(NEW_BOT);
  });

  it.each([
    ["a service of version 4", { version: 4 }],
    ["one that does not make bots", { abilities: [] }],
  ] as [string, MockOptions][])("is as it was with %s, and no address leads to the pages", async (_, service) => {
    const { user } = await open({ at: NEW_BOT, service });
    expect(screen.queryByText("Novo bot")).toBeNull();
    await user.click(button("Novo pedido"));
    await toast("Novo pedido: ainda não existe nesta versão.");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("leaves an empty space as it was with a service of version 4", async () => {
    await open({ seed: EMPTY, service: { version: 4 } });
    await sees("Ninguém precisa de você agora.");
    expect(screen.queryByRole("article")).toBeNull();
  });
});

describe("the first bot of all", () => {
  it("is made one question at a time, and its first request waits for the owner to send it", async () => {
    const { user, service } = await open({ seed: EMPTY });
    await sees("Este vai ser o seu primeiro bot.");
    await user.click(button("Escolher o rosto"));
    await asks("Que rosto o bot vai ter?");
    await sees("Depois: o nome, a função e a pasta.");
    await user.click(button("Continuar"));
    await asks("Que nome o bot vai ter?");
    await user.click(button("Continuar"));
    await sees("Escolha uma ideia ou escreva um nome.");
    await user.click(button("Nuno"));
    sees_not("Escolha uma ideia ou escreva um nome.");
    await user.click(button("Continuar"));
    await asks("O que Nuno vai fazer?");
    await user.click(button("Textos"));
    await sees("Escreve, revisa e resume.");
    await user.type(field(/^O que .?Nuno.? vai fazer/), "{Enter}");
    await asks("Onde Nuno vai trabalhar?");
    await sees("FoldBots›textos");
    await user.click(button("Continuar"));
    await asks("Nuno já pode começar.");
    await user.click(button(/^Criar .?Nuno/));
    await vi.waitFor(() => expect(window.location.hash).toMatch(/^#\/c\/channel-bot-mock/));
    await sees("Nuno chegou.");
    expect(service.received("makeBot")).toEqual([
      expect.objectContaining({ name: "Nuno", job: "Textos", role: "Escreve, revisa e resume.", folder: { kind: "fresh", name: "textos" }, strength: "strongest", acts: "directly", publishes: "asksToSend" }),
    ]);
    await user.click(button("Escreva um convite para um almoço"));
    expect(screen.getByRole<HTMLInputElement>("textbox").value).toBe("Escreva um convite para um almoço");
    expect(service.received("postMessage")).toEqual([]);
    await user.keyboard("{Enter}");
    await sees("Pode sair daqui. O trabalho continua no computador, e a resposta chega nesta conversa.");
    sees_not("Nuno chegou.");
  });

  it("goes back to a question that was answered, and then on to the first that was not", async () => {
    const { user } = await open({ seed: EMPTY, at: NEW_BOT });
    await user.click(button("Continuar"));
    await user.click(button("Mel"));
    await user.click(button("Continuar"));
    await user.click(button(/^RostoMenta, curioso/));
    await asks("Este é o rosto de Mel.");
    await user.click(button("Continuar"));
    await asks("O que Mel vai fazer?");
  });

  it("opens the question that the service refused", async () => {
    const { user, service, client } = await open({ seed: EMPTY, at: NEW_BOT });
    act(() => client.changeDraft((d) => ({ ...d, name: "Nuno", job: "Textos", answered: ["look", "name", "job", "folder"], at: "rest" })));
    service.refuseNext("folderRefused", "makeBot", { folderProblem: "exists" });
    await user.click(button(/^Criar .?Nuno/));
    await asks("Onde Nuno vai trabalhar?");
    await sees("Já existe uma pasta com esse nome.");
  });

  it("waits, filled in, for the owner to come back, and can begin again", async () => {
    const { user, load } = await open({ seed: EMPTY, at: NEW_BOT });
    await user.click(button("Continuar"));
    await user.click(button("Nuno"));
    await user.click(button("Continuar"));
    await user.click(button("Voltar"));
    await toast("O que você preencheu ficou guardado.");
    await sees("Nuno está esperando você.");
    await sees("Faltam a função e a pasta. O que você respondeu está guardado.");
    await load();
    await sees("Nuno está esperando você.");
    await user.click(button("Continuar"));
    await toast("Continuando de onde você parou.");
    await asks("O que Nuno vai fazer?");
    await user.click(button("Voltar"));
    await user.click(button("Começar de novo"));
    await toast("Pronto, do começo.");
    await sees("Este vai ser o seu primeiro bot.");
  });
});

describe("a home whose bots were all removed", () => {
  it.each([390, 1440])("says that nothing is there, promises no bot elsewhere, and opens the quick page, at %i px", async (px) => {
    const { user } = await open({ px, seed: { ...EMPTY, hadBots: true } });
    await sees("Este espaço está vazio.");
    sees_not("outros espaços");
    sees_not("Nenhum bot ainda.");
    await user.click(button("Criar um bot"));
    await sees("Faltam o nome e a função.");
  });
});

describe("the next bot", () => {
  const fill = async (user: ReturnType<typeof userEvent.setup>, name: string, job: string) => {
    await user.type(field("Nome"), name);
    await user.type(field(/^Função/), job);
  };

  it.each(["face", "folder"])("ignores a second press on return from the %s", async (page) => {
    const { user, service } = await open({ at: NEW_BOT, guard: 1000 });
    await fill(user, "Nuno", "Cartazes");
    if (page === "face") {
      await user.click(button("Mudar o rosto"));
      await user.click(button("Pronto"));
    } else {
      await user.click(button(/^Pasta/));
      await user.click(await screen.findByRole("button", { name: /^Projetos/ }));
      await user.click(await screen.findByRole("button", { name: /^loja-da-mostra/ }));
      await user.click(await screen.findByRole("button", { name: /^Usar “.?loja-da-mostra/ }));
    }
    await user.click(button("Criar bot"));
    await settled();
    expect(service.received("makeBot")).toEqual([]);
    await user.type(field("Nome"), "a");
    await act(() => new Promise((resolve) => setTimeout(resolve, 1100)));
    await user.click(button("Criar bot"));
    await vi.waitFor(() => expect(service.received("makeBot")).toHaveLength(1));
  });

  it("needs a name and what it does, and opens its conversation", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    await sees("Faltam o nome e a função.");
    await user.click(button("Criar bot"));
    await sees("Escreva um nome.");
    await sees("Escreva a função em uma ou duas palavras.");
    expect(document.activeElement).toBe(field("Nome"));
    await fill(user, "Nuno", "Cartazes");
    sees_not("Escreva um nome.");
    await user.click(button("Criar bot"));
    await vi.waitFor(() => expect(window.location.hash).toMatch(/^#\/c\/channel-bot-mock/));
    await sees("Nuno trabalha em FoldBots›cartazes. Peça a primeira coisa.");
    expect(service.received("makeBot")).toHaveLength(1);
    expect(service.received("makeBot")[0]).not.toHaveProperty("role");
  });

  it("says at the folder that the computer refused it, and offers to make the bot, not to try the same again", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    await fill(user, "Nuno", "Cartazes");
    service.refuseNext("folderRefused", "makeBot", { folderProblem: "othersCanWrite" });
    await user.click(button("Criar bot"));
    await sees("Outras pessoas deste computador podem mudar esta pasta. Escolha outra.");
    expect(button("Criar bot")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Tentar de novo" })).toBeNull();
  });

  it("says who has the name before it asks the service", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    await fill(user, "pipa", "Cartazes");
    await user.click(button("Criar bot"));
    await sees("Já existe um bot chamado Pipa. Escolha outro nome.");
    expect(service.received("makeBot")).toEqual([]);
  });

  it("shows that it is being made, fixed as it was asked for, wherever the owner goes", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    await fill(user, "Nuno", "Cartazes");
    service.hold("makeBot");
    await user.click(button("Criar bot"));
    await vi.waitFor(() => expect(button(/Criando/).getAttribute("aria-disabled")).toBe("true"));
    expect(field("Nome").getAttribute("readonly")).not.toBeNull();
    await user.click(button("Mudar o rosto"));
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Novo bot");
    await user.click(button("Voltar"));
    act(() => service.letGo());
    await settled();
    expect(window.location.hash).toBe("#/");
    await sees("Cartazes");
  });

  it("is asked for once more, the same, when the answer was lost", async () => {
    const { user, service, load } = await open({ at: NEW_BOT });
    await fill(user, "Nuno", "Cartazes");
    service.loseNextReply("makeBot");
    await user.click(button("Criar bot"));
    await settled();
    await load();
    await vi.waitFor(() => expect(window.location.hash).toMatch(/^#\/c\/channel-bot-mock/));
    const asked = service.commands.filter((c) => c.command.type === "makeBot");
    expect(new Set(asked.map((c) => c.commandId)).size).toBe(1);
    expect(asked.length).toBeGreaterThan(1);
  });

  it.each([
    ["computerFull", "Feche programas no computador ou remova um bot que você não usa. Depois, tente de novo."],
    ["computerUnreachable", "O bot não foi criado. O que você preencheu continua aqui. Veja se o computador está ligado e tente de novo."],
    ["tooMany", "Remova um que você não usa mais para dar lugar a outro."],
    ["notOffered", "Este serviço não cria mais um bot assim."],
    ["notFound", "O espaço deste bot não existe mais."],
    ["loginMayNotPublish", "O bot não foi criado, e o que você preencheu continua aqui."],
    ["invalid", "O bot não foi criado, e o que você preencheu continua aqui."],
  ] as const)("refused with %s keeps what was filled in, and says what to do", async (reason, says) => {
    const { user, service } = await open({ at: NEW_BOT, service: { abilities: BOT_ABILITIES } });
    await fill(user, "Nuno", "Cartazes");
    service.refuseNext(reason, "makeBot");
    await user.click(button("Criar bot"));
    await sees(says);
    expect(field("Nome")).toHaveProperty("value", "Nuno");
    expect(button("Tentar de novo")).toBeDefined();
  });

  it.each([
    ["computerFull", "O computador não aguenta mais um bot agora."],
    ["tooMany", "Não há lugar para mais um bot."],
  ] as const)("refused with %s, sends nobody to remove a bot where none can be removed", async (reason, says) => {
    const { user, service } = await open({ at: NEW_BOT });
    await fill(user, "Nuno", "Cartazes");
    service.refuseNext(reason, "makeBot");
    await user.click(button("Criar bot"));
    await sees(says);
    expect(plain(document.body.textContent)).not.toMatch(/[Rr]emova/);
  });

  it("starts with how the last bot works, and shows what this service does not offer as locked", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    await vi.waitFor(() => expect(service.received("readBotSettings")).toHaveLength(1));
    await user.click(button(/^Como trabalha/));
    await user.click(button(/^Como age/));
    expect(screen.getByRole("radio", { name: /^Pergunta antes/ })).toHaveProperty("disabled", true);
    await sees("Ainda não dá para escolher: o app ainda não mostra os pedidos deste bot.");
    await user.click(button(/^Para publicar/));
    expect(screen.getByRole("radio", { name: /^Envia o que é dele/ })).toHaveProperty("disabled", true);
    await user.click(screen.getByRole("radio", { name: /^Pergunta sempre/ }));
    await sees("Opus 5.6, age direto, pergunta sempre");
  });

  it("offers every way of working when the service does", async () => {
    const abilities: Ability[] = ["makeBots", "existingFolders", "asksFirst", "publishOnItsOwn"];
    const { user } = await open({ at: NEW_BOT, service: { abilities } });
    await user.click(button(/^Como trabalha/));
    await user.click(button(/^Como age/));
    expect(screen.getByRole("radio", { name: /^Pergunta antes/ })).toHaveProperty("disabled", false);
  });

  it("has no place left at the contract's most", async () => {
    const [one] = scenario("busy").bots;
    if (one === undefined) throw new Error("no bot");
    const bots = Array.from({ length: 50 }, (_, i) => ({ ...one, botId: BotId(`b${i}`), name: `Bot ${i}` }));
    const { user } = await open({ at: NEW_BOT, seed: { bots, channels: [], messages: [], requests: [] } });
    await sees("Já são 50 bots, o máximo.");
    await user.click(button("Ver os bots"));
    expect(window.location.hash).toBe("#/");
  });
});

describe("a bot that is being made", () => {
  it.each<[string, Partial<MockSeed>, string]>([
    ["the first one of all", EMPTY, "Nuno está sendo criado."],
    ["one in a space with none left", { ...EMPTY, hadBots: true }, "Nuno está sendo criado."],
  ])("%s: the home says so and offers no other beginning, and leads back to it", async (_, seed, says) => {
    const { user, service, client } = await open({ seed });
    act(() => {
      client.openDraft();
      client.changeDraft((d) => ({ ...d, name: "Nuno", job: "Textos", answered: ["look", "name", "job", "folder"], at: "rest" }));
    });
    service.hold("makeBot");
    act(() => void client.makeBot(null));
    await sees(says);
    expect(screen.queryByRole("button", { name: "Começar de novo" })).toBeNull();
    sees_not("O que você respondeu está guardado.");
    await user.click(button("Acompanhar"));
    expect(window.location.hash).toBe(NEW_BOT);
    expect(button("Criando")).toBeDefined();
    await user.click(button("Voltar"));
    await user.click(button("Novo bot"));
    expect(button("Criando")).toBeDefined();
    await user.click(button("Voltar"));
    act(() => service.letGo());
    await vi.waitFor(() => expect(client.getState().bots.map((b) => b.name)).toEqual(["Nuno"]));
    sees_not("está sendo criado");
    expect(service.received("makeBot")).toHaveLength(1);
  });

  it("is not forgotten by a beginning again that comes too late", async () => {
    const { client, service } = await open({ seed: EMPTY });
    service.hold("makeBot");
    act(() => {
      client.openDraft();
      client.changeDraft((d) => ({ ...d, name: "Nuno", job: "Textos" }));
      client.makeBot(null);
    });
    expect(client.dropDraft()).toBe(false);
    expect(client.getState()).toMatchObject({ draft: { name: "Nuno" }, making: { status: "sending" } });
  });

  it("is gone from the way back once it is there: back leads to the list, and not to the form", async () => {
    const { user } = await open();
    await user.click(button("Novo pedido, bot ou canal"));
    await user.click(button(/^Novo bot/));
    await user.type(field("Nome"), "Nuno");
    await user.type(field(/^Função/), "Textos");
    await user.click(button("Criar bot"));
    await vi.waitFor(() => expect(window.location.hash).toContain("#/c/"));
    act(() => window.history.back());
    await vi.waitFor(() => expect(window.location.hash).not.toContain("#/c/"));
    expect(window.location.hash).toBe("#/");
  });

  it("is not asked for by the Enter with which a keyboard ends a word", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    await user.type(field("Nome"), "Nuno");
    await user.type(field(/^Função/), "Textos");
    fireEvent.keyDown(field(/^Função/), { key: "Enter", isComposing: true });
    await settled();
    expect(service.received("makeBot")).toEqual([]);
    fireEvent.keyDown(field(/^Função/), { key: "Enter" });
    await vi.waitFor(() => expect(service.received("makeBot")).toHaveLength(1));
  });
});

describe("a refusal of the folder", () => {
  it.each<[string, MockOptions, string]>([
    ["with a service that lets the owner choose one", {}, "Um bot não pode começar nesta pasta agora. Escolha outra."],
    // The folder has the name of what the bot does, and there is no other to choose.
    ["with one that only makes new ones", { abilities: ["makeBots"] }, "Um bot não pode começar nesta pasta agora. Com outra função, a pasta é outra."],
  ])("is read aloud and stands by the folder, %s", async (_, options, says) => {
    const { user, service } = await open({ at: NEW_BOT, service: options });
    await user.type(field("Nome"), "Nuno");
    await user.type(field(/^Função/), "Textos");
    service.refuseNext("folderRefused", "makeBot", { folderProblem: "cannotWork" });
    await user.click(button("Criar bot"));
    const alert = await screen.findByRole("alert");
    expect(plain(alert.textContent)).toBe(says);
    expect(document.querySelector("#folder-chosen")?.closest(".field")?.contains(alert)).toBe(true);
  });
});

describe("the face", () => {
  it("changes across 6 tabs, cancels on back, and commits on Pronto", async () => {
    const { user, client } = await open({ at: NEW_BOT });
    const before = client.getState().draft?.look;
    await user.click(button("Mudar o rosto"));
    expect(window.location.hash).toBe("#/novo-bot/rosto");
    await user.click(screen.getByRole("tab", { name: "Olhos" }));
    const [first] = within(screen.getByRole("radiogroup", { name: "Olhos" })).getAllByRole("radio");
    if (first === undefined) throw new Error("no eyes");
    await user.click(first);
    await user.click(screen.getByRole("tab", { name: "Jeito" }));
    await user.click(screen.getByRole("radio", { name: /^Calmo/ }));
    // Uncommitted until Pronto.
    expect(client.getState().draft?.look).toEqual(before);
    await user.click(button("Voltar"));
    expect(window.location.hash).toBe(NEW_BOT);
    expect(client.getState().draft?.look).toEqual(before);

    await user.click(button("Mudar o rosto"));
    await user.click(screen.getByRole("tab", { name: "Olhos" }));
    const [pickedEyes] = within(screen.getByRole("radiogroup", { name: "Olhos" })).getAllByRole("radio");
    if (pickedEyes === undefined) throw new Error("no eyes");
    await user.click(pickedEyes);
    await user.click(screen.getByRole("tab", { name: "Jeito" }));
    await user.click(screen.getByRole("radio", { name: /^Calmo/ }));
    await user.click(button("Pronto"));
    expect(window.location.hash).toBe(NEW_BOT);
    expect(client.getState().draft?.look).toMatchObject({ temperament: "calm", eyes: pickedEyes.getAttribute("value") });
    expect(document.activeElement).toBe(button("Mudar o rosto"));
  });
});

describe("the folder", () => {
  const toFolder = async (opened: Opened = {}) => {
    const all = await open({ at: NEW_BOT, ...opened });
    await all.user.click(button(/^Pasta/));
    await screen.findByRole("button", { name: /^Projetos/ });
    return all;
  };

  it("is found by going through the owner's, and the page says what working there means", async () => {
    const { user, client } = await toFolder();
    await sees("Não aparecem: pastas ocultas, de programas e as que outras pessoas podem mudar.");
    await user.click(button(/^Projetos/));
    await user.click(await screen.findByRole("button", { name: /^loja-da-mostra/ }));
    await user.click(await screen.findByRole("button", { name: /^Usar “.?loja-da-mostra/ }));
    await sees("O bot vai mexer direto nos arquivos desta pasta. O que ele mudar ou apagar não volta sozinho. Guarde uma cópia.");
    await sees("Esta pasta é um projeto com git. Antes de usar o git nela, veja o que o bot mudou.");
    expect(client.getState().draft?.folder).toEqual({ kind: "use", path: "Projetos/loja-da-mostra", git: true });
    await user.click(button("Usar uma pasta nova"));
    sees_not("O bot vai mexer direto nos arquivos desta pasta.");
  });

  it("of another bot is locked, and one that holds such a folder cannot be used", async () => {
    const { user } = await toFolder();
    await user.click(button(/^Projetos/));
    await user.click(await screen.findByRole("button", { name: /^convites-da-mostra/ }));
    await toast("Pipa já trabalha nesta pasta.");
    await user.click(button("Subir para sua pasta pessoal"));
    await user.click(await screen.findByRole("button", { name: /^Documentos/ }));
    await user.click(await screen.findByRole("button", { name: /^Exposição de inverno/ }));
    await sees("Um bot já trabalha aqui dentro. Escolha outra pasta.");
    expect(screen.queryByRole("button", { name: /^Usar/ })).toBeNull();
  });

  it.each<[FolderProblem, string]>([
    [{ raw: "x-later" }, "Essa pasta não serve para um bot. Escolha outra."],
    ["cannotWork", "Um bot não pode começar nesta pasta agora. Escolha outra."],
    ["notAllowed", "Um bot não pode trabalhar nesta pasta. Escolha outra."],
  ])("that the service does not open says no more than it did: %j", async (folderProblem, says) => {
    const { user, service } = await toFolder();
    await user.click(button(/^Projetos/));
    const row = await screen.findByRole("button", { name: /^loja-da-mostra/ });
    service.refuseNext("folderRefused", "readFolders", { folderProblem });
    await user.click(row);
    expect(plain((await screen.findByRole("alert")).textContent)).toBe(says);
  });

  it("that is written and does not exist can be made", async () => {
    const { user, client } = await toFolder();
    await user.clear(field("Escreva o caminho ou escolha abaixo"));
    await user.type(field("Escreva o caminho ou escolha abaixo"), "Projetos/cartazes-2027");
    await looked();
    await sees("Esta pasta não existe no computador.");
    await user.click(button(/^Criar “.?cartazes-2027/));
    await sees("Esta pasta ainda não existe. Ela será criada junto com o bot.");
    await user.click(button(/^Usar “.?cartazes-2027/));
    expect(client.getState().draft?.folder).toEqual({ kind: "make", path: "Projetos/cartazes-2027" });
  });

  it("is named where the owner is, and a name that cannot be says why", async () => {
    const { user } = await toFolder();
    await user.click(button(/^Projetos/));
    await user.click(await screen.findByRole("button", { name: "Criar uma pasta aqui" }));
    await user.type(field("Nome da pasta nova"), ".escondida{Enter}");
    await toast("O nome não pode começar com ponto.");
    await user.clear(field("Nome da pasta nova"));
    await user.type(field("Nome da pasta nova"), "cartazes{Enter}");
    await toast("Já existe uma pasta com esse nome.");
    await user.clear(field("Nome da pasta nova"));
    await user.type(field("Nome da pasta nova"), "convites{Enter}");
    await sees("Esta pasta ainda não existe. Ela será criada junto com o bot.");
  });

  it("cannot be chosen while the computer does not answer, and is asked for again", async () => {
    const { user, service } = await open({ at: NEW_BOT });
    service.loseComputer(true);
    await user.click(button(/^Pasta/));
    await sees("O computador não respondeu.");
    service.loseComputer(false);
    await user.click(button("Tentar de novo"));
    await screen.findByRole("button", { name: /^Projetos/ });
  });

  it("that exists is not offered by a service that has no such ability", async () => {
    await open({ at: "#/novo-bot/pasta", service: { abilities: ["makeBots"] } });
    await sees("Novo bot");
    expect(screen.queryByRole("button", { name: /^Pasta/ })).toBeNull();
    await sees("Uma pasta nova");
  });
});

describe("the notice of a folder", () => {
  const notice = (id: string, folder: string, minutes: number, clientId: string = "client-blue"): SeedNotice => ({
    noticeId: FolderNoticeId(id),
    clientId: ClientId(clientId),
    deviceName: "Telefone azul",
    folderName: FolderName(folder),
    at: Timestamp(new Date(Date.now() - minutes * 60_000).toISOString()),
  });
  const JADE = BotId("bot-jade");

  it("says which bot works where and who put it there, and goes from every device", async () => {
    const { user, service } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 5)] } } });
    await sees("Pipa trabalha na sua pasta convites");
    await user.click(button("Fui eu"));
    await vi.waitFor(() => expect(document.querySelector(".strip")).toBeNull());
    expect(service.received("noticeBots")).toEqual([{ type: "noticeBots", notices: [{ botId: PIPA, noticeId: "n1" }] }]);
  });

  it("of several bots of one device is one, and leads to what to do when it was not the owner", async () => {
    const { user, service } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 9)], [JADE]: [notice("n2", "Áudios", 5)] } } });
    await sees("2 bots trabalham em pastas suas");
    await user.click(button("Não fui eu"));
    expect(window.location.hash).toBe("#/pasta-sua");
    await sees("Telefone azul já saiu");
    await user.click(button(/^Ler a conversa de .?Pipa/));
    expect(window.location.hash).toBe(`#/c/${channelOf(PIPA)}`);
    await user.click(button("Não fui eu"));
    await user.click(button("Já resolvi, tirar o aviso"));
    await toast("Aviso dispensado em todos os aparelhos.");
    await vi.waitFor(() => expect(service.received("noticeBots")).toHaveLength(1));
    expect(service.received("noticeBots")[0]).toEqual({ type: "noticeBots", notices: [{ botId: PIPA, noticeId: "n1" }, { botId: JADE, noticeId: "n2" }] });
  });

  it("goes only by a press on what the owner saw", async () => {
    const { user, service } = await open({ at: "#/pasta-sua", seed: { notices: { [PIPA]: [notice("n1", "convites", 5)] } }, guard: ANSWER_GUARD_MS });
    await user.click(button("Já resolvi, tirar o aviso"));
    await toast("A tela acabou de mudar. Os botões voltam em um segundo.");
    expect(service.received("noticeBots")).toEqual([]);
    expect(window.location.hash).toBe("#/pasta-sua");
    await act(() => new Promise((resolve) => setTimeout(resolve, ANSWER_GUARD_MS + 60)));
    await user.click(button("Já resolvi, tirar o aviso"));
    await toast("Aviso dispensado em todos os aparelhos.");
    expect(service.received("noticeBots")).toHaveLength(1);
  });

  it("is said to be dismissed only once the service answers, and the page waits for that", async () => {
    const { user, service } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 5)] } } });
    await user.click(await screen.findByRole("button", { name: "Não fui eu" }));
    service.hold("noticeBots");
    await user.click(button("Já resolvi, tirar o aviso"));
    await settled();
    sees_not("Aviso dispensado em todos os aparelhos.");
    expect(window.location.hash).toBe("#/pasta-sua");
    await sees("Pipa trabalha direto na sua pasta convites.");
    await user.click(button("Já resolvi, tirar o aviso"));
    act(() => service.letGo());
    await toast("Aviso dispensado em todos os aparelhos.");
    await vi.waitFor(() => expect(window.location.hash).toBe("#/"));
    expect(service.received("noticeBots")).toHaveLength(1);
  });

  it("stays when the service does not dismiss it, and the page says so", async () => {
    const { user, service } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 5)] } } });
    await user.click(await screen.findByRole("button", { name: "Não fui eu" }));
    service.refuseNext("invalid", "noticeBots");
    await user.click(button("Já resolvi, tirar o aviso"));
    await toast("O serviço não dispensou o aviso. Ele continua aqui.");
    expect(window.location.hash).toBe("#/pasta-sua");
    await user.click(button("Já resolvi, tirar o aviso"));
    await toast("Aviso dispensado em todos os aparelhos.");
  });

  it("stays without a connection, and nothing waits to be sent later", async () => {
    const { user, service, client } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 5)] } } });
    await user.click(await screen.findByRole("button", { name: "Não fui eu" }));
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await user.click(button("Já resolvi, tirar o aviso"));
    await toast("Sem conexão com o FoldBots. O aviso continua aqui.");
    expect(window.location.hash).toBe("#/pasta-sua");
    expect([...client.getState().pending.values()].some((c) => c.type === "noticeBots")).toBe(false);
  });

  it("that this device left cannot be dismissed here, and shows what another device did after it", async () => {
    const { user } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 9, THIS_CLIENT), notice("n2", "cartazes", 5)] } } });
    await sees("Pipa trabalha na sua pasta convites");
    await sees("Só outro aparelho seu pode dispensar este aviso.");
    expect(screen.queryByRole("button", { name: "Fui eu" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Não fui eu" })).toBeNull();
    await user.click(button("Mais 1 pasta"));
    await sees("Pipa na pasta cartazes.");
    await user.click(button("Não fui eu"));
    await sees("Pipa trabalha direto na sua pasta cartazes.");
    expect(screen.queryByRole("button", { name: /^Já resolvi/ })).toBeNull();
  });

  it("offers to show those that wait behind it, and only then reads them", async () => {
    const { user, service } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 9), notice("n2", "cartazes", 5), notice("n3", "recibos", 2)] } } });
    await sees("Pipa trabalha na sua pasta convites");
    expect(service.received("readFolderNotices")).toEqual([]);
    await user.click(button("Mais 2 pastas"));
    await sees("Pipa na pasta cartazes.");
    await sees("Pipa na pasta recibos.");
  });

  it("that this device left alone is not shown here", async () => {
    await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 9, THIS_CLIENT)] } } });
    await settled();
    expect(document.querySelector(".strip")).toBeNull();
  });

  it("stays when its bot was removed", async () => {
    const { user, service } = await open({ seed: { notices: { [PIPA]: [notice("n1", "convites", 5)] } } });
    act(() => service.removeBot(PIPA));
    await sees("Pipa trabalhou na sua pasta convites");
    await sees("Já foi removido.");
    await user.click(button("Não fui eu"));
    await sees("Pipa já saiu");
  });

  it("tells the owner that the other devices will show it", async () => {
    const { client } = await open({ at: NEW_BOT });
    act(() => client.changeDraft((d) => ({ ...d, name: "Nuno", job: "Loja", folder: { kind: "use", path: "Projetos/loja-da-mostra" as never, git: true } })));
    act(() => void client.makeBot(null));
    await toast("Seus outros aparelhos vão mostrar um aviso sobre esta pasta.");
    expect(document.querySelector(".strip")).toBeNull();
  });
});

describe("a conversation with nothing in it", () => {
  const kiko = { messages: [], channels: scenario("busy").channels.filter((c) => c.channelId === ChannelId("channel-bot-kiko")).map((c) => ({ ...c, lastMessage: null })) };
  it("says in the list that its bot is ready", async () => {
    await open({ seed: kiko });
    await sees("Pronto para o primeiro pedido.");
  });
  it("says nothing of it in the list with a service of version 4", async () => {
    await open({ seed: kiko, service: { version: 4 } });
    await sees("Kiko");
    sees_not("Pronto para o primeiro pedido.");
  });
  it("is as it was with a service of version 4", async () => {
    await open({ at: `#/c/${ChannelId("channel-bot-kiko")}`, seed: { messages: [] }, service: { version: 4 } });
    await sees("Nenhuma mensagem ainda.");
  });
});
