// Updating FoldBots, as the owner sees and does it: the row, the page in every state, the band over the app while the
// version changes, the page that loads itself again, and the notices. The clock moves only by the test's hand.
import { FolderName, FolderNoticeId, Timestamp, UpdateRunId, type Device, type UpdateOffer } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { devicesOf } from "../../mock/devices.ts";
import { BENTO, CORAL, JADE, channelOf, scenario, type ScenarioName } from "../../mock/scenario.ts";
import { MockService, type MockOptions } from "../../mock/service.ts";
import { ELSEWHERE, HERE, NEWER, TABLET, updateOf, type UpdateName, type UpdateSeed } from "../../mock/update.ts";
import { FoldClient, RECONNECT_MAX_MS, type ClientOptions } from "../core/client.ts";
import { awaitsAnswer } from "../core/model.ts";
import { CHANGE_LATE_MS, LOOK_AGAIN_MS, START_LASTS_MS } from "../core/update.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { reloadPage } from "./reload.ts";
import { ARM_MS } from "./second-press.ts";

vi.mock("./reload.ts", () => ({ reloadPage: vi.fn() }));
const reloaded = vi.mocked(reloadPage);

const PAGE = "#/ajustes/atualizacao";
const SETTINGS = "#/ajustes";
const NOW = new Date(2026, 11, 28, 14, 21);
/** The commands of version 6. */
const COMMANDS = ["lookForUpdate", "startUpdate", "leaveUpdate", "dismissUpdateNotice"] as const;
/** More than a reconnection can take. */
const BACK_MS = 2 * RECONNECT_MAX_MS;

const clients: FoldClient[] = [];
const session = new Map<string, string>();
const copied = vi.fn<(text: string) => Promise<void>>();
let width = 390;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "requestAnimationFrame", "cancelAnimationFrame", "performance", "Date"], now: NOW });
  vi.spyOn(Event.prototype, "timeStamp", "get").mockImplementation(() => performance.now());
  reloaded.mockClear();
  session.clear();
  copied.mockReset().mockResolvedValue();
  const storage = (of: Map<string, string>) => ({ getItem: (key: string) => of.get(key) ?? null, setItem: (key: string, value: string) => void of.set(key, value), removeItem: (key: string) => void of.delete(key) });
  vi.stubGlobal("sessionStorage", storage(session));
  vi.stubGlobal("localStorage", storage(new Map()));
  vi.stubGlobal("matchMedia", (query: string) => {
    const least = /min-width: (\d+)px/.exec(query)?.[1];
    return { matches: least !== undefined && width >= Number(least), addEventListener: () => {}, removeEventListener: () => {} };
  });
});
afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  window.history.replaceState(null, "", "/");
  fireEvent.blur(window);
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

interface Opened {
  at?: string;
  px?: number;
  /** The bots and the conversations. */
  day?: ScenarioName;
  devices?: readonly Device[];
  service?: MockOptions;
  client?: ClientOptions;
  before?: (service: MockService) => void;
}

/** Time that goes by, with all that happens in it. */
const pass = (ms = 50) => act(() => vi.advanceTimersByTimeAsync(ms));

/** Opens the app on a service. Called again with the same one, it is the page loaded again. */
async function visit(service: MockService, { at = PAGE, px = 390, client: options }: Opened = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const client = new FoldClient(service.transport, options);
  clients.push(client);
  client.start();
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copied } });
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={botReactions()}>
        <App />
      </BotReactionsContext>
    </ClientContext>,
  );
  await pass();
  return { service, client, updater: service.updater };
}

const open = (of: UpdateName | UpdateSeed, how: Opened = {}) => {
  const seed = { ...scenario(how.day ?? "ordinary", NOW), devices: how.devices ?? devicesOf("four", "cel", NOW) };
  const service = new MockService(seed, { schedule: () => {}, update: typeof of === "string" ? updateOf(of, NOW) : of, ...how.service });
  how.before?.(service);
  return visit(service, how);
};
const loadAgain = (service: MockService, how: Opened = {}) => {
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  return visit(service, how);
};

/** The text without the marks that keep each name's direction to itself. */
const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2068\u2069]/g, "").replaceAll("\u00a0", " ");
const card = () => screen.getByRole("article");
const title = () => plain(within(card()).getByRole("heading", { level: 2 }).textContent);
const head = () => plain(card().querySelector(".letter-head")?.textContent);
const says = () => plain(card().textContent);
const buttons = () => within(card()).queryAllByRole("button").map((b) => b.textContent);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = async (name: string | RegExp, ms?: number) => {
  // As a pointer does it: what is pressed has the focus.
  const el = button(name);
  el.focus();
  fireEvent.pointerDown(el, { pointerId: 1 });
  fireEvent.click(el, { detail: 1 });
  await pass(ms);
};
const toast = () => plain(document.querySelector(".toast")?.textContent);
const band = () => document.querySelector<HTMLElement>(".band");
const bandSays = () => plain(band()?.querySelector(".band-text > b")?.textContent);
const strip = () => document.querySelector<HTMLElement>(".strip");
const stripSays = () => [...(strip()?.querySelectorAll(".strip-text > *") ?? [])].map((el) => plain(el.textContent));
const row = () => screen.queryByRole("button", { name: /^Atualização/ });
const h1 = () => screen.getAllByRole("heading", { level: 1 }).map((h) => h.textContent);
const field = () => screen.getByRole<HTMLInputElement>("textbox", { name: /^Mensagem para/ });
const type = (el: HTMLElement, value: string) => {
  fireEvent.change(el, { target: { value } });
};
const send = (from: HTMLElement) => {
  const form = from.closest("form");
  if (form === null) throw new Error("the field is in no form");
  fireEvent.submit(form);
};
const talk = (bot: Parameters<typeof channelOf>[0]) => `#/c/${channelOf(bot)}`;
const escape = () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
/** A version that came out after the one offered. */
const newOffer: UpdateOffer = { offerId: NEWER, madeAt: Timestamp(NOW.toISOString()), changes: ["Uma mudança de agora."], moreChanges: 0 };
/** The page after it loaded itself again. */
const arrived: ClientOptions = { update: { arrived: true, read: () => [], write: () => {} } };
/** The one under way, as the button leaves it. */
const leaves = (client: FoldClient) => act(() => client.leaveUpdate(client.getState().update.now?.run?.runId ?? UpdateRunId("")));
/** Presses "Atualizar", waits as long as it must, and confirms. */
const start = async () => {
  await press("Atualizar", ARM_MS + 50);
  await press("Confirmar: atualizar");
};
/** A change that is two seconds from taking longer than usual. A clock that walks twelve minutes takes seconds of a busy machine. */
const almostLate = (): UpdateSeed => ({ ...updateOf("changing", NOW), since: Timestamp(new Date(Date.now() - CHANGE_LATE_MS + 2_000).toISOString()) });
const reconnect = () => pass(BACK_MS);

describe("the row in the settings", () => {
  it("is between the devices and the look, says which version runs, and leads to the page and back", async () => {
    await open("current", { at: SETTINGS });
    const rows = [...document.querySelectorAll(".setting")];
    expect(rows.map((r) => r.querySelector(".fb-text-strong")?.textContent)).toEqual(["Aparelhos", "Atualização", "Aparência"]);
    expect(plain(rows[1]?.textContent)).toBe("AtualizaçãoVersão de 23 de dezembro");
    await press(/^Atualização/);
    expect(window.location.hash).toBe(PAGE);
    expect(h1()).toEqual(["Atualização"]);
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
    act(() => screen.getByRole("button", { name: "Voltar aos ajustes" }).click());
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
    expect(document.activeElement).toBe(row());
  });

  it.each([
    ["offer", "Versão de 23 de dezembroNova"],
    ["computer", "Versão de 23 de dezembroNova"],
    ["fetching", "Preparando a versão nova"],
    ["building", "Preparando a versão nova"],
    ["leaving", "Cancelando"],
    ["changing", "Trocando de versão"],
    ["unknownPhase", "Atualizando"],
  ] as const)("says how far it is: %s", async (name, says) => {
    await open(name, { at: SETTINGS });
    expect(plain(row()?.textContent)).toBe(`Atualização${says}`);
  });

  it("says that it is being left from the press on", async () => {
    const { client } = await open("building", { at: SETTINGS, before: (service) => service.hold("leaveUpdate") });
    leaves(client);
    await pass();
    expect(row()?.textContent).toBe("AtualizaçãoCancelando");
  });

  it("stays beside the page on a wide screen, as the open one", async () => {
    await open("current", { px: 1440 });
    expect(row()?.getAttribute("aria-current")).toBe("true");
    expect(screen.queryByRole("button", { name: "Voltar aos ajustes" })).toBeNull();
    screen.getAllByRole("heading", { level: 1 }).at(-1)?.focus();
    escape();
    await pass();
    expect(window.location.hash).toBe("#/");
  });
});

describe("a service that does not update from here", () => {
  const services = [
    ["without the ability", { abilities: ["makeBots", "existingFolders"] }],
    ["of version 5", { version: 5 }],
    ["of version 4", { version: 4 }],
    ["of version 3", { version: 3 }],
    ["of version 2", { version: 2 }],
  ] as const;
  const goTo = async (hash: string) => {
    window.history.replaceState(null, "", hash);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
  };
  it.each(services)("%s: there is no row, no page by its address, and no command", async (_, options) => {
    const { service } = await open("finds", { service: options });
    expect(screen.queryByRole("article")).toBeNull();
    expect(h1()).not.toContain("Atualização");
    await goTo(SETTINGS);
    expect(document.querySelector(".setting")).not.toBeNull();
    expect(row()).toBeNull();
    await goTo("#/");
    await pass(LOOK_AGAIN_MS + 1_000);
    expect(COMMANDS.flatMap((type) => service.received(type))).toEqual([]);
  });

  it.each(services.slice(1))("%s: there is no notice either", async (_, options) => {
    const { service } = await open("notice", { at: "#/", service: options });
    expect(strip()).toBeNull();
    expect(COMMANDS.flatMap((type) => service.received(type))).toEqual([]);
  });

  // The contract: it tells what an update of before left, and it can be the owner's only alarm.
  it("without the ability, still shows who began an update, for the owner to answer", async () => {
    const { service } = await open("notice", { at: "#/", service: services[0][1] });
    expect(stripSays()[0]).toBe("Notebook começou uma atualização");
    expect(COMMANDS.flatMap((type) => service.received(type))).toEqual([]);
    await pass(2_000);
    await press("Entendi");
    expect(strip()).toBeNull();
    expect(COMMANDS.flatMap((type) => service.received(type)).map((c) => c.type)).toEqual(["dismissUpdateNotice"]);
  });
});

describe("the page", () => {
  it.each([
    ["looking", "Procurando", "Procurando uma versão nova…", [], ""],
    ["current", "Em dia", "Você já tem a versão mais nova.", ["Procurar de novo"], "Ela é de 23 de dezembro. O FoldBots só procura outra quando você abre esta página."],
    ["noAnswer", "Sem resposta", "Não deu para procurar.", ["Tentar de novo"], "Veja se ele está com internet. Nada mudou."],
    ["offer", "Versão nova", "Há uma versão nova, de 28 de dezembro.", ["Atualizar"], "O que mudaA conversa abre no ponto em que você parou de ler."],
    ["offerInternal", "Versão nova", "Há uma versão nova, de 28 de dezembro.", ["Atualizar"], "Só correções internas."],
    ["offerFive", "Versão nova", "Há uma versão nova, de 28 de dezembro.", ["Atualizar"], "Um bot em pausa volta mais rápido.A busca encontra palavras sem acento.O nome do canal cabe inteiro no alto da conversa.Nenhum"],
    ["offerMore", "Versão nova", "Há uma versão nova, de 28 de dezembro.", ["Atualizar"], "E mais 4 mudanças."],
    ["offerOneMore", "Versão nova", "Há uma versão nova, de 28 de dezembro.", ["Atualizar"], "E mais 1 mudança."],
    ["offerSameDay", "Versão nova", "Há uma versão nova, de 28 de dezembro, 11:40.", ["Atualizar"], ""],
    ["offerOld", "Versão nova", "Há uma versão nova, de 28 de dezembro.", ["Atualizar"], "Não deu para procurar outra mais nova agora."],
    ["fetching", "AtualizandoPasso 1 de 3", "Baixando a versão nova.", ["Cancelar a atualização"], "Começou às 14:20."],
    ["building", "AtualizandoPasso 2 de 3", "Montando a versão nova.", ["Cancelar a atualização"], "Tudo continua funcionando, e você pode sair daqui."],
    ["leaving", "Cancelando", "Cancelando a atualização…", [], "Tudo continua funcionando."],
    ["left", "Cancelada", "A atualização foi cancelada.", ["Ver a versão nova"], "Nada mudou. Você continua na versão de 23 de dezembro.Ver a versão nova"],
    ["leftElsewhere", "Cancelada", "A atualização foi cancelada.", ["Ver a versão nova"], "Cancelada às 14:20, por Notebook."],
    ["changing", "AtualizandoPasso 3 de 3", "Trocando de versão.", [], "O FoldBots volta sozinho em alguns minutos. Você não precisa fazer nada."],
    ["late", "AtualizandoPasso 3 de 3", "Está demorando mais que o normal.", ["Copiar"], "scripts/first-bot.sh status"],
    ["unknownPhase", "Atualizando", "O FoldBots está sendo atualizado.", [], "O FoldBots está sendo atualizado.Começou às 14:20."],
    ["failedNoRoom", "Não atualizou", "A atualização não deu certo, e nada mudou.", ["Tentar de novo"], "Faltou espaço no computador.Apague nele o que você não usa mais e tente de novo."],
    ["failedNetworkLost", "Não atualizou", "A atualização não deu certo, e nada mudou.", ["Tentar de novo"], "A internet do computador caiu no meio.Quando ela voltar, tente de novo."],
    ["failedCannotBuild", "Não atualizou", "A atualização não deu certo, e nada mudou.", ["Tentar de novo"], "A versão nova não pôde ser montada.Confira a internet do computador e tente de novo. Se falhar outra vez, espere a próxima versão."],
    ["failedInterrupted", "Não atualizou", "A atualização não deu certo, e nada mudou.", ["Tentar de novo"], "O computador desligou no meio.Agora que ele voltou, tente de novo."],
    ["failedUnknown", "Não atualizou", "A atualização não deu certo, e nada mudou.", ["Tentar de novo"], "O computador não disse o motivo.Tente de novo."],
    ["failedThreeTimes", "No computador", "Esta versão já falhou 3 vezes.", ["Copiar"], "scripts/first-bot.sh update"],
    ["historyChanged", "Não atualizou", "O histórico das versões mudou.", ["Copiar"], "Veja no computador antes de continuar."],
    ["historyFound", "Não atualizou", "O histórico das versões mudou.", ["Copiar"], "Se não foi você que mudou, pode ter sido outra pessoa."],
    ["computerUnknown", "No computador", "Esta atualização precisa ser feita no computador.", ["Copiar"], "É a versão de 28 de dezembro."],
    ["computer", "No computador", "Esta atualização precisa ser feita no computador.", ["Copiar"], "É a versão de 28 de dezembro. No computador, abra a pasta do FoldBots e rode este comando."],
    ["otherBuilding", "AtualizandoPasso 2 de 3", "Montando a versão nova.", ["Cancelar a atualização"], "Começou às 14:20, por Notebook."],
    ["atComputer", "AtualizandoPasso 2 de 3", "Montando a versão nova.", ["Cancelar a atualização"], "Começou às 14:20, no computador."],
  ] as const)("says what the service said: %s", async (name, of, is, presses, more) => {
    await open(name);
    expect([head(), title(), buttons()]).toEqual([of, is, presses]);
    expect(says()).toContain(more);
  });

  it("keeps on screen that the owner's own update went back, with no new look", async () => {
    const { service } = await open("wentBack");
    expect(service.received("lookForUpdate")).toEqual([]);
    expect([head(), title(), buttons()]).toEqual(["Não atualizou", "A versão nova não ligou, e o FoldBots voltou para a de 23 de dezembro.", ["Procurar de novo"]]);
  });

  it("shows no name of a version, and only its date", async () => {
    for (const name of ["offer", "failedNoRoom", "current"] as const) {
      await open(name);
      expect(document.body.textContent).not.toMatch(/offer_|version_|x-/);
      cleanup();
    }
  });

  it("looks by itself as it opens, once a minute at most, and says so to who asks sooner", async () => {
    const { service, updater } = await open({ ...updateOf("finds", NOW), finds: "nothing" });
    const looks = () => service.received("lookForUpdate").length;
    expect([looks(), title()]).toEqual([1, "Procurando uma versão nova…"]);
    act(() => updater.next());
    await pass();
    expect(title()).toBe("Você já tem a versão mais nova.");
    await press("Procurar de novo");
    expect([looks(), toast()]).toEqual([1, "Procurei há menos de um minuto. Espere um pouco."]);
    await pass(LOOK_AGAIN_MS);
    expect(looks()).toBe(1); // it never looks by itself while it stays open
    await press("Procurar de novo");
    expect([looks(), title()]).toEqual([2, "Procurando uma versão nova…"]);
  });

  it("says that the owner's own computer did not answer", async () => {
    await open("lookSilent", { before: (service) => service.loseComputer(true) });
    expect(title()).toBe("Não deu para procurar.");
    expect(says()).toContain("O computador do FoldBots não respondeu.");
  });

  it("counts who works now, and goes on counting while it is open", async () => {
    const { service, client } = await open("offer", { day: "busy" });
    expect(says()).toContain("3 bots estão trabalhando agora, e 3 esperam sua resposta.");
    expect(says()).toContain("O bot que estiver trabalhando ou esperando sua resposta na hora da troca para no meio");
    expect(document.querySelectorAll(".at-work-faces > *")).toHaveLength(3);
    act(() => {
      for (const bot of client.getState().bots) service.emit({ type: "botChanged", bot: { ...bot, activity: "idle" } });
    });
    await pass();
    expect(says()).toContain("Nenhum bot está trabalhando agora.");
    expect(says()).toContain("O bot que estiver trabalhando na hora da troca para no meio. Talvez ele continue quando o FoldBots voltar. Se não continuar, peça de novo.");
  });
});

describe("the second press", () => {
  const started = (service: MockService) => service.received("startUpdate").length;

  it("is on the same button, and counts only half a second after the question was on screen", async () => {
    const { service } = await open("offer");
    const was = button("Atualizar");
    await press("Atualizar", 100);
    expect(button("Confirmar: atualizar")).toBe(was);
    await press("Confirmar: atualizar", ARM_MS - 300);
    expect(started(service)).toBe(0);
    expect(button("Confirmar: atualizar")).toBe(was); // it asks still
    await pass(400);
    await press("Confirmar: atualizar");
    expect(started(service)).toBe(1);
    expect(title()).toBe("Baixando a versão nova.");
  });

  it("does nothing for a key that is held", async () => {
    const { service } = await open("offer");
    button("Atualizar").focus();
    const [first, again] = [fireEvent.keyDown(button("Atualizar"), { key: "Enter" }), fireEvent.keyDown(button("Atualizar"), { key: "Enter", repeat: true })];
    expect([first, again]).toEqual([true, false]); // the browser makes no click of the second
    expect(started(service)).toBe(0);
  });

  it.each([["Escape", () => { escape(); return pass(); }], ["Cancelar", () => press("Cancelar")]] as const)("is taken back by %s, which gives the focus to the button and stays on the page", async (_, back) => {
    const { service } = await open("offer");
    await press("Atualizar", ARM_MS + 50);
    await back();
    expect(window.location.hash).toBe(PAGE);
    expect(screen.queryByRole("button", { name: "Cancelar" })).toBeNull();
    expect(document.activeElement).toBe(button("Atualizar"));
    await press("Atualizar"); // asks again
    expect(button("Confirmar: atualizar")).not.toBeNull();
    expect(started(service)).toBe(0);
  });

  it("is taken back when another version came out between the two, which it then shows", async () => {
    const { service, updater } = await open("offer");
    await press("Atualizar", ARM_MS + 50);
    act(() => updater.offer(newOffer));
    await pass();
    expect(says()).toContain("Uma mudança de agora.");
    expect(toast()).toBe("Chegou uma versão ainda mais nova. Veja o que muda.");
    await press("Atualizar", ARM_MS + 50);
    expect(started(service)).toBe(0);
    await press("Confirmar: atualizar");
    expect(service.received("startUpdate").map((c) => c.offerId)).toEqual([NEWER]);
  });

  it("that the service refuses because the offer is gone starts nothing, and the page shows the new one", async () => {
    const { updater } = await open("offer", { before: (service) => service.refuseNext("offerGone", "startUpdate") });
    await start();
    act(() => updater.offer(newOffer));
    await pass();
    expect(buttons()).toEqual(["Atualizar"]);
    expect(says()).toContain("Uma mudança de agora.");
    expect(toast()).toBe("Chegou uma versão ainda mais nova. Veja o que muda.");
  });

  it("that the service refuses says so also when no other version came", async () => {
    const { service } = await open("offer");
    service.refuseNext("offerGone", "startUpdate");
    await start();
    expect(toast()).toBe("Esta versão não está mais disponível.");
    expect(buttons()).toEqual(["Atualizar"]);
  });

  it("that got no answer from the computer says so on the card, until the next one", async () => {
    const { service } = await open("offer");
    service.loseComputer(true);
    await start();
    expect(says()).toContain("A atualização não começou. O computador do FoldBots não respondeu.");
    expect(buttons()).toEqual(["Atualizar"]);
    await press("Atualizar");
    expect(says()).not.toContain("A atualização não começou.");
  });

  it("that got no answer is told of also to who left the page", async () => {
    const { service } = await open("offer", { px: 1440 });
    service.refuseNext("computerUnreachable", "startUpdate");
    await press("Atualizar", ARM_MS + 50);
    fireEvent.click(button("Confirmar: atualizar"));
    window.location.hash = talk(CORAL);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
    expect(toast()).toBe("A atualização não começou. O computador do FoldBots não respondeu.");
  });

  describe("whose answer is lost for longer than it is sent again", () => {
    const LOST = "A atualização não começou. O computador do FoldBots não respondeu.";
    const goTo = async (hash: string) => {
      window.history.replaceState(null, "", hash);
      window.dispatchEvent(new PopStateEvent("popstate"));
      await pass();
    };
    /** Yes, and then no connection for more than a minute. `then` is what the computer does meanwhile. */
    const lose = async (service: MockService, at: string, then: () => void = () => {}) => {
      await press("Atualizar", ARM_MS + 50);
      service.loseNextReply("startUpdate");
      service.refuseConnections(true);
      await press("Confirmar: atualizar");
      await goTo(at);
      act(then);
      await pass(START_LASTS_MS + 1_000);
      service.refuseConnections(false);
    };
    /** All that is said in passing while the connection comes back. */
    const saidMeanwhile = async () => {
      const said = new Set<string>();
      for (let i = 0; i < 2 * BACK_MS; i += 500) {
        await pass(500);
        said.add(toast());
      }
      return [...said].filter((text) => text !== "");
    };

    it("does not say that it did not begin, when it did", async () => {
      const { service, client } = await open("offer");
      await lose(service, "#/");
      expect(await saidMeanwhile()).toEqual([]);
      expect(client.getState().update.now?.phase).toBe("fetching");
      expect(service.received("startUpdate")).toHaveLength(1);
    });

    it("nor when it is over by then", async () => {
      const { service, updater, client } = await open("offer");
      await lose(service, "#/", () => updater.fail("noRoom"));
      expect(await saidMeanwhile()).toEqual([]);
      expect(client.getState().update.now?.last?.result).toBe("failed");
    });

    it("nor on the page, where the next offer does not say so either", async () => {
      const { service, updater } = await open("offer");
      await lose(service, PAGE);
      expect(await saidMeanwhile()).toEqual([]);
      expect(title()).toBe("Baixando a versão nova.");
      act(() => updater.fail("noRoom"));
      await pass();
      await press("Tentar de novo");
      expect(buttons()).toEqual(["Atualizar"]);
      expect(says()).not.toContain("A atualização não começou.");
    });

    it("says so when the service knows of none, also beside the one that failed before", async () => {
      const { service } = await open("failedNoRoom");
      await press("Tentar de novo");
      await press("Atualizar", ARM_MS + 50);
      service.hold("startUpdate"); // it is lost on the way
      await press("Confirmar: atualizar");
      service.refuseConnections(true);
      act(() => service.dropConnections());
      service.loseHeld();
      await goTo("#/");
      await pass(START_LASTS_MS + 1_000);
      service.refuseConnections(false);
      expect(await saidMeanwhile()).toEqual([LOST]);
    });
  });

  it("that the computer did not answer is not said any more once the service tells that it began", async () => {
    const { service, updater } = await open("offer");
    service.refuseNext("computerUnreachable", "startUpdate");
    await start();
    expect(says()).toContain("A atualização não começou.");
    act(() => updater.start(HERE)); // it had heard the owner after all
    await pass();
    act(() => updater.fail("noRoom"));
    await pass();
    await press("Tentar de novo");
    expect(says()).not.toContain("A atualização não começou.");
  });

  it("does nothing without a connection", async () => {
    const { service } = await open("offer");
    service.refuseConnections(true);
    act(() => service.dropConnections());
    await pass();
    expect(button("Atualizar").getAttribute("aria-disabled")).toBe("true");
    await press("Atualizar");
    expect(started(service)).toBe(0);
    expect(screen.queryByRole("button", { name: "Confirmar: atualizar" })).toBeNull();
  });

  it("from two devices at once brings it once, and both say who began it", async () => {
    const { service, updater } = await open("offer");
    await press("Atualizar", ARM_MS + 50);
    // The other device was faster, and its news is on the way.
    act(() => {
      updater.start(ELSEWHERE);
      fireEvent.click(button("Confirmar: atualizar"));
    });
    await pass();
    expect(service.received("startUpdate").length).toBeLessThanOrEqual(1);
    expect(title()).toBe("Baixando a versão nova.");
    expect(says()).toContain("Começou às 14:21, por Notebook.");
    expect(toast()).toBe("");
  });
});

describe("leaving the update", () => {
  it("takes one press, but not one that came with the finger that said yes", async () => {
    const { service, updater } = await open("offer");
    await start();
    await press("Cancelar a atualização", 100);
    expect(service.received("leaveUpdate")).toEqual([]);
    await pass(ARM_MS);
    service.hold("leaveUpdate");
    await press("Cancelar a atualização");
    expect([title(), buttons()]).toEqual(["Cancelando a atualização…", []]);
    act(() => service.letGo());
    await pass();
    expect([title(), buttons()]).toEqual(["Cancelando a atualização…", []]);
    act(() => updater.next());
    await pass();
    expect([head(), title(), buttons()]).toEqual(["Cancelada", "A atualização foi cancelada.", ["Ver a versão nova"]]);
    expect(says()).toContain("Nada mudou. Você continua na versão de 23 de dezembro.");
    await press("Ver a versão nova");
    expect(title()).toBe("Há uma versão nova, de 28 de dezembro.");
  });

  it("is offered to every device", async () => {
    const { service, updater } = await open("otherBuilding");
    await pass(ARM_MS + 50);
    await press("Cancelar a atualização");
    expect(service.received("leaveUpdate")).toHaveLength(1);
    act(() => updater.next());
    await pass();
    expect(title()).toBe("A atualização foi cancelada.");
  });

  it("on another device takes the button away here, and says who did it, also after the page loads again", async () => {
    const { service, updater } = await open("building");
    act(() => updater.leave(TABLET));
    await pass();
    expect([title(), buttons()]).toEqual(["Cancelando a atualização…", []]);
    act(() => updater.next());
    await pass();
    for (const again of [false, true]) {
      if (again) await loadAgain(service);
      expect(title()).toBe("A atualização foi cancelada.");
      expect(says()).toContain("Cancelada às 14:21, por Tablet da cozinha.");
    }
    cleanup();
    const other = await open("building");
    act(() => { other.updater.leave(null); other.updater.next(); });
    await pass();
    expect(says()).toContain("Cancelada às 14:21, no computador.");
  });

  it.each(["updated", "wentBack"] as const)("asked for as the version changed, and answered after, was too late: %s", async (how) => {
    const { service, updater } = await open("building");
    await pass(ARM_MS + 50);
    service.hold("leaveUpdate");
    await press("Cancelar a atualização");
    act(() => updater.change());
    await pass();
    service.letGo();
    act(() => updater.comeBack(how));
    // What is said in passing goes away before the longest wait to connect again is over.
    for (let waited = 0; waited < BACK_MS && toast() === ""; waited += 500) await pass(500);
    expect(service.received("leaveUpdate")).toHaveLength(2); // sent again, and that run is over
    expect(toast()).toBe("Não deu tempo de cancelar. A troca já tinha começado.");
  });

  it("asked for as the update failed says nothing: there was no change", async () => {
    const { service, updater } = await open("building");
    await pass(ARM_MS + 50);
    service.hold("leaveUpdate");
    await press("Cancelar a atualização");
    act(() => updater.fail("noRoom"));
    await pass();
    act(() => service.letGo());
    await pass();
    expect([title(), toast()]).toEqual(["A atualização não deu certo, e nada mudou.", ""]);
  });

  it("that the service does not know any more says nothing, for the state says how it ended", async () => {
    const { service } = await open("building");
    await pass(ARM_MS + 50);
    service.refuseNext("notFound", "leaveUpdate");
    await press("Cancelar a atualização");
    expect(toast()).toBe("");
    await pass(ARM_MS + 50);
    service.refuseNext("computerUnreachable", "leaveUpdate");
    await press("Cancelar a atualização");
    expect(toast()).toBe("Não deu para cancelar. O computador do FoldBots não respondeu.");
  });

  it("too late says so, and the change goes on", async () => {
    const { service } = await open("building");
    await pass(ARM_MS + 50);
    service.refuseNext("updateChanging", "leaveUpdate");
    await press("Cancelar a atualização");
    expect(toast()).toBe("Não deu tempo de cancelar. A troca já tinha começado.");
  });
});

describe("how it ended", () => {
  it("leads from why it failed back to the offer", async () => {
    await open("failedNoRoom");
    await press("Tentar de novo");
    expect([title(), buttons()]).toEqual(["Há uma versão nova, de 28 de dezembro.", ["Atualizar"]]);
  });

  it("copies the command that the computer needs", async () => {
    await open("computer");
    await press("Copiar");
    expect(copied).toHaveBeenCalledWith("scripts/first-bot.sh update");
    expect(toast()).toBe("Comando copiado");
  });
});

describe("while the version changes", () => {
  it("a band over whatever is open says so in place of what a lost connection says", async () => {
    const { updater } = await open("building", { at: "#/" });
    expect(band()).toBeNull();
    act(() => updater.change());
    await pass();
    expect(bandSays()).toBe("Trocando de versão");
    expect(document.body.textContent).not.toContain("Sem conexão");
    expect(document.querySelector(".home")).not.toBeNull();
  });

  it("says nothing of the connection at any moment until the service is back, also when each try takes long to fail", async () => {
    const { service, updater } = await open("building", { at: "#/" });
    Object.assign(service.transport, { connect: () => new Promise((_, reject) => setTimeout(() => reject(new Error("no answer")), 3_000)) });
    act(() => updater.change());
    const said = new Set<string>();
    for (let i = 0; i < 200; i++) {
      await pass(200);
      said.add(`${bandSays()} | ${plain(document.querySelector(".connection-banner")?.textContent)}`);
    }
    expect([...said]).toEqual(["Trocando de versão | "]);
  });

  it.each(["#/", PAGE])("is over when the service that is back no longer serves this page, which asks to be loaded again: %s", async (at) => {
    const { service, updater } = await open("building", { at });
    act(() => updater.change());
    await pass();
    service.refuseNext("unsupportedVersion", "hello");
    act(() => updater.comeBack("updated"));
    await reconnect();
    await pass(CHANGE_LATE_MS);
    expect(document.querySelector(".connection-banner")?.textContent).toContain("Esta versão do FoldBots ficou antiga para o serviço.");
    expect(document.body.textContent).not.toMatch(/Trocando de versão|Está demorando/);
  });

  it("a connection that was lost before the service said so is a lost connection", async () => {
    const { service } = await open("building", { at: "#/" });
    service.refuseConnections(true);
    act(() => service.dropConnections());
    await reconnect();
    expect(band()).toBeNull();
    expect(document.body.textContent).toContain("Sem conexão. Tentando de novo…");
  });

  it("the page of updates says it in its card, with no band", async () => {
    const { updater } = await open("building");
    act(() => updater.change());
    await pass();
    expect(band()).toBeNull();
    expect(title()).toBe("Trocando de versão.");
  });

  it("the owner goes on reading and writing, and what they send stays in the field", async () => {
    const { service, updater } = await open("building", { at: talk(CORAL) });
    act(() => updater.change());
    await pass();
    type(field(), "Uma ideia para depois");
    send(field());
    await pass();
    expect(field().value).toBe("Uma ideia para depois");
    expect(toast()).toBe("Ainda não dá para enviar. O texto continua aqui.");
    expect(service.received("postMessage")).toEqual([]);
    expect(document.querySelectorAll("[data-message]").length).toBeGreaterThan(0);
  });

  it("an answer to a bot says that it cannot go yet, and is not kept for later", async () => {
    const { service, updater } = await open("building", { at: talk(JADE), day: "busy" });
    act(() => updater.change());
    await pass();
    const answer = screen.getByRole<HTMLInputElement>("textbox", { name: /^Responder/ });
    type(answer, "A curta");
    send(answer);
    await pass();
    expect(document.querySelector(".composer-area, .composer")?.closest("section, main")?.textContent).toContain("Ainda não dá para enviar.");
    expect(answer.value).toBe("A curta");
    act(() => updater.comeBack("wentBack"));
    await reconnect();
    expect(service.received("answerBotRequest")).toEqual([]);
  });

  it("an approval cannot be given, and pressing what says no says why", async () => {
    const { service, updater } = await open("building", { at: talk(BENTO), day: "busy" });
    act(() => updater.change());
    await pass();
    expect(document.body.textContent).toContain("Ainda não dá para responder. O FoldBots volta em alguns minutos.");
    for (const approves of document.querySelectorAll<HTMLButtonElement>(".answer-approves")) expect(approves.disabled).toBe(true);
    await pass(2_000);
    await press("Negar", 2_000);
    await press("Negar?");
    expect(toast()).toBe("Ainda não dá para responder. O FoldBots volta em alguns minutos.");
    act(() => updater.comeBack("wentBack"));
    await reconnect();
    expect(service.received("answerBotRequest")).toEqual([]);
  });

  it("takes longer than usual after twelve minutes, on the band and on the page, with what to run", async () => {
    const { service } = await open(almostLate(), { at: "#/" });
    await pass(1_000);
    expect(bandSays()).toBe("Trocando de versão");
    await pass(1_500);
    expect(bandSays()).toBe("Está demorando mais que o normal");
    expect(band()?.textContent).toContain("scripts/first-bot.sh status");
    window.history.replaceState(null, "", PAGE);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
    expect([band(), title()]).toEqual([null, "Está demorando mais que o normal."]);
    expect(service.received("lookForUpdate")).toEqual([]);
  });
});

describe("the service back on another version", () => {
  /** The whole change, from the page that is open. */
  const change = async ({ updater }: { updater: MockService["updater"] }, how: "updated" | "wentBack" = "updated") => {
    act(() => updater.change());
    await pass();
    act(() => updater.comeBack(how));
    await reconnect();
  };
  const looksPass = () => pass(3_000);

  it("the page loads itself again when nothing is lost, and says which version it is now", async () => {
    const opened = await open("building", { at: "#/" });
    await change(opened);
    expect(reloaded).toHaveBeenCalledTimes(1);
    expect([...session.keys()]).toEqual(["foldbots.updated"]);
    await loadAgain(opened.service, { at: "#/", client: arrived });
    expect(toast()).toBe("Pronto. O FoldBots está na versão de 28 de dezembro.");
    expect([band(), strip()]).toEqual([null, null]);
    await looksPass();
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("the page of updates says it on its card instead", async () => {
    const { service, updater } = await open("building");
    await change({ updater });
    await loadAgain(service, { client: arrived });
    expect([head(), title(), buttons()]).toEqual(["Atualizadoagora", "O FoldBots está na versão de 28 de dezembro.", []]);
    expect(toast()).toBe("");
  });

  it("the page stays when the service came back on the same version", async () => {
    await change(await open("building", { at: "#/" }), "wentBack");
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    expect(band()).toBeNull();
  });

  it("the page waits while a text was not sent, and never takes it by itself", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    await pass(60_000);
    expect(reloaded).not.toHaveBeenCalled();
    expect(field().value).toBe("Quase pronto");
    expect(bandSays()).toBe("O FoldBots foi atualizado");
    expect(band()?.textContent).toContain("Envie ou copie o que você escreveu, e recarregue a página.");
  });

  it("also for a text of another conversation than the one on screen", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    window.history.replaceState(null, "", PAGE);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
    await change(opened);
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    expect(bandSays()).toBe("O FoldBots foi atualizado");
  });

  it("asks before a text is lost, and one press is enough once it was copied", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    await press("Recarregar", ARM_MS + 50);
    expect(reloaded).not.toHaveBeenCalled();
    expect(band()?.textContent).toContain("O texto que você escreveu vai se perder.");
    escape();
    await pass();
    expect(document.activeElement).toBe(button("Recarregar"));
    await press("Copiar o texto");
    expect(copied).toHaveBeenCalledWith("Quase pronto");
    expect(toast()).toBe("Texto copiado.");
    // What was written after the copy is not in it.
    type(field(), "Quase pronto, falta o fim");
    await press("Recarregar", ARM_MS + 50);
    expect(reloaded).not.toHaveBeenCalled();
    await press("Cancelar");
    type(field(), "Quase pronto");
    await press("Recarregar");
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("copies the answers half filled in too, and asks again when there is more since", async () => {
    const opened = await open("building", { at: talk(CORAL), day: "requests" });
    await pass(1_000);
    const [choice] = screen.getAllByRole("checkbox");
    if (choice === undefined) throw new Error("no answer to choose");
    fireEvent.click(choice);
    const words = screen.getAllByRole("textbox", { name: /^Outra resposta para/ })[0];
    if (words === undefined) throw new Error("no field for the owner's words");
    type(words, "o rótulo antigo");
    await change(opened);
    await press("Copiar o texto");
    expect(copied).toHaveBeenCalledWith("bug\no rótulo antigo");
    type(words, "o rótulo antigo, e mais um");
    await press("Recarregar", ARM_MS + 50);
    expect(reloaded).not.toHaveBeenCalled();
    expect(band()?.textContent).toContain("O texto que você escreveu vai se perder.");
  });

  it("asks also after the copy while something is filled in that no text holds", async () => {
    // The browser keeps no bot being made here, and its face is no text.
    const opened = await open("building", { at: "#/novo-bot" });
    const [name] = screen.getAllByRole("textbox");
    if (name === undefined) throw new Error("no field for the name");
    type(name, "Revisora");
    await change(opened);
    await press("Copiar o texto");
    await press("Recarregar", ARM_MS + 50);
    expect(reloaded).not.toHaveBeenCalled();
    await press("Confirmar: recarregar");
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("waits for the answer to what the owner just asked for, which is no text", async () => {
    const opened = await open("building", { at: "#/", devices: devicesOf("new", "cel", NOW) });
    await pass(2_000);
    opened.service.hold("noticeDevice");
    await press("Fui eu");
    await change(opened);
    await looksPass();
    expect(opened.client.getState().update.now?.running.versionId).not.toBe(opened.client.getState().update.first);
    expect([reloaded.mock.calls.length, band()]).toEqual([0, null]);
    act(() => opened.service.letGo());
    await looksPass();
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  /** Every field where the owner writes, by its file. A field that is new goes here, or the count below fails. */
  interface Field { readonly called: string; readonly how: Opened; readonly find: () => Promise<HTMLElement> | HTMLElement }
  const box = (name: string | RegExp) => () => screen.getByRole("textbox", { name });
  const folderPath = box("Escreva o caminho ou escolha abaixo");
  const FIELDS: Record<string, readonly Field[]> = {
    "Conversation.tsx": [{ called: "a message", how: { at: talk(CORAL) }, find: field }],
    "Letter.tsx": [{ called: "the note of a refusal", how: { at: talk(BENTO), day: "away" }, find: async () => { await press("Negar com um recado"); return box(/^Recado para/)(); } }],
    "Questions.tsx": [{ called: "the owner's own answer", how: { at: talk(CORAL), day: "requests" }, find: () => screen.getAllByRole("textbox", { name: /^Outra resposta para/ })[0] as HTMLElement }],
    "QuickBot.tsx": [
      { called: "a bot's name", how: { at: "#/novo-bot" }, find: () => document.querySelector("#bot-name") as HTMLElement },
      { called: "a bot's job", how: { at: "#/novo-bot" }, find: () => document.querySelector("#bot-job") as HTMLElement },
    ],
    "GuidedBot.tsx": [
      { called: "the first bot's name", how: { at: "#/novo-bot", day: "empty" }, find: async () => { await press("Continuar"); return document.querySelector("#bot-name") as HTMLElement; } },
      { called: "the first bot's job", how: { at: "#/novo-bot", day: "empty" }, find: async () => { await press("Continuar"); type(document.querySelector("#bot-name") as HTMLElement, "Revisora"); await press("Continuar"); return document.querySelector("#bot-job") as HTMLElement; } },
    ],
    "ChannelPage.tsx": [{ called: "a channel's name", how: { at: "#/novo-canal", service: { abilities: ["makeBots", "existingFolders", "updates", "channels"] } }, find: () => document.querySelector("#channel-name") as HTMLElement }],
    "EditBot.tsx": [
      { called: "a bot's new name", how: { at: `#/bot/${CORAL}`, service: { abilities: ["makeBots", "existingFolders", "updates", "editBots"] } }, find: () => document.querySelector("#bot-name") as HTMLElement },
      { called: "a bot's new job", how: { at: `#/bot/${CORAL}`, service: { abilities: ["makeBots", "existingFolders", "updates", "editBots"] } }, find: () => document.querySelector("#bot-job") as HTMLElement },
    ],
    "BotFolder.tsx": [
      { called: "the path of a folder", how: { at: "#/novo-bot/pasta" }, find: folderPath },
      { called: "the name of a new folder", how: { at: "#/novo-bot/pasta" }, find: async () => { await press(/^Projetos/); await press("Criar uma pasta aqui"); return box("Nome da pasta nova")(); } },
    ],
  };
  /** Fields that hold nothing the owner would send: why each does not hold the page. */
  const NOT_SENT: Record<string, string> = {
    "BotFields.tsx": "it draws the lines that the pages of a bot count for themselves",
    "Home.tsx": "a search finds what is on screen, and goes nowhere",
    "EntryPage.tsx": "a device names itself before there is a space, and a page with no space does not load itself again",
  };

  it("knows every field where the owner writes", () => {
    const sources = import.meta.glob<string>(["./*.tsx", "!./*.test.tsx"], { query: "?raw", import: "default", eager: true });
    const isChoice = (tag: string) => /type=("radio"|"checkbox"|\{multiple \? "checkbox" : "radio"\})/.test(tag);
    const found = Object.entries(sources).flatMap(([path, source]) => {
      const tags = [...source.matchAll(/<(?:input|textarea|Line)\b[^]*?\/>|contentEditable/g)].filter(([tag]) => !isChoice(tag));
      return tags.length === 0 ? [] : [[path.replace("./", ""), tags.length] as const];
    });
    expect(Object.fromEntries(found)).toEqual({ ...Object.fromEntries(Object.entries(FIELDS).map(([file, fields]) => [file, fields.length])), ...Object.fromEntries(Object.keys(NOT_SENT).map((file) => [file, 1])) });
  });

  it.each(Object.values(FIELDS).flat().map((f) => [f.called, f] as const))("does not take from the owner %s, typed and not sent", async (_, { how, find }) => {
    const opened = await open("building", how);
    await pass(1_000);
    type(await find(), "o que eu escrevi");
    await pass(1_000);
    await change(opened);
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    expect(bandSays()).toBe("O FoldBots foi atualizado");
    await press("Copiar o texto");
    expect(copied.mock.lastCall?.[0]).toContain("o que eu escrevi");
  });

  it("does not take the bots that the owner chose for a channel, which no copy holds", async () => {
    const opened = await open("building", { at: "#/novo-canal", service: { abilities: ["makeBots", "existingFolders", "updates", "channels"] } });
    await pass(1_000);
    const [bot] = screen.getAllByRole("checkbox");
    if (bot === undefined) throw new Error("no bot to choose");
    fireEvent.click(bot);
    await change(opened);
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    await press("Copiar o texto");
    await press("Recarregar", ARM_MS + 50);
    expect(reloaded).not.toHaveBeenCalled();
    fireEvent.click(bot); // out again: there is nothing to lose
    await looksPass();
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("waits for an unconfirmed face before reloading", async () => {
    const opened = await open("building", { at: "#/novo-bot/rosto" });
    await pass(1000);
    fireEvent.click(screen.getByRole("tab", { name: "Jeito" }));
    const [other] = screen.getAllByRole("radio", { checked: false });
    if (!other) throw new Error("No other temperament");
    fireEvent.click(other);
    await change(opened);
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    expect(bandSays()).toBe("O FoldBots foi atualizado");
  });

  it("does not take a folder that the owner named and did not choose yet, and lets go of a path they gave up", async () => {
    const opened = await open("building", { at: "#/novo-bot/pasta" });
    await pass(1_000);
    await press(/^Projetos/);
    await press("Criar uma pasta aqui");
    const name = box("Nome da pasta nova")();
    type(name, "revisões");
    send(name);
    await change(opened);
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    await press("Copiar o texto");
    expect(copied).toHaveBeenLastCalledWith("Projetos/revisões");
    cleanup();
    const other = await open("building", { at: "#/novo-bot/pasta" });
    await pass(1_000);
    type(folderPath(), "Projetos/meia palavra");
    await press(/^Projetos/); // a tap in the list writes over it
    await change(other);
    await looksPass();
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("loses the text only at a second press", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    await press("Recarregar", 100);
    await press("Confirmar: recarregar", 100);
    expect(reloaded).not.toHaveBeenCalled();
    await pass(ARM_MS);
    await press("Confirmar: recarregar");
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("loads again by itself once the message is accepted, and not before", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    opened.service.hold("postMessage"); // it goes, and its answer waits
    send(field());
    await looksPass();
    expect(field().value).toBe("");
    expect(reloaded).not.toHaveBeenCalled();
    act(() => opened.service.letGo());
    await looksPass();
    expect(opened.service.received("postMessage").map((c) => c.text)).toContain("Quase pronto");
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("waits while a message that the service refused is still there to send again", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    opened.service.refuseNext("invalid", "postMessage");
    send(field());
    await looksPass();
    expect(document.body.textContent).toContain("Não enviada.");
    expect(reloaded).not.toHaveBeenCalled();
    expect(bandSays()).toBe("O FoldBots foi atualizado");
  });

  it("does not take the page from who erased one text to write another", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    type(field(), "");
    await pass(1_100);
    type(field(), "Melhor assim");
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    type(field(), "");
    await looksPass();
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("waits for a connection, for the service gives the page", async () => {
    const opened = await open("building", { at: talk(CORAL) });
    type(field(), "Quase pronto");
    await change(opened);
    opened.service.refuseConnections(true);
    act(() => opened.service.dropConnections());
    type(field(), "");
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    opened.service.refuseConnections(false);
    await reconnect();
    await looksPass();
    expect(reloaded).toHaveBeenCalledTimes(1);
  });

  it("waits for a bot that is being filled in", async () => {
    const opened = await open("building", { at: "#/novo-bot" });
    const [name] = screen.getAllByRole("textbox");
    if (name === undefined) throw new Error("no field for the name");
    type(name, "Revisora");
    await change(opened);
    await looksPass();
    expect(reloaded).not.toHaveBeenCalled();
    expect(bandSays()).toBe("O FoldBots foi atualizado");
    await press("Copiar o texto");
    expect(copied).toHaveBeenCalledWith("Revisora");
  });

  it.each(["fetching", "building", "changing"] as const)("a page loaded again in the middle goes on from there: %s", async (phase) => {
    const { service, updater } = await open("offer");
    await start();
    if (phase !== "fetching") act(() => updater.next());
    if (phase === "changing") {
      act(() => updater.next());
      await pass();
      expect(title()).toBe("Trocando de versão.");
      act(() => updater.comeBack("updated")); // until then there is no page to load
    }
    await loadAgain(service, { ...(phase === "changing" && { client: arrived }) });
    expect(title()).toBe({ fetching: "Baixando a versão nova.", building: "Montando a versão nova.", changing: "O FoldBots está na versão de 28 de dezembro." }[phase]);
  });
});

describe("a screen reader", () => {
  it("hears each step once, by the title of what is on screen", async () => {
    const { service, updater } = await open("offer");
    const heard: string[] = [];
    const regions = () => [...document.querySelectorAll('[role="status"]')];
    const seen = new MutationObserver((changes) => {
      const at = new Set(changes.map((c) => (c.target instanceof Element ? c.target : c.target.parentElement)?.closest('[role="status"]')));
      for (const region of at) if (region != null && region.textContent !== "") heard.push(plain(region.textContent));
    });
    for (const region of regions()) seen.observe(region, { childList: true, characterData: true, subtree: true });
    act(() => updater.start(ELSEWHERE));
    await pass();
    act(() => updater.next());
    await pass(3_000);
    act(() => { service.emit({ type: "updateChanged", update: { ...updater.update, phase: "changing", since: almostLate().since } }); });
    await pass();
    await pass(3_000);
    seen.disconnect();
    expect(heard).toEqual(["Baixando a versão nova.", "Montando a versão nova.", "Trocando de versão.", "Está demorando mais que o normal."]);
  });

  it("hears the band once, and which step is the one of now", async () => {
    const { updater } = await open("building", { at: "#/" });
    act(() => updater.change());
    await pass();
    const says = [...document.querySelectorAll('[role="status"]')].map((el) => el.textContent).filter((text) => text !== "");
    expect(says).toEqual(["Trocando de versão"]);
    window.history.replaceState(null, "", PAGE);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
    const steps = [...document.querySelectorAll(".steps li")];
    expect(steps.map((li) => li.getAttribute("aria-current"))).toEqual([null, null, "step"]);
    for (const dots of document.querySelectorAll(".dots")) expect(dots.closest('[aria-hidden="true"]')).not.toBeNull();
  });

  it("keeps its place when the card under it changes", async () => {
    const { updater } = await open("building");
    button("Cancelar a atualização").focus();
    act(() => updater.change());
    await pass();
    expect(document.activeElement).not.toBe(document.body);
    expect(document.activeElement?.closest(".update-page")).not.toBeNull();
  });
});

describe("the notice of an update", () => {
  const home = { at: "#/" } as const;

  it("tells the other devices who began it, and stays until one of them answers", async () => {
    const { service, updater } = await open("offer", home);
    act(() => updater.start(ELSEWHERE));
    await pass();
    expect(stripSays()).toEqual(["Notebook começou uma atualização", "Hoje, 14:21"]);
    act(() => { updater.leave(ELSEWHERE); updater.next(); });
    await pass(5_000);
    expect(stripSays()[0]).toBe("Notebook começou uma atualização"); // also once it is over
    await press("Entendi");
    expect(strip()).toBeNull();
    expect(service.received("dismissUpdateNotice")).toHaveLength(1);
  });

  it("leads who does not know the device to the devices, and stays", async () => {
    const { service } = await open("notice", home);
    await pass(2_000);
    await press("Não fui eu");
    expect(window.location.hash).toBe("#/ajustes/aparelhos");
    expect(service.received("dismissUpdateNotice")).toEqual([]);
  });

  it("whose answer waited is not sent to a service that came back older, which would close the connection over it", async () => {
    const { service, client } = await open("notice", home);
    await pass(2_000);
    service.hold("dismissUpdateNotice");
    await press("Entendi");
    act(() => service.dropConnections());
    const older = new MockService(scenario("ordinary", NOW), { schedule: () => {}, version: 5 });
    Object.assign(service.transport, older.transport);
    await reconnect();
    expect(client.getState()).toMatchObject({ status: "live", serviceVersion: 5 });
    expect(older.received("dismissUpdateNotice")).toEqual([]);
    expect(awaitsAnswer(client.getState())).toBe(false);
  });

  it("goes while the version changes, and comes back after", async () => {
    const { updater } = await open("otherBuilding", home);
    expect(strip()).not.toBeNull();
    act(() => updater.change());
    await pass();
    expect(strip()).toBeNull();
    act(() => updater.comeBack("wentBack"));
    await reconnect();
    expect(stripSays()[0]).toBe("Notebook começou uma atualização");
  });

  it("is not shown to the device that began it, which can dismiss none", async () => {
    const { service, updater } = await open("offer");
    await start();
    window.history.replaceState(null, "", "#/");
    window.dispatchEvent(new PopStateEvent("popstate"));
    await pass();
    expect(updater.update.notices).toHaveLength(1);
    expect(strip()).toBeNull();
    expect(service.received("dismissUpdateNotice")).toEqual([]);
  });

  it("behind one of this device is shown and dismissed as any other, and counts no other", async () => {
    await open("noticeBehind", home);
    expect(stripSays()).toEqual(["Tablet da cozinha começou uma atualização", "Hoje, 14:20"]);
    await pass(2_000);
    await press("Entendi");
    expect(strip()).toBeNull();
  });

  it("does not count one of this device that waits behind it", async () => {
    const { updater } = await open("notice", home);
    act(() => { updater.offer(newOffer); updater.start(HERE); });
    await pass();
    expect(stripSays()).toEqual(["Notebook começou uma atualização", "Hoje, 14:20"]);
  });

  it("is in one queue with the new devices, from the oldest to the newest", async () => {
    // "Notebook" came in before or after, by the hour of each.
    const fresh = devicesOf("new", "cel", NOW);
    const newest = fresh.find((d) => !d.noticed);
    const at = (minutes: number) => new Date(NOW.getTime() - minutes * 60_000).toISOString() as Device["addedAt"];
    const withHour = (minutes: number) => fresh.map((d) => (d === newest ? { ...d, addedAt: at(minutes) } : d));
    await open("notice", { ...home, devices: withHour(10) });
    expect(stripSays()[0]).not.toContain("começou uma atualização");
    expect(stripSays()[1]).toContain("1 de 2");
    cleanup();
    await open("notice", { ...home, devices: withHour(0) });
    expect(stripSays()[0]).toBe("Notebook começou uma atualização");
    expect(stripSays()[1]).toContain("1 de 2");
  });

  it("counts those that the service holds behind it, and shows the next as one is dismissed", async () => {
    const { updater } = await open("offer", home);
    act(() => { updater.start(ELSEWHERE); updater.fail("noRoom"); updater.start(TABLET); });
    await pass();
    expect(stripSays()).toEqual(["Notebook começou uma atualização", "1 de 2. Hoje, 14:21"]);
    await pass(2_000);
    await press("Entendi");
    expect(stripSays()[0]).toBe("Tablet da cozinha começou uma atualização");
  });

  it("that it failed, with no page to say why, does not stand before the folder that a bot got", async () => {
    const folder = { noticeId: FolderNoticeId("folder_notice"), clientId: ELSEWHERE.clientId, deviceName: "Notebook", at: Timestamp(NOW.toISOString()), folderName: FolderName("segredos"), waiting: 0 };
    const seed = { ...scenario("ordinary", NOW), devices: devicesOf("four", "cel", NOW), notices: { [CORAL]: [folder] } };
    const service = new MockService(seed, { schedule: () => {}, update: updateOf("failedInterrupted", NOW), abilities: ["makeBots", "existingFolders"] });
    await visit(service, home);
    expect(stripSays()).toEqual(["Coral trabalha na sua pasta segredos", "Às 14:21, por Notebook"]);
    // It was not read: it is told once there is a page again.
    service.offer(["makeBots", "existingFolders", "updates"]);
    act(() => service.dropConnections());
    await reconnect();
    expect(stripSays()[0]).toBe("A atualização não deu certo");
    await pass(2_000);
    await press("Ver o motivo");
    expect(says()).toContain("O computador desligou no meio.");
  });

  it("tells the device that began it, on another page, that it failed, and leads to why", async () => {
    await open("failedNoRoom", home);
    expect(stripSays()).toEqual(["A atualização não deu certo", "Nada mudou."]);
    await pass(2_000);
    await press("Ver o motivo");
    expect(says()).toContain("Faltou espaço no computador.");
    cleanup();
    await open("wentBack", home);
    expect(stripSays()).toEqual(["A versão nova não ligou", "O FoldBots voltou para a de 23 de dezembro."]);
    cleanup();
    await open("failedElsewhere", home);
    expect(strip()).toBeNull();
  });
});
