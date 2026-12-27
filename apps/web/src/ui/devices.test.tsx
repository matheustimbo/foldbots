// The owner's devices, as the owner reads and changes them: the settings, the list in both orders, a removal and what
// it leaves to look at, the link for another device, and the notice of one that came in.
import { ClientId, type Device } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { devicesOf, type DeviceSet } from "../../mock/devices.ts";
import { MUSGO, channelOf, scenario } from "../../mock/scenario.ts";
import { DEVICES_MAX, LINKS_A_MINUTE, MockService, THIS_CLIENT, type MockOptions } from "../../mock/service.ts";
import { BUSY_TRIES, FoldClient, type ClientOptions } from "../core/client.ts";
import type { RemovedDevice } from "../core/devices.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { ARM_MS } from "./second-press.ts";
import { isolate } from "./text.tsx";

const DEVICES = "#/ajustes/aparelhos";
const ADD = `${DEVICES}/adicionar`;
const ORIGIN = "https://lume.example";

const clients: FoldClient[] = [];
/** What the browser keeps. jsdom keeps nothing on this page. */
const kept = new Map<string, string>();
const copied = vi.fn<(text: string) => Promise<void>>();
let width = 390;

beforeEach(() => {
  kept.clear();
  copied.mockClear();
  copied.mockImplementation(() => Promise.resolve());
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value) });
  vi.stubGlobal("matchMedia", (query: string) => {
    const least = /min-width: (\d+)px/.exec(query)?.[1];
    return { matches: least !== undefined && width >= Number(least), addEventListener: () => {}, removeEventListener: () => {} };
  });
});
afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  window.history.replaceState(null, "", "/");
  fireEvent.blur(window); // a key that is held does not go on into the next test
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

interface Opened {
  set?: DeviceSet;
  /** Which of them this browser is. */
  me?: string;
  devices?: readonly Device[];
  at?: string;
  px?: number;
  /** How long a press waits to count as the second, in ms. */
  wait?: number;
  service?: MockOptions;
  /** Where another device reaches the service. Null: it does not say. */
  address?: string | null;
  client?: Partial<ClientOptions>;
}

async function open({ set = "four", me = "cel", devices, at = DEVICES, px = 390, wait = 0, address = ORIGIN, service: served, client: more }: Opened = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const service = new MockService({ ...scenario("busy"), devices: devices ?? devicesOf(set, me) }, { schedule: () => {}, ...(address !== null && { address }), ...served });
  const client = new FoldClient(service.transport, { origin: ORIGIN, ...more });
  clients.push(client);
  client.start();
  const user = userEvent.setup();
  vi.spyOn(navigator.clipboard, "writeText").mockImplementation(copied);
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={botReactions()}>
        <GuardContext value={wait}>
          <App />
        </GuardContext>
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  return { service, client, user };
}

type User = Awaited<ReturnType<typeof open>>["user"];
/** The text without the marks that keep each name's direction to itself. */
const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2068\u2069]/g, "").replaceAll("\u00a0", " ");
const h1 = () => screen.getAllByRole("heading", { level: 1 }).map((h) => h.textContent);
const items = () => [...document.querySelectorAll<HTMLElement>(".devices > li")];
const names = () => items().map((item) => plain(item.querySelector(".row-text > :first-child")?.textContent));
const item = (name: string) => {
  const found = items()[names().indexOf(name)];
  if (found === undefined) throw new Error(`no device is called ${name}: ${names().join(", ")}`);
  return found;
};
const line = (name: string) => plain(item(name).querySelector(".device-hint")?.textContent);
const end = (name: string) => plain(item(name).querySelector(".row-end")?.textContent);
const row = (name: string) => within(item(name)).getByRole("button", { name: new RegExp(`^\u2068?${name}`) });
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const toast = (text: string) => vi.waitFor(() => expect(plain(document.querySelector(".toast")?.textContent)).toBe(text));
const card = () => screen.getByRole("article");
const cardSays = (text: string) => vi.waitFor(() => expect(plain(within(card()).getByRole("heading", { level: 2 }).textContent)).toBe(text));
const cardHead = () => plain(card().querySelector(".letter-head")?.textContent);
/** For a wait that a busy machine makes longer than the second it has by default. What it waits for ends it, and how soon that is drawn is the machine's to say. */
const drawn = { timeout: 4000 };
const shown = () => act(() => new Promise((resolve) => setTimeout(resolve, 60)));
/** Opens a device and presses twice, as the owner does it. */
const remove = async (user: User, name: string) => {
  await user.click(row(name));
  await user.click(within(item(name)).getByRole("button", { name: /^Remover/ }));
  await shown();
  await user.click(within(item(name)).getByRole("button", { name: /^Confirmar/ }));
};
const effect = (name: string) => plain(item(name).querySelector(".device-effect > p")?.textContent);
const back = () =>
  act(async () => {
    const moved = new Promise((resolve) => window.addEventListener("popstate", resolve, { once: true }));
    window.history.back();
    await moved;
  });

describe("the settings", () => {
  it("are the fifth place in the navigation drawer, which leads to settings and back", async () => {
    const { user } = await open({ at: "#/" });
    await user.click(button("Lugares"));
    const places = within(screen.getByRole("navigation"));
    expect(places.getAllByRole("listitem").slice(0, 5).map((li) => li.querySelector(".drawer-item-label")?.textContent)).toEqual(["Bots", "Tarefas", "Rotinas", "Biblioteca", "Ajustes"]);
    await user.click(places.getByRole("button", { name: "Ajustes" }));
    expect(window.location.hash).toBe("#/ajustes");
    expect(h1()).toEqual(["Ajustes"]);
    const entries = history.length;
    await user.click(button("Voltar ao início"));
    await vi.waitFor(() => expect(h1()).toEqual(["Lume"]));
    expect(history.length).toBe(entries);
  });

  it("say how many devices open the app, and lead to them and back to their row", async () => {
    const { user } = await open({ at: "#/ajustes" });
    await user.click(button("Aparelhos4 podem abrir o FoldBots"));
    expect(window.location.hash).toBe(DEVICES);
    expect(h1()).toEqual(["Aparelhos"]);
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
    await user.click(button("Voltar aos ajustes"));
    await vi.waitFor(() => expect(h1()).toEqual(["Ajustes"]));
    expect(document.activeElement).toBe(button(/^Aparelhos/));
  });

  it("say nothing of devices with a service that has none to tell, not even at their address", async () => {
    await open({ service: { version: 3 } });
    expect(h1()).toEqual(["Ajustes"]);
    expect(screen.queryByRole("button", { name: /^Aparelhos/ })).toBeNull();
    expect(button(/^Aparência/)).toBeTruthy();
  });

  it("stand beside what they open, from the width of an open foldable", async () => {
    const { user } = await open({ at: "#/ajustes", px: 720 });
    expect(screen.getByText("Escolha um ajuste na lista.")).toBeTruthy();
    await user.click(button(/^Aparelhos/));
    expect(h1()).toEqual(["Ajustes", "Aparelhos"]);
    expect(button(/^Aparelhos/).getAttribute("aria-current")).toBe("true");
    expect(screen.queryByRole("button", { name: "Voltar aos ajustes" })).toBeNull();
  });
});

describe("the devices", () => {
  it("come by last use, this one first, each with who let it in and when", async () => {
    await open();
    expect(screen.getByText("4 podem abrir o FoldBots")).toBeTruthy();
    expect(names()).toEqual(["Celular", "Computador", "Notebook", "Tablet da cozinha"]);
    expect(end("Celular")).toBe("Este aparelhoem uso agora");
    expect(end("Tablet da cozinha")).toBe("visto ontem");
    expect(line("Celular")).toMatch(/^Por Notebook, \d+ [a-z]{3}/);
    expect(line("Computador")).toMatch(/^Entrou em \d+ [a-z]{3}/);
  });

  it("stand under who let them in when the owner says so, and this browser remembers it", async () => {
    const { user } = await open({ set: "twelve" });
    expect(button("Usados há pouco").getAttribute("aria-pressed")).toBe("true");
    await user.click(button("Quem deixou entrar"));
    expect(names()).toEqual([
      "Computador", "Notebook", "Celular", "Celular antigo", "Tablet da cozinha", "TV da sala",
      "Computador do escritório", "Notebook do escritório", "Celular do escritório", "Tablet da mostra", "Celular reserva da equipe de montagem", "Monitor da recepção",
    ]);
    expect(items().map((li) => li.style.getPropertyValue("--in"))).toEqual(["0px", "26px", "52px", "78px", "26px", "26px", "0px", "26px", "52px", "78px", "78px", "52px"]);
    // The line on screen says who; to a screen reader, the words do.
    expect(line("Celular")).toMatch(/^Entrou em .*, por Notebook$/);
    cleanup();
    await open({ set: "twelve" });
    expect(button("Quem deixou entrar").getAttribute("aria-pressed")).toBe("true");
    expect(names()[0]).toBe("Computador");
  });

  it("stop moving right at the fifth in a chain, which says in words who let it in", async () => {
    const { user } = await open({ set: "deep" });
    await user.click(button("Quem deixou entrar"));
    const [fourth, fifth] = [item("Tablet da mostra"), item("Celular reserva da equipe de montagem")];
    expect([fourth, fifth].map((li) => li.style.getPropertyValue("--in"))).toEqual(["78px", "78px"]);
    expect([fourth, fifth].map((li) => li.querySelector(".line-turn") !== null)).toEqual([true, false]);
    expect(line("Celular reserva da equipe de montagem")).toMatch(/^Por Tablet da mostra, /);
  });

  it("are one device alone, with what to do about it", async () => {
    await open({ set: "one", me: "pc" });
    expect(screen.getByText("Só este pode abrir o FoldBots")).toBeTruthy();
    expect(screen.getByText("Adicione outro para usar o FoldBots nele também.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Quem deixou entrar" })).toBeNull();
  });

  it("open one at a time, in their place", async () => {
    const { user } = await open();
    await user.click(row("Computador"));
    const facts = () => [...document.querySelectorAll("dl > div")].map((fact) => [plain(fact.querySelector("dt")?.textContent), plain(fact.querySelector("dd")?.textContent)]);
    expect(facts()).toEqual([
      ["Quem deixou entrar", "Nenhum dos atuais"],
      ["Deixou entrar", "Notebook, Tablet da cozinha"],
      ["Entrou", expect.stringMatching(/18:20$/)],
      ["Visto por último", "agora"],
    ]);
    await user.click(row("Celular"));
    expect(document.querySelectorAll(".device-detail")).toHaveLength(1);
    expect(facts()[0]).toEqual(["Quem deixou entrar", "Notebook"]);
    await user.click(row("Celular"));
    expect(document.querySelector(".device-detail")).toBeNull();
  });

  it("draws a name as text, whatever it holds, and names one that shows nothing", async () => {
    const [first, ...others] = devicesOf("four", "cel");
    const hostile = "<img src=x onerror=alert(1)>\u202etnirp";
    const devices = [{ ...first, name: hostile } as Device, ...others.map((d, i) => (i === 0 ? { ...d, name: "\u200b\u2063" } : d))];
    await open({ devices });
    expect(document.querySelector("img")).toBeNull();
    expect(document.body.textContent).toContain("<img src=x onerror=alert(1)>");
    expect(document.body.textContent).not.toContain("\u202e");
    expect(names()).toContain("Aparelho sem nome");
  });
});

describe("the removal of a device", () => {
  it.each([
    ["Tablet da cozinha", "four", "O acesso acaba na hora."],
    ["Computador", "four", "O acesso acaba na hora. Os 2 que entraram por ele continuam dentro. Em seguida, você decide um por um."],
    ["Notebook", "four", "O acesso acaba na hora. Este aparelho entrou por ele e continua dentro."],
    ["Celular", "four", "Você sai do FoldBots neste aparelho, na hora. Para voltar, ele vai precisar de um link novo."],
  ] as const)("says what %s takes with it before the first press", async (name, set, says) => {
    const { user } = await open({ set });
    await user.click(row(name));
    expect(effect(name)).toBe(says);
  });

  it("says of the last device that only the computer brings it back", async () => {
    const { user } = await open({ set: "one", me: "pc" });
    await user.click(row("Computador"));
    expect(effect("Computador")).toBe("É o único aparelho dentro. Se ele sair, a volta é só com o comando no computador.");
    expect(button("Remover este aparelho")).toBeTruthy();
  });

  it("takes two presses, and a nervous double tap is only the first", async () => {
    const { service, user } = await open({ wait: 700 });
    await user.click(row("Tablet da cozinha"));
    await user.dblClick(button("Remover"));
    expect(button("Confirmar: remover").dataset.asks).toBe("true");
    expect(end("Tablet da cozinha")).toBe("Vai sairvisto ontem");
    await shown();
    await user.click(button("Confirmar: remover"));
    expect(service.received("removeDevice"), "still within the half second").toEqual([]);
    await act(() => new Promise((resolve) => setTimeout(resolve, ARM_MS)));
    await user.click(button("Confirmar: remover"));
    await vi.waitFor(() => expect(service.received("removeDevice")).toEqual([{ type: "removeDevice", clientId: ClientId("client-kitchen") }]));
    await toast("Tablet da cozinha saiu.");
    expect(names()).toEqual(["Celular", "Computador", "Notebook"]);
    expect(document.activeElement, "the button that had the focus went with its device").toBe(document.querySelector(".page-scroll"));
  });

  it("does not take a held key as two presses", async () => {
    const { service, user } = await open();
    await user.click(row("Tablet da cozinha"));
    button("Remover").focus();
    await user.keyboard("{Enter}");
    await shown();
    for (let i = 0; i < 5; i++) expect(fireEvent.keyDown(button("Confirmar: remover"), { key: "Enter", repeat: true }), "the browser makes no click of it").toBe(false);
    expect(service.received("removeDevice")).toEqual([]);
  });

  it("is taken back by the button, by Escape and by the other order, and the device stays open", async () => {
    const { service, user } = await open();
    await user.click(row("Tablet da cozinha"));
    for (const takeBack of [() => user.click(button("Cancelar")), () => user.keyboard("{Escape}")]) {
      await user.click(button("Remover"));
      expect(screen.getByText("Toque de novo no mesmo botão para confirmar.").getAttribute("role")).toBe("status");
      await takeBack();
      expect(document.activeElement).toBe(button("Remover"));
    }
    await user.click(button("Remover"));
    await user.click(button("Quem deixou entrar"));
    expect(within(item("Tablet da cozinha")).getByRole("button", { name: "Remover" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Cancelar" })).toBeNull();
    expect(service.received("removeDevice")).toEqual([]);
  });

  it("shows whom the device had let in, away from the list, and asks nothing about them again once kept", async () => {
    const { service, user } = await open({ set: "twelve", me: "note" });
    await remove(user, "Celular do escritório");
    await cardSays("2 aparelhos entraram por Celular do escritório.");
    expect(cardHead()).toBe("Celular do escritório saiu");
    expect(within(card()).getByText("Eles continuam dentro. Remova os que você não reconhecer.")).toBeTruthy();
    expect(document.activeElement).toBe(card());
    expect(within(card()).getAllByRole("listitem").map((li) => plain(li.querySelector("b")?.textContent))).toEqual(["Tablet da mostra", "Celular reserva da equipe de montagem"]);
    expect(screen.getByRole("heading", { level: 2, name: "Os outros" })).toBeTruthy();
    for (const name of ["Tablet da mostra", "Celular reserva da equipe de montagem"]) expect(names()).not.toContain(name);
    await user.click(button("Manter os 2"));
    expect(screen.queryByRole("article")).toBeNull();
    expect(names()).toContain("Tablet da mostra");
    expect(service.received("removeDevice")).toHaveLength(1);
  });

  it("goes on from the card, one by one, to whom each had let in", async () => {
    const { user } = await open({ set: "twelve", me: "note" });
    await remove(user, "Notebook do escritório");
    await cardSays("2 aparelhos entraram por Notebook do escritório.");
    await user.click(within(card()).getByRole("button", { name: "Remover Celular do escritório" }));
    await shown();
    await user.click(within(card()).getByRole("button", { name: "Confirmar Celular do escritório" }));
    await cardSays("3 aparelhos entraram por quem você removeu.");
    expect(cardHead()).toBe("2 aparelhos saíram");
    expect([...card().querySelectorAll(".after-hint")].map((hint) => plain(hint.textContent).split(", ")[0]).sort()).toEqual(["Por Celular do escritório", "Por Celular do escritório", "Por Notebook do escritório"]);
  });

  it("marks this device in the list, and never puts it in the card", async () => {
    const { user } = await open();
    await remove(user, "Notebook");
    await toast("Notebook saiu.");
    expect(screen.queryByRole("article")).toBeNull();
    expect(end("Celular")).toContain("Este aparelho");
  });

  it("says that nothing left when the service does not answer, and tries again", async () => {
    const { service, user } = await open();
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await remove(user, "Tablet da cozinha");
    expect(plain((await screen.findByText(/^Nada foi removido/)).textContent)).toBe("Nada foi removido. O computador do FoldBots não respondeu.");
    expect(within(item("Tablet da cozinha")).getByRole("alert")).toBeTruthy();
    expect(button("Tentar de novo: remover")).toBeTruthy();
    expect(names()).toContain("Tablet da cozinha");
  });

  it("of this device leaves nothing of the space on screen", async () => {
    const { user } = await open();
    await remove(user, "Celular");
    await vi.waitFor(() => expect(h1()).toEqual(["FoldBots"]));
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("Este aparelho foi removido.");
    expect(window.location.hash).toBe("#/");
    expect(document.body.textContent).not.toMatch(/Notebook|Tablet da cozinha/);
  });

  it("of the last device says that the computer has the conversations, and shows the command that brings it back", async () => {
    const { user } = await open({ set: "one", me: "pc" });
    await remove(user, "Computador");
    await vi.waitFor(() => expect(h1()).toEqual(["FoldBots"]));
    expect(card().textContent).toContain("As conversas continuam guardadas no computador do FoldBots.");
    expect(card().textContent).toContain("Para voltar, rode este comando no computador onde o FoldBots está instalado.");
    expect(card().textContent).not.toMatch(/outros aparelhos|aparelho que já entrou|Ajustes/);
    expect(document.querySelector("details:not([open])")).toBeNull();
    await user.click(button("Copiar"));
    expect(copied).toHaveBeenCalledTimes(1);
  });

  it("made on another device takes the row away, without a card here", async () => {
    const { service, user } = await open();
    await user.click(row("Computador"));
    act(() => service.removeDevice(ClientId("client-pc")));
    await vi.waitFor(() => expect(names()).not.toContain("Computador"));
    expect(screen.queryByRole("article")).toBeNull();
    expect(document.querySelector(".toast")).toBeNull();
  });
});

describe("a device whose author was removed", () => {
  /** What this browser keeps of the removed devices, over the loads of the page. */
  const notes = () => {
    let held: readonly RemovedDevice[] = [];
    return { read: () => held, write: (removed: readonly RemovedDevice[]) => void (held = removed) };
  };
  const author = (name: string) => plain(item(name).querySelector("dd")?.textContent);
  const day = /\d+ [a-z]{3}/;
  const from = (name: string) => line(name).replace(day, "…");

  it.each([
    ["by what this browser noted, when the service does not tell", 4, 1],
    ["by the service, and nothing stays noted", 5, 0],
  ] as const)("says so %s, after the owner keeps it and the page is loaded again, and one let in directly still says by whom", async (_, version, noted) => {
    const removed = notes();
    const { service, user } = await open({ set: "twelve", me: "note", client: { removed }, service: { version } });
    const before = from("Notebook do escritório");
    await remove(user, "Celular do escritório");
    await user.click(await screen.findByRole("button", { name: "Manter os 2" }));
    const says = () => {
      expect(from("Tablet da mostra")).toBe("Entrou por um aparelho removido, …");
      expect([from("Notebook do escritório"), before]).toEqual(["Por Computador do escritório, …", "Por Computador do escritório, …"]);
    };
    says();
    expect(removed.read()).toHaveLength(noted);
    const left = service.devices;
    cleanup();
    const again = await open({ devices: left, client: { removed }, service: { version } });
    expect(screen.queryByRole("article")).toBeNull();
    says();
    await again.user.click(row("Tablet da mostra"));
    expect(author("Tablet da mostra")).toBe("Um aparelho removido");
    await again.user.click(row("Notebook do escritório"));
    expect(author("Notebook do escritório")).toBe("Computador do escritório");
    // It did let one in: those that only moved up to its author are not named, there or anywhere.
    const named = plain(item("Notebook do escritório").querySelector("dl")?.textContent);
    expect([named.includes("Tablet da mostra"), named.includes("Celular reserva")], "it let neither in").toEqual([false, false]);
    // In the other order it stands on its own, as with no author, and no line goes to it.
    await again.user.click(button("Quem deixou entrar"));
    expect(item("Tablet da mostra").querySelector(".line-turn")).toBeNull();
    expect(item("Monitor da recepção").querySelector(".line-turn"), "one that it did let in is under it").not.toBeNull();
    expect(from("Tablet da mostra")).toBe("Entrou por um aparelho removido, …");
    expect(line("Notebook do escritório")).toMatch(/^Entrou em .*, por Computador do escritório$/);
  });

  it("says so on the devices that did not remove it too, at once and in a new page", async () => {
    const { service, user } = await open({ set: "twelve", me: "note", client: { removed: notes() } });
    expect(from("Tablet da mostra")).toBe("Por Celular do escritório, …");
    act(() => service.removeDevice(ClientId("client-officeCel")));
    await vi.waitFor(() => expect(from("Tablet da mostra")).toBe("Entrou por um aparelho removido, …"));
    // The author's author leaves too: it stays so, and so does who was let in by one that is in.
    act(() => service.removeDevice(ClientId("client-officeNote")));
    await vi.waitFor(() => expect(from("Monitor da recepção")).toBe("Entrou por um aparelho removido, …"));
    expect(from("Tablet da mostra")).toBe("Entrou por um aparelho removido, …");
    expect(screen.queryByRole("article"), "it was not removed here").toBeNull();
    await user.click(row("Computador do escritório"));
    expect(document.querySelector("dl")?.textContent).not.toContain("Deixou entrar");
    const left = service.devices;
    cleanup();
    await open({ devices: left, client: { removed: notes() } });
    expect([from("Tablet da mostra"), from("Celular")]).toEqual(["Entrou por um aparelho removido, …", "Por Notebook, …"]);
  });

  it("is in the card once, whatever the chain", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const { user } = await open({ set: "twelve", me: "office", client: { removed: notes() } });
    await remove(user, "Notebook");
    await cardSays("1 aparelho entrou por Notebook.");
    await remove(user, "Computador");
    await vi.waitFor(() => expect(cardHead()).toBe("2 aparelhos saíram"));
    const inCard = within(card()).getAllByRole("listitem").map((li) => plain(li.querySelector("b")?.textContent));
    expect(inCard).toEqual([...new Set(inCard)]);
    expect(inCard).toContain("Celular");
    await user.click(button(/^Manter/));
    expect(from("Celular")).toBe("Entrou por um aparelho removido, …");
    expect(errors).not.toHaveBeenCalled();
  });
});

describe("the link for another device", () => {
  const link = () => screen.getByText(/^lume\.example\/pair#/).textContent;
  const add = async (user: User) => {
    await user.click(button("Adicionar aparelho"));
    await screen.findByRole("img", { name: "Código com o link para o outro aparelho" });
  };

  it("is made when the owner asks, to point a camera at or to copy whole", async () => {
    const { service, user } = await open();
    expect(service.received("makeDeviceLink")).toEqual([]);
    await add(user);
    expect(h1()).toEqual(["Adicionar aparelho"]);
    expect(cardHead()).toMatch(/^Link para um aparelhoVale por (5:00|4:5\d)$/);
    await cardSays("Aponte a câmera do outro aparelho para o código.");
    await user.click(button("Copiar"));
    expect(copied.mock.calls).toEqual([[`https://${link()}`]]);
    await toast("Link copiado. Abra no outro aparelho.");
    expect(button("Copiado")).toBeTruthy();
    expect(service.received("makeDeviceLink")).toHaveLength(1);
  });

  it("says so when the browser does not copy", async () => {
    copied.mockImplementation(() => Promise.reject(new DOMException("no", "NotAllowedError")));
    const { user } = await open();
    await add(user);
    await user.click(button("Copiar"));
    await toast("Não deu para copiar. Selecione o texto e copie.");
  });

  it("has its code nowhere but on screen: not in the address, the history, what the browser keeps, nor a log", async () => {
    const logs = (["log", "info", "warn", "error", "debug"] as const).map((level) => vi.spyOn(console, level).mockImplementation(() => {}));
    const went = [vi.spyOn(window.history, "pushState"), vi.spyOn(window.history, "replaceState")];
    const { client, user } = await open();
    await add(user);
    const code = link().split("#")[1] ?? "";
    expect(code).toMatch(/^[\w-]{22}$/);
    const elsewhere = () => JSON.stringify([window.location.href, window.history.state, [...kept], document.title, [...logs, ...went].map((spy) => spy.mock.calls)]);
    expect(elsewhere()).not.toContain(code);
    await user.click(button("Voltar aos aparelhos"));
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    expect(document.documentElement.outerHTML).not.toContain(code);
    await user.click(await screen.findByRole("button", { name: /^Ver o link aberto/ }));
    await user.click(await screen.findByRole("button", { name: "Cancelar o link" }));
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    expect(JSON.stringify(client.getState().link)).not.toContain(code);
    expect(document.documentElement.outerHTML).not.toContain(code);
    expect(elsewhere()).not.toContain(code);
    for (const spy of [...logs, ...went]) spy.mockRestore();
  });

  it("stays open while the owner goes back, and is the same one on return", async () => {
    const { service, user } = await open();
    await add(user);
    const first = link();
    await user.click(button("Voltar aos aparelhos"));
    const see = await screen.findByRole("button", { name: /^Ver o link aberto, [45]:\d\d$/ });
    expect(service.received("endDeviceLink")).toEqual([]);
    await user.click(see);
    expect(link()).toBe(first);
    expect(service.received("makeDeviceLink")).toHaveLength(1);
  });

  it("ends when the owner cancels it", async () => {
    const { service, user } = await open();
    await add(user);
    await user.click(button("Cancelar o link"));
    await toast("Link cancelado");
    expect(service.received("endDeviceLink")).toHaveLength(1);
    await vi.waitFor(() => expect(button("Adicionar aparelho")).toBeTruthy());
  });

  it("is said to be cancelled only once the service says so", async () => {
    const { service, user } = await open();
    await add(user);
    service.goSilent(true);
    await user.click(button("Cancelar o link"));
    await shown();
    expect([h1(), document.querySelector(".toast"), button("Cancelar o link").getAttribute("aria-disabled")]).toEqual([["Adicionar aparelho"], null, "true"]);
    expect(link()).toBeTruthy();
  });

  it("stands, with its time running, when it is cancelled with no connection, and nothing is sent later", async () => {
    const { service, user } = await open();
    await add(user);
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await user.click(button("Cancelar o link"));
    expect(plain(within(card()).getByRole("alert").textContent)).toBe("O link não foi cancelado. O computador do FoldBots não respondeu.");
    expect(document.querySelector(".toast")).toBeNull();
    expect([h1(), cardHead()]).toEqual([["Adicionar aparelho"], expect.stringMatching(/Vale por [45]:\d\d$/)]);
    act(() => service.refuseConnections(false));
    await vi.waitFor(() => expect(document.querySelector(".connection-banner")).toBeNull(), { timeout: 5000 });
    expect(service.received("endDeviceLink")).toEqual([]);
    await user.click(button("Cancelar o link"));
    await toast("Link cancelado");
  });

  it("counts down, tells a screen reader once at the last minute, and is over at the end", async () => {
    let now = 0;
    const { client, user } = await open({ client: { now: () => now } });
    await add(user);
    const ends = client.getState().link;
    if (ends?.step !== "open") throw new Error("no link is open");
    const lastMinute = () => screen.queryByText("Falta um minuto para o link vencer.");
    now = ends.endsAt - 61_000;
    await vi.waitFor(() => expect(cardHead()).toMatch(/Vale por 1:01$/), drawn);
    expect(lastMinute()).toBeNull();
    now = ends.endsAt - 60_000;
    const said = await screen.findByText("Falta um minuto para o link vencer.", {}, drawn);
    now = ends.endsAt - 30_000;
    await vi.waitFor(() => expect(cardHead()).toMatch(/Vale por 0:30$/), drawn);
    expect(lastMinute(), "the same words are not said again").toBe(said);
  });

  it("is over at the end of its time, with nobody in, and another is one press away", async () => {
    let expire = () => {};
    const { service, user } = await open({ service: { schedule: (run) => (expire = run) } });
    await add(user);
    act(() => expire());
    await vi.waitFor(() => expect(cardHead()).toBe("Link vencido"));
    expect(within(card()).getByText("Ninguém entrou com ele. Faça outro quando estiver com o aparelho na mão.")).toBeTruthy();
    await cardSays("O link venceu.");
    expect(screen.queryByRole("img", { name: /^Código/ })).toBeNull();
    await user.click(button("Fazer outro link"));
    await vi.waitFor(() => expect(service.received("makeDeviceLink")).toHaveLength(2));
  });

  it("says who came in by it, there and not in the strip too", async () => {
    const { service, user } = await open();
    await add(user);
    act(() => void service.letIn("Tablet da Lia"));
    await cardSays("Tablet da Lia entrou.");
    expect(cardHead()).toBe("Link usadoagora");
    expect(screen.queryByRole("region", { name: "Aparelho novo" })).toBeNull();
    await user.click(button("Fui eu"));
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    await vi.waitFor(() => expect(service.received("noticeDevice")).toHaveLength(1));
    expect(end("Tablet da Lia")).not.toContain("Novo");
  });

  it("leads to the device that came in when it was not the owner", async () => {
    const { service, user } = await open();
    await add(user);
    act(() => void service.letIn("Tablet da Lia"));
    await user.click(await screen.findByRole("button", { name: "Não fui eu" }));
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    expect(within(item("Tablet da Lia")).getByRole("button", { name: "Remover" })).toBeTruthy();
    expect(service.received("noticeDevice")).toEqual([]);
  });

  it("gives way to a newer one made elsewhere", async () => {
    const { service, user } = await open();
    await add(user);
    act(() => service.linkElsewhere(ClientId("client-pc")));
    await cardSays("Este link não vale mais.");
    expect(cardHead()).toMatch(/^Link trocado\d\d:\d\d$/);
    expect(screen.queryByText(/^lume\.example/)).toBeNull();
    await user.click(button("Deixar como está"));
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    expect(service.received("makeDeviceLink")).toHaveLength(1);
  });

  it("is over when the service started again, which forgets every link", async () => {
    const { service, user } = await open();
    await add(user);
    act(() => service.restart());
    await cardSays("Este link não vale mais.");
    expect(cardHead()).toBe("Link encerrado");
    expect(within(card()).getByText("Se um aparelho entrou com ele, está na lista.")).toBeTruthy();
  });

  it("is refused past ten in a minute, in words, and is made once the minute is over", async () => {
    let now = Date.parse("2026-12-23T12:00:00Z");
    const { service, user } = await open({ service: { now: () => new Date(now) }, client: { setTimer: (run, ms) => ((timer) => () => clearTimeout(timer))(setTimeout(run, ms / 100)) } });
    for (let i = 0; i < LINKS_A_MINUTE; i++) {
      await user.click(button("Adicionar aparelho"));
      await user.click(await screen.findByRole("button", { name: "Cancelar o link" }));
      await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    }
    await user.click(button("Adicionar aparelho"));
    await vi.waitFor(() => expect(cardHead()).toBe("Link não feito"));
    expect(service.received("makeDeviceLink")).toHaveLength(LINKS_A_MINUTE + BUSY_TRIES);
    now += 60_000;
    await user.click(button("Tentar de novo"));
    expect(await screen.findByRole("button", { name: "Cancelar o link" })).toBeTruthy();
  });

  it("is not made for one more than the space takes", async () => {
    const [first] = devicesOf("one", "pc");
    const devices = Array.from({ length: DEVICES_MAX }, (_, i) => ({ ...first, clientId: i === 0 ? THIS_CLIENT : ClientId(`client-${i}`), name: `Aparelho ${i}` }) as Device);
    const { user } = await open({ devices });
    await user.click(button("Adicionar aparelho"));
    await cardSays("Já são 32 aparelhos, o máximo.");
    await user.click(button("Ver os aparelhos"));
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
  });

  it("is not made with no answer, and is tried again", async () => {
    const { service, user } = await open();
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await user.click(button("Adicionar aparelho"));
    await cardSays("Não deu para fazer o link.");
    expect(within(card()).getByText("O computador do FoldBots não respondeu. Veja se ele está ligado.")).toBeTruthy();
    expect(button("Tentar de novo")).toBeTruthy();
  });

  it("warns that an address of this computer opens on no other device, and points no camera at it", async () => {
    const { user } = await open({ address: null, client: { origin: "http://localhost:4000" } });
    await user.click(button("Adicionar aparelho"));
    await cardSays("Este endereço só abre neste computador.");
    expect(screen.getByText("Para outro aparelho entrar, o FoldBots precisa de um endereço na sua rede.")).toBeTruthy();
    expect(screen.getByText(/^http:\/\/localhost:4000\/pair#/)).toBeTruthy();
    expect(card().querySelector(".qr")).toBeNull();
    expect(card().textContent).not.toMatch(/câmera|Ela abre|Tailscale|Ou abra/);
  });

  it("stands alone, to copy, when it is too long for a code", async () => {
    const { user } = await open({ address: `https://${"lume.".repeat(40)}example` });
    await user.click(button("Adicionar aparelho"));
    await cardSays("Abra o link no outro aparelho.");
    expect(card().querySelector(".qr")).toBeNull();
    expect(card().textContent).not.toMatch(/câmera|Ela abre|Ou abra/);
    await user.click(button("Copiar"));
    expect(copied).toHaveBeenCalledTimes(1);
  });

  it("is not made by an address alone: it leads to the devices", async () => {
    const { service } = await open({ at: ADD });
    await vi.waitFor(() => expect(h1()).toEqual(["Aparelhos"]));
    expect(service.received("makeDeviceLink")).toEqual([]);
  });
});

describe("the notice of a new device", () => {
  const strip = () => screen.queryByRole("region", { name: "Aparelho novo" });
  const says = () => plain(strip()?.querySelector(".strip-text")?.textContent);

  it("stays over the list until the owner knows each device, the oldest first", async () => {
    const { service, user } = await open({ set: "threeNew", at: "#/" });
    expect(says()).toBe("Celular novo entrou1 de 3. Às 10:26, por Computador");
    const waitingCount = document.querySelector(".group-count")?.textContent;
    await user.click(button("Lugares"));
    expect(document.querySelector('[data-place="bots"] .count')?.textContent, "what waits for the owner is of bots").toBe(waitingCount);
    await user.click(button("Fechar"));
    await user.click(button("Fui eu"));
    await vi.waitFor(() => expect(says()).toBe("Tablet emprestado entrou1 de 2. Às 10:41, por Notebook"));
    await user.click(button("Fui eu"));
    await vi.waitFor(() => expect(says()).toBe("TV do quarto entrouÀs 11:03, por Computador"));
    await user.click(button("Fui eu"));
    await vi.waitFor(() => expect(strip()).toBeNull());
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
    expect(service.received("noticeDevice")).toHaveLength(3);
  });

  it("is said aloud from a place that was there before it, once at each change", async () => {
    const { service } = await open({ at: "#/" });
    const aloud = document.querySelector("[data-aloud=newcomer]");
    expect([aloud?.getAttribute("role"), aloud?.textContent]).toEqual(["status", ""]);
    act(() => void service.letIn("Tablet da Lia", ClientId("client-pc")));
    await vi.waitFor(() => expect(plain(aloud?.textContent)).toMatch(/^Tablet da Lia entrou\. .*, por Computador$/));
    expect(document.querySelector("[data-aloud=newcomer]")).toBe(aloud);
    expect(strip()?.querySelector("[role=status]")).toBeNull();
    cleanup();
    // One that waited since before the page: its words come once the place was drawn.
    const frames = vi.spyOn(window, "requestAnimationFrame").mockReturnValue(1);
    await open({ set: "new", at: "#/" });
    expect([says(), document.querySelector("[data-aloud=newcomer]")?.textContent]).toEqual([expect.stringMatching(/^Celular novo entrou/), ""]);
    frames.mockRestore();
  });

  it("opens the device when the owner does not know it, and does not count as knowing it", async () => {
    const { service, user } = await open({ set: "new", at: "#/" });
    await user.click(button("Não fui eu"));
    expect(h1()).toEqual(["Aparelhos"]);
    expect(end("Celular novo")).toBe("Novoem uso agora");
    expect(within(item("Celular novo")).getByRole("button", { name: "Remover" })).toBeTruthy();
    expect(strip()).toBeNull();
    expect(service.received("noticeDevice")).toEqual([]);
  });

  it("is over the conversation on a phone, and once, over the list, beside it", async () => {
    await open({ set: "new", at: `#/c/${channelOf(MUSGO)}` });
    expect(within(screen.getByRole("main")).getByRole("region", { name: "Aparelho novo" })).toBeTruthy();
    cleanup();
    await open({ set: "new", at: `#/c/${channelOf(MUSGO)}`, px: 1440 });
    expect(screen.getAllByRole("region", { name: "Aparelho novo" })).toHaveLength(1);
    expect(within(screen.getByRole("main")).queryByRole("region", { name: "Aparelho novo" })).toBeNull();
  });

  it("goes when another device answers it, or removes the device", async () => {
    const { service } = await open({ set: "new", at: "#/" });
    act(() => service.noticeDevice(ClientId("client-new")));
    await vi.waitFor(() => expect(strip()).toBeNull(), drawn);
    act(() => void service.letIn("Outro", ClientId("client-pc")));
    await vi.waitFor(() => expect(says()).toMatch(/^Outro entrou/), drawn);
    act(() => service.removeDevice(service.devices.find((d) => d.name === "Outro")?.clientId ?? ClientId("client-none")));
    await vi.waitFor(() => expect(strip()).toBeNull(), drawn);
  });
});

describe("a press on what the owner did not see there", () => {
  /** How long what is under the finger has to be still, in these tests, in ms. */
  const LEAST = 200;
  /** How far down everything is. */
  const place = { low: 0 };
  /** The page's clock, in ms. It moves only by the test: a busy machine never makes a press late enough to count. */
  const clock = { now: 0 };
  beforeEach(() => {
    place.low = 0;
    clock.now = 1000;
    vi.spyOn(performance, "now").mockImplementation(() => clock.now);
    vi.spyOn(Event.prototype, "timeStamp", "get").mockImplementation(() => clock.now);
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(() => new DOMRect(10, 100 + place.low, 200, 46));
  });
  /** Lets the page see where things are and draw them, and then that much time goes by. */
  const wait = async (ms: number) => {
    await act(() => new Promise((resolve) => setTimeout(resolve, 200)));
    clock.now += ms;
  };
  /** Until a press counts, however late a busy machine draws. */
  const pressUntil = (press: () => Promise<void>, done: () => void) =>
    vi.waitFor(async () => {
      clock.now += LEAST;
      await press();
      done();
    }, { timeout: 5000, interval: 100 });
  const strip = () => plain(screen.getByRole("region", { name: "Aparelho novo" }).querySelector("b")?.textContent);
  const armed = async (user: User) => {
    await user.click(row("Tablet da cozinha"));
    await user.click(button("Remover"));
    await wait(LEAST + 150);
  };

  it("does not say that they know a device that has just come under it", async () => {
    const { service, user } = await open({ set: "threeNew", at: "#/", wait: LEAST });
    await user.click(button("Fui eu"));
    expect(service.received("noticeDevice"), "the notice came as the finger went down").toEqual([]);
    await pressUntil(() => user.click(button("Fui eu")), () => expect(service.received("noticeDevice")).toHaveLength(1));
    await vi.waitFor(() => expect(strip()).toBe("Tablet emprestado entrou"));
    await user.click(button("Fui eu"));
    await user.click(button("Não fui eu"));
    expect(service.received("noticeDevice"), "the second half of a double tap").toHaveLength(1);
    expect(h1()).toEqual(["Lume"]);
    await pressUntil(() => user.click(button("Fui eu")), () => expect(service.received("noticeDevice")).toHaveLength(2));
  });

  it("does not say it of a device by a notice that moved", async () => {
    const { service, user } = await open({ set: "new", at: "#/", wait: LEAST });
    await wait(LEAST + 150);
    place.low = 60;
    await user.click(button("Fui eu"));
    expect(service.received("noticeDevice")).toEqual([]);
    await pressUntil(() => user.click(button("Fui eu")), () => expect(service.received("noticeDevice")).toHaveLength(1));
  });

  it("does not remove a device by a button that moved there, seen or not", async () => {
    const { service, user } = await open({ wait: LEAST });
    await armed(user);
    place.low = 62;
    // In the same task as the move, so that no look of the page's own comes between: the press has to find it.
    fireEvent.click(button("Confirmar: remover"));
    await act(async () => {}); // what a press that counted would send leaves in a microtask
    expect(service.received("removeDevice"), "no frame was drawn since").toEqual([]);
    expect([screen.queryByRole("button", { name: "Cancelar" }), document.activeElement], "it asks no more").toEqual([null, button("Remover")]);
    expect(screen.getByText("Sem a confirmação, nada foi feito.").getAttribute("role")).toBe("status");
    await user.click(button("Remover"));
    await wait(LEAST + 150);
    act(() => button("Cancelar").focus());
    place.low = 124;
    await vi.waitFor(() => expect(button("Remover"), "it asks no more, with no press").toBeTruthy());
    expect(document.activeElement, "the focus stays there").toBe(button("Remover"));
    // However long after, where "Cancelar" was there is now a first press.
    clock.now += 10 * LEAST;
    await user.click(button("Remover"));
    expect(service.received("removeDevice")).toEqual([]);
    await pressUntil(() => user.click(button("Confirmar: remover")), () => expect(service.received("removeDevice")).toHaveLength(1));
  });

  it("shows that a press did nothing, and says why, until one counts", async () => {
    const { service, user } = await open({ wait: LEAST });
    const faint = (el: HTMLElement) => el.closest("[data-early]") !== null;
    const why = () => screen.queryByText("A tela acabou de mudar. Os botões voltam em um segundo.");
    await user.click(row("Tablet da cozinha"));
    await user.dblClick(button("Remover"));
    expect([faint(button("Confirmar: remover")), why()?.getAttribute("role")]).toEqual([true, "status"]);
    await wait(500);
    await vi.waitFor(() => expect(faint(button("Confirmar: remover"))).toBe(false));
    await user.click(button("Cancelar"));
    await user.click(button("Adicionar aparelho"));
    await wait(LEAST + 150);
    place.low = 53; // the page says that there is no connection
    expect(faint(button("Cancelar o link"))).toBe(false);
    await user.click(button("Cancelar o link"));
    expect([faint(button("Cancelar o link")), service.received("endDeviceLink")]).toEqual([true, []]);
    await pressUntil(() => user.click(button("Cancelar o link")), () => expect(service.received("endDeviceLink")).toHaveLength(1));
  });

  it("does not remove a device by a finger that went down too soon, however late it comes up", async () => {
    const { service, user } = await open({ wait: LEAST });
    await user.click(row("Tablet da cozinha"));
    await user.click(button("Remover"));
    await user.pointer({ keys: "[MouseLeft>]", target: button("Confirmar: remover") });
    await wait(2 * LEAST + 150);
    await user.pointer({ keys: "[/MouseLeft]", target: button("Confirmar: remover") });
    expect(service.received("removeDevice")).toEqual([]);
    await pressUntil(() => user.click(button("Confirmar: remover")), () => expect(service.received("removeDevice")).toHaveLength(1));
  });

  it("does not remove a device whose question was left for another device", async () => {
    const { service, user } = await open({ wait: LEAST });
    await armed(user);
    await user.click(row("Computador"));
    await user.click(row("Tablet da cozinha"));
    await wait(LEAST + 150);
    expect(screen.queryByRole("button", { name: "Cancelar" })).toBeNull();
    await user.click(button("Remover"));
    expect(service.received("removeDevice")).toEqual([]);
  });

  it("does not keep the devices that are left by the second half of a double tap", async () => {
    const { service, user } = await open({ set: "twelve", me: "note", wait: LEAST });
    const confirm = (name: RegExp) => within(card()).getByRole("button", { name });
    await user.click(row("Celular do escritório"));
    await user.click(button("Remover"));
    await pressUntil(() => user.click(button("Confirmar: remover")), () => expect(service.received("removeDevice")).toHaveLength(1));
    await cardSays("2 aparelhos entraram por Celular do escritório.");
    await user.click(button("Manter os 2"));
    expect(card()).toBeTruthy();
    await user.click(confirm(/^Remover Celular reserva/));
    await pressUntil(() => user.click(confirm(/^Confirmar Celular reserva/)), () => expect(service.received("removeDevice")).toHaveLength(2));
    await vi.waitFor(() => expect(button("Manter")).toBeTruthy());
    await user.click(button("Manter"));
    expect(plain(card().querySelector("li b")?.textContent)).toBe("Tablet da mostra");
    await pressUntil(async () => {
      const keep = screen.queryByRole("button", { name: "Manter" });
      if (keep !== null) await user.click(keep);
    }, () => expect(screen.queryByRole("article")).toBeNull());
  });

  it("does not cancel a link, nor say that they know who came in by it, as either comes on screen", async () => {
    const { service, user } = await open({ wait: LEAST });
    await user.click(button("Adicionar aparelho"));
    await user.click(await screen.findByRole("button", { name: "Cancelar o link" }));
    expect(service.received("endDeviceLink")).toEqual([]);
    act(() => void service.letIn("Tablet da Lia"));
    await user.click(await screen.findByRole("button", { name: "Fui eu" }));
    expect(service.received("noticeDevice")).toEqual([]);
    await pressUntil(async () => {
      const mine = screen.queryByRole("button", { name: "Fui eu" });
      if (mine !== null) await user.click(mine);
    }, () => expect(service.received("noticeDevice")).toHaveLength(1));
  });
});

describe("the way back", () => {
  const openSettings = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(button("Lugares"));
    await user.click(within(screen.getByRole("navigation")).getByRole("button", { name: "Ajustes" }));
  };

  it("is Escape, one step at a time: the question, the open device, the devices, the settings", async () => {
    const { user } = await open({ at: "#/" });
    await openSettings(user);
    await user.click(button(/^Aparelhos/));
    await user.click(row("Tablet da cozinha"));
    await user.click(button("Remover"));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("button", { name: "Cancelar" })).toBeNull();
    expect(document.querySelector(".device-detail")).not.toBeNull();
    await user.keyboard("{Escape}");
    expect(document.querySelector(".device-detail")).toBeNull();
    expect(document.activeElement).toBe(row("Tablet da cozinha"));
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(h1()).toEqual(["Ajustes"]));
    expect(document.activeElement).toBe(button(/^Aparelhos/));
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(h1()).toEqual(["Lume"]));
  });

  it("leaves the focus on the row when what had it went away, and Escape closes settings beside it", async () => {
    const { user } = await open({ at: "#/", px: 720 });
    await openSettings(user);
    expect(h1()).toEqual(["Ajustes"]);
    await user.click(button(/^Aparelhos/));
    await user.keyboard("{Escape}");
    expect(h1()).toEqual(["Lume"]);
  });

  it("is the device's own back, one page at a time", async () => {
    const { user } = await open({ at: "#/" });
    await openSettings(user);
    await user.click(button(/^Aparelhos/));
    await user.click(button("Adicionar aparelho"));
    expect(h1()).toEqual(["Adicionar aparelho"]);
    for (const at of ["Aparelhos", "Ajustes", "Lume"]) {
      await back();
      expect(h1()).toEqual([at]);
    }
  });
});

it("keeps names in their own direction in every sentence of the app", async () => {
  const { user } = await open({ set: "twelve", me: "note" });
  await user.click(row("Celular do escritório"));
  expect([...item("Celular do escritório").querySelectorAll("dd")].map((dd) => dd.textContent)).toContain(`${isolate("Tablet da mostra")}, ${isolate("Celular reserva da equipe de montagem")}`);
  expect(item("Celular do escritório").querySelector(".device-hint")?.textContent).toContain(isolate("Notebook do escritório"));
});
