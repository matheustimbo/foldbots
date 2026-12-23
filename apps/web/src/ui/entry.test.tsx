// How a device gets in, as the owner reads it: the page against the mock's door and the mock service.
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MOCK_CODE, MockDoor, type MockBrowser } from "../../mock/door.ts";
import { CORAL, MUSGO, VEGA, channelOf, scenario, type ScenarioName } from "../../mock/scenario.ts";
import { MockService } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { t } from "../i18n/index.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { isolate } from "./text.tsx";

const KEY = "k".repeat(22);
const NAME = "Chrome no Android";
const TRAIL = "Ajustes › Aparelhos › Adicionar aparelho";
const COMMAND = "~/.foldbots/foldbots-central pair";
const LOST = "A mensagem que você ainda não tinha enviado se perdeu.";

const clients: FoldClient[] = [];
beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
});
afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  window.history.replaceState(null, "", "/");
});

interface Page {
  door?: MockDoor;
  /** The browser is one the service knows. */
  known?: boolean;
  browser?: MockBrowser;
  link?: string;
  /** The browser keeps the key it offers. */
  kept?: boolean;
  name?: ScenarioName;
  now?: () => number;
  before?: (door: MockDoor, service: MockService) => void;
}

function open({ door = new MockDoor(), known = false, browser = door.browser(known ? KEY : undefined), link, kept = true, name = "busy", now, before }: Page) {
  const service = new MockService(scenario(name), { schedule: () => {} });
  before?.(door, service);
  const client = new FoldClient(service.transport, { ...(now && { now }), entry: { door: browser, key: KEY, kept, name: NAME, link: link === undefined ? null : { code: link } } });
  clients.push(client);
  client.start();
  const reactions = botReactions();
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={reactions}>
        <GuardContext value={0}>
          <App />
        </GuardContext>
      </BotReactionsContext>
    </ClientContext>,
  );
  return { door, service, client, browser, user: userEvent.setup() };
}

/** The sentence of the card on screen: its heading, which takes the focus so that a screen reader reads it. */
const said = () => screen.getByRole("heading", { level: 2 });
const says = async (text: string) => {
  await vi.waitFor(() => expect(said().textContent).toBe(text));
  expect(document.activeElement).toBe(said());
};
const card = () => screen.getByRole("article");
const enter = (user: ReturnType<typeof userEvent.setup>) => user.click(screen.getByRole("button", { name: "Entrar" }));
/** Everything that is drawn, and where the page says it is. */
const page = () => document.body.innerHTML + window.location.href + JSON.stringify(window.history.state);

interface Said {
  head: string;
  says: string;
  hint?: string;
  /** What comes before the way to a new link. */
  way?: string;
  /** What comes after it, for who has no device in. */
  otherwise?: string;
  button?: string;
}

const removed: Said = {
  head: "Aparelho removido",
  says: "Este aparelho foi removido.",
  hint: "As conversas continuam guardadas no computador do FoldBots.",
  way: "Se outro aparelho ainda está dentro, faça um link nele",
};
const notPaired: Said = {
  head: "Primeira vez aqui",
  says: "Este aparelho ainda não entrou.",
  hint: "Para entrar, ele precisa de um link feito em um aparelho que já está dentro.",
  way: "No outro aparelho, abra o FoldBots e toque em",
};
const cutShort: Said = {
  head: "Link incompleto",
  says: "Este link não está inteiro.",
  hint: "Copie o link de novo, do começo ao fim, e abra aqui.",
  way: "Se não der, faça outro em um aparelho que já entrou.",
  otherwise: "Se nenhum entrou ainda, use o comando no computador.",
};

const over: Said = { head: "Link encerrado", says: "Este link não vale mais.", hint: "Cada link vale por 5 minutos.", way: "Faça outro em um aparelho que já entrou.", otherwise: "Se nenhum entrou ainda, use o comando no computador." };

describe("the page says", () => {
  it.each<[string, Page & { enters?: boolean }, Said]>([
    ["that the device was never let in", {}, notPaired],
    ["that it was not let in, for a reason of a later version", { before: (door) => door.answersOnly({ status: 401, body: '{"reason":"aReasonOfLater"}' }) }, notPaired],
    ["that the device was removed", { known: true, before: (door) => door.leave("deviceRemoved") }, removed],
    [
      "that the device went too long without use",
      { known: true, before: (door) => door.leave("deviceExpired") },
      { head: "Muito tempo sem uso", says: "Este aparelho ficou 90 dias parado.", hint: "Por segurança, ele precisa entrar de novo.", way: "Se outro aparelho ainda está dentro, faça um link nele" },
    ],
    [
      "that the link was not needed",
      { known: true, link: MOCK_CODE, before: (door) => door.link() },
      { head: "Tudo certo", says: "Este aparelho já estava dentro.", button: "Abrir o FoldBots" },
    ],
    ["that the service does not know a link that is whole", { link: MOCK_CODE, enters: true }, over],
    ["that a link with other letters is not one", { link: `${MOCK_CODE.slice(1)}!` }, cutShort],
    ["that a link cut short is not one", { link: MOCK_CODE.slice(1), before: (door) => door.link() }, cutShort],
    ["that a link without its code is not one", { link: "" }, cutShort],
    [
      "that the link is over",
      {
        link: MOCK_CODE,
        enters: true,
        before: (door) => {
          door.link();
          door.endLinks();
        },
      },
      over,
    ],
    [
      "that there are too many devices",
      {
        link: MOCK_CODE,
        enters: true,
        before: (door) => {
          door.link();
          door.full = true;
        },
      },
      { head: "Sem lugar", says: "Já são 32 aparelhos, o máximo.", hint: "Em um aparelho que já entrou, abra Aparelhos e remova um que você não usa mais. Depois tente aqui.", button: "Tentar de novo" },
    ],
    [
      "that the service did not understand",
      {
        link: MOCK_CODE,
        enters: true,
        browser: { asked: [], holdsCookie: false, post: (path) => Promise.resolve({ status: path === "/pair" ? 400 : 401, body: '{"reason":"invalid"}' }) },
      },
      { head: "Não deu para entrar", says: "O serviço não entendeu o pedido deste aparelho.", hint: "Recarregue a página e abra um link novo.", way: "Faça outro em um aparelho que já entrou.", otherwise: "Se nenhum entrou ainda, use o comando no computador." },
    ],
    [
      "that the browser keeps nothing",
      { kept: false, link: MOCK_CODE, before: (door) => door.link() },
      {
        head: "Não deu para entrar",
        says: "Este navegador não guardou o que identifica este aparelho.",
        hint: "Sem isso ele não entra. Se a janela é anônima, use uma comum. Se não é, permita que este endereço guarde dados. Depois recarregue a página, ou abra de novo o link.",
      },
    ],
    [
      "that no service answers",
      {
        known: true,
        before: (door, service) => {
          door.answersOnly(null);
          service.refuseConnections(true);
        },
      },
      { head: "Sem contatoTentando", says: "O computador do FoldBots não respondeu.", hint: "Veja se ele está ligado e se o Tailscale está ativo neste aparelho.", button: "Tentar agora" },
    ],
  ])("%s", async (_, { enters = false, ...how }, { head, says: sentence, hint, way, otherwise = "", button }) => {
    const { user } = open(how);
    if (enters) {
      await says("Que nome este aparelho vai ter?");
      await enter(user);
    }
    await says(sentence);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("FoldBots");
    expect(card().querySelector(".letter-head")?.textContent).toBe(head);
    expect(card().querySelector("p")?.textContent).toBe(hint);
    expect(card().querySelector(".way")?.textContent ?? null).toBe(way === undefined ? null : way + TRAIL + otherwise);
    expect(card().textContent.includes(COMMAND), "the way in with no other device").toBe(way !== undefined);
    expect([...card().querySelectorAll(".answers button")].map((b) => b.textContent)).toEqual(button === undefined ? [] : [button]);
  });

  it("that the link was used, as something wrong, and what to do when it was by another", async () => {
    const door = new MockDoor();
    door.link();
    await door.browser().post("/pair", JSON.stringify({ code: MOCK_CODE, name: "Outro", key: "o".repeat(22) }), new AbortController().signal);
    const { user } = open({ door, link: MOCK_CODE });
    await says("Que nome este aparelho vai ter?");
    await enter(user);
    await says("Outro aparelho já entrou com este link.");
    expect(card().classList.contains("letter-stopped")).toBe(true);
    expect(card().querySelector("p")?.textContent).toBe("Cada link serve para um aparelho só. Se não foi você, abra Aparelhos e remova o que não reconhecer.");
    expect(card().querySelector(".way")?.textContent).toBe(`Para este entrar, faça outro link em um aparelho que já entrou.${TRAIL}Se nenhum dos seus entrou ainda, use o comando no computador.`);
  });

  it("the command of the computer at once to who comes for the first time, and folded to the others", async () => {
    open({});
    await says(notPaired.says);
    expect(card().querySelector("details")?.open).toBe(true);
    expect(screen.getByText("Nenhum aparelho entrou ainda?")).toBeTruthy();
    cleanup();
    open({ link: MOCK_CODE.slice(1), before: (door) => door.link() });
    await says(cutShort.says);
    expect(card().querySelector("details")?.open).toBe(false);
    expect(screen.getByText("Nenhum aparelho por perto?")).toBeTruthy();
  });

  it("both ways back to a device that finds itself out, which may have been the last", async () => {
    for (const why of ["deviceRemoved", "deviceExpired"] as const) {
      open({ known: true, before: (door) => door.leave(why) });
      await vi.waitFor(() => expect(card().querySelector(".way")?.textContent).toBe(`Se outro aparelho ainda está dentro, faça um link nele${TRAIL}`));
      expect(card().querySelector("details")?.open).toBe(true);
      expect(screen.getByText("Nenhum aparelho por perto?")).toBeTruthy();
      cleanup();
    }
  });

  it("nothing about one way in as the only one", () => {
    const sentences = Object.values(t.entry.refused).flatMap(({ says: sentence, way }) => [sentence, way ?? ""]);
    expect(sentences).toHaveLength(22);
    for (const sentence of sentences) expect(sentence).not.toMatch(/foldbots-|\b(só|somente|apenas)\b/i);
  });
});

describe("a device that opens a link", () => {
  const field = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Nome deste aparelho" });

  it("is asked for its name first, and nothing is spent until the owner enters", async () => {
    const { browser, user } = open({ link: MOCK_CODE, before: (door) => door.link() });
    await says("Que nome este aparelho vai ter?");
    expect(field().value).toBe(NAME);
    expect(browser.asked.map(({ path }) => path)).not.toContain("/pair");
    await user.clear(field());
    await user.type(field(), "Celular da Lia{Enter}");
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"));
    expect(browser.asked.filter(({ path }) => path === "/pair").map(({ body }) => (JSON.parse(body) as { name: string }).name)).toEqual(["Celular da Lia"]);
    expect(screen.getByText(`Pronto. Este aparelho entrou como ${isolate("Celular da Lia")}.`).getAttribute("role")).toBe("status");
  });

  it("needs a name", async () => {
    const { browser, user } = open({ link: MOCK_CODE, before: (door) => door.link() });
    await says("Que nome este aparelho vai ter?");
    await user.clear(field());
    await user.type(field(), "   ");
    await enter(user);
    expect(screen.getByText("Escreva um nome para continuar.")).toBeTruthy();
    expect(field().getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(field());
    expect(browser.asked.map(({ path }) => path)).not.toContain("/pair");
  });

  it("says that it is entering, and asks once", async () => {
    let answer = () => {};
    const { browser, user } = open({
      link: MOCK_CODE,
      before: (door) => {
        door.link();
        answer = door.holdNext("/pair");
      },
    });
    await says("Que nome este aparelho vai ter?");
    await enter(user);
    const button = await screen.findByRole("button", { name: "Entrando" });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(field().readOnly).toBe(true);
    await user.click(button);
    expect(screen.queryByText("Escreva um nome para continuar.")).toBeNull();
    answer();
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"));
    expect(browser.asked.filter(({ path }) => path === "/pair")).toHaveLength(1);
  });

  it("opens the app when it was in already, once the owner says so", async () => {
    const { user } = open({ known: true, link: MOCK_CODE, before: (door) => door.link() });
    await says("Este aparelho já estava dentro.");
    await user.click(screen.getByRole("button", { name: "Abrir o FoldBots" }));
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"));
  });

  it("tries again with the same link once there is room", async () => {
    const { door, user } = open({
      link: MOCK_CODE,
      before: (door) => {
        door.link();
        door.full = true;
      },
    });
    await says("Que nome este aparelho vai ter?");
    await enter(user);
    await says("Já são 32 aparelhos, o máximo.");
    door.full = false;
    await user.click(screen.getByRole("button", { name: "Tentar de novo" }));
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"));
  });

  it("waits a minute after too many tries, and says how long is left", async () => {
    let now = Date.now();
    const { door, browser, user } = open({ link: MOCK_CODE, now: () => now, before: (door) => (door.guessed = true) });
    await says("Que nome este aparelho vai ter?");
    await enter(user);
    await says("Foram muitas tentativas seguidas.");
    expect(card().querySelector("p")?.textContent).toBe("Espere o minuto acabar e tente de novo com o mesmo link.");
    const asked = browser.asked.length;
    now += 18_000;
    const waiting = await screen.findByRole("button", { name: "Tentar de novo em 0:42" });
    await user.click(waiting);
    expect(browser.asked).toHaveLength(asked);
    door.guessed = false;
    door.link();
    now += 42_000;
    await user.click(await screen.findByRole("button", { name: "Tentar de novo" }));
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"));
  });

  it("tries at once when the owner asks, with no service", async () => {
    const { door, service, user } = open({
      known: true,
      before: (door, service) => {
        door.answersOnly(null);
        service.refuseConnections(true);
      },
    });
    await says("O computador do FoldBots não respondeu.");
    door.answersOnly();
    service.refuseConnections(false);
    await user.click(screen.getByRole("button", { name: "Tentar agora" }));
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"));
  });
});

describe("a page that is in", () => {
  it.each([[404], [403], [413], [503]])("shows the space when /session answers %i", async (status) => {
    open({ before: (door) => door.answersOnly({ status, body: "" }) });
    expect((await screen.findAllByRole("heading", { level: 1 }))[0]?.textContent).toBe("Lume");
  });
});

describe("a device removed with its page open", () => {
  const remove = ({ door, service }: { door: MockDoor; service: MockService }) =>
    act(() => {
      door.leave("deviceRemoved");
      service.dropConnections("deviceRemoved");
    });
  const field = () => screen.findByRole<HTMLInputElement>("textbox");

  it("keeps nothing of the space on screen nor in the address", async () => {
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const opened = open({ known: true });
    await field();
    const ofTheSpace = ["Documentação", "Musgo", channelOf(MUSGO)];
    for (const text of ofTheSpace) expect(page()).toContain(text);
    const entries = window.history.length;
    remove(opened);
    expect(said().textContent).toBe(removed.says);
    expect(window.history.length, "the back button does not lead to it").toBe(entries);
    for (const text of [...ofTheSpace, "Lume"]) expect(page()).not.toContain(text);
    expect(card().textContent).not.toContain(LOST);
  });

  it("says that a text left in the field was lost, and does not bring it back", async () => {
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const door = new MockDoor();
    const opened = open({ door, known: true });
    await opened.user.type(await field(), "um rascunho");
    remove(opened);
    expect(said().textContent).toBe(removed.says);
    expect(card().textContent).toContain(LOST);
    expect(page()).not.toContain("um rascunho");
    cleanup();
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const back = open({ door, link: door.link("N".repeat(22)) });
    await says("Que nome este aparelho vai ter?");
    await enter(back.user);
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 }).length).toBeGreaterThan(0), { timeout: 5000 });
    expect((await field()).value).toBe("");
  }, 10_000);

  it("says so of a text left in another conversation", async () => {
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const opened = open({ known: true });
    await opened.user.type(await field(), "um rascunho");
    act(() => {
      window.location.hash = "#/";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await vi.waitFor(() => expect(screen.queryByDisplayValue("um rascunho")).toBeNull());
    remove(opened);
    expect(said().textContent).toBe(removed.says);
    expect(card().textContent).toContain(LOST);
  });

  it("says so of an answer half filled in", async () => {
    window.location.hash = `#/c/${channelOf(CORAL)}`;
    const opened = open({ known: true, name: "requests" });
    const [option] = await screen.findAllByRole("checkbox");
    if (option === undefined) throw new Error("the letter has no option");
    await opened.user.click(option);
    remove(opened);
    expect(said().textContent).toBe(removed.says);
    expect(card().textContent).toContain(LOST);
  });

  it("says so of an answer written in the field that the service did not take", async () => {
    window.location.hash = `#/c/${channelOf(VEGA)}`;
    const opened = open({ known: true });
    const answer = await screen.findByRole<HTMLInputElement>("textbox", { name: /^Responder com suas palavras/ });
    opened.service.goSilent(true);
    await opened.user.type(answer, "Três vezes{Enter}");
    expect(answer.value, "it left the field").toBe("");
    expect(opened.client.getState().answers.size).toBe(1);
    remove(opened);
    expect(said().textContent).toBe(removed.says);
    expect(card().textContent).toContain(LOST);
  });

  it("says nothing of a text for a field of spaces only", async () => {
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const opened = open({ known: true });
    await opened.user.type(await field(), "   ");
    remove(opened);
    expect(said().textContent).toBe(removed.says);
    expect(card().textContent).not.toContain(LOST);
  });
});
