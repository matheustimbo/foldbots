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

const KEY = "k".repeat(22);
const NAME = "Chrome no Android";
const PAIR = "Para gerar um link no computador do FoldBots, repita o comando que inicia o serviço com a palavra pair no fim.";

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
  before?: (door: MockDoor, service: MockService) => void;
}

function open({ door = new MockDoor(), known = false, browser = door.browser(known ? KEY : undefined), link, kept = true, name = "busy", before }: Page) {
  const service = new MockService(scenario(name), { schedule: () => {} });
  before?.(door, service);
  const client = new FoldClient(service.transport, { entry: { door: browser, key: KEY, kept, name: NAME, link: link === undefined ? null : { code: link } } });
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

const said = () => screen.getByRole("status").textContent;
const says = (text: string) => vi.waitFor(() => expect(said()).toBe(text));
/** Everything that is drawn, and where the page says it is. */
const page = () => document.body.innerHTML + window.location.href + JSON.stringify(window.history.state);

describe("the page says", () => {
  it.each<[string, Page, string]>([
    ["that the device was never authorised", {}, `Este aparelho ainda não foi autorizado. Abra aqui um link de autorização. ${PAIR}`],
    ["that the device was removed", { known: true, before: (door) => door.leave("deviceRemoved") }, `Este aparelho foi removido. Para voltar, abra aqui um link novo. ${PAIR}`],
    [
      "that the device went too long without use",
      { known: true, before: (door) => door.leave("deviceExpired") },
      `Este aparelho ficou 90 dias sem uso e precisa ser autorizado de novo. Abra aqui um link novo. ${PAIR}`,
    ],
    ["that it is authorising", { link: MOCK_CODE, before: (door) => door.holdNext("/pair") }, "Autorizando este aparelho…"],
    ["what the device is called once in", { link: MOCK_CODE, before: (door) => door.link() }, "Pronto. Este aparelho foi autorizado como Chrome no Android."],
    ["that the link was not needed", { known: true, link: MOCK_CODE, before: (door) => door.link() }, "Este aparelho já estava autorizado e não precisou deste link."],
    ["that the link is not one", { link: MOCK_CODE }, "Este link não vale. Copie o link inteiro, ou gere outro e abra aqui."],
    ["that a link cut short is not one", { link: MOCK_CODE.slice(1), before: (door) => door.link() }, "Este link não vale. Copie o link inteiro, ou gere outro e abra aqui."],
    ["that a link without its code is not one", { link: "" }, "Este link não vale. Copie o link inteiro, ou gere outro e abra aqui."],
    [
      "that the link is over",
      {
        link: MOCK_CODE,
        before: (door) => {
          door.link();
          door.endLinks();
        },
      },
      `Este link não vale mais. Ele venceu, foi cancelado ou deu lugar a um mais novo. Abra aqui um link novo. ${PAIR}`,
    ],
    [
      "that there are too many devices",
      {
        link: MOCK_CODE,
        before: (door) => {
          door.link();
          door.full = true;
        },
      },
      "Já há 32 aparelhos autorizados. Remova um e abra o link de novo. No computador do FoldBots, repita o comando que inicia o serviço com a palavra devices no fim para ver os aparelhos, e com remove e o id para remover um.",
    ],
    [
      "that there were too many attempts",
      {
        link: MOCK_CODE,
        before: (door) => {
          door.guessed = true;
        },
      },
      "Muitas tentativas. Confira se o link está inteiro, ou gere outro e abra aqui.",
    ],
    [
      "that the service did not understand",
      { link: MOCK_CODE, browser: { asked: [], holdsCookie: false, post: (path) => Promise.resolve({ status: path === "/pair" ? 400 : 401, body: '{"reason":"invalid"}' }) } },
      `O serviço não entendeu o pedido deste aparelho, que segue sem autorização. Recarregue a página e abra um link novo. ${PAIR}`,
    ],
    [
      "that it is not authorised, for a reason of a later version",
      { before: (door) => door.answersOnly({ status: 401, body: '{"reason":"aReasonOfLater"}' }) },
      `Este aparelho ainda não foi autorizado. Abra aqui um link de autorização. ${PAIR}`,
    ],
    [
      "that the browser keeps nothing",
      { kept: false, link: MOCK_CODE, before: (door) => door.link() },
      "Este navegador não guardou o que identifica este aparelho, e sem isso ele não entra. Se a janela é anônima, use uma comum. Se não é, permita que este endereço guarde dados. Depois recarregue a página, ou abra de novo o link.",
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
      "Não foi possível falar com o serviço. Tentando de novo… Veja se o computador do FoldBots está ligado e, se você está em outro aparelho, se o Tailscale está ativo nele.",
    ],
  ])("%s", async (_, how, text) => {
    open(how);
    await says(text);
  });

  it("that the link was used, and what to do when it was by another", async () => {
    const door = new MockDoor();
    door.link();
    await door.browser().post("/pair", JSON.stringify({ code: MOCK_CODE, name: "Outro", key: "o".repeat(22) }), new AbortController().signal);
    open({ door, link: MOCK_CODE });
    await says(
      "Este link já foi usado. Se não foi você, outro aparelho entrou com ele. No computador do FoldBots, repita o comando que inicia o serviço com a palavra devices no fim para ver os aparelhos, e com remove e o id para remover o que você não reconhecer. Para autorizar este aparelho, gere outro link.",
    );
  });

  it("nothing of a program by its name, nor of one way as the only one", () => {
    const sentences = Object.values(t.entry.refused);
    expect(sentences).toHaveLength(10);
    for (const sentence of sentences) expect(sentence).not.toMatch(/foldbots-|\b(só|somente|apenas)\b/i);
  });
});

describe("a page that is in", () => {
  it.each([[404], [403], [413], [503]])("shows the space when /session answers %i", async (status) => {
    open({ before: (door) => door.answersOnly({ status, body: "" }) });
    expect((await screen.findAllByRole("heading", { level: 1 }))[0]?.textContent).toBe("Lume");
  });

  it("shows the space some seconds after a link let it in", async () => {
    open({ link: MOCK_CODE, before: (door) => door.link() });
    await says("Pronto. Este aparelho foi autorizado como Chrome no Android.");
    await vi.waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })[0]?.textContent).toBe("Lume"), { timeout: 5000 });
  }, 10_000);
});

describe("a device removed with its page open", () => {
  const REMOVED = `Este aparelho foi removido. Para voltar, abra aqui um link novo. ${PAIR}`;
  const LOST = " O que você escreveu e não enviou se perdeu.";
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
    expect(said()).toBe(REMOVED);
    expect(window.history.length, "the back button does not lead to it").toBe(entries);
    for (const text of [...ofTheSpace, "Lume"]) expect(page()).not.toContain(text);
    expect(document.body.textContent).toBe(REMOVED);
  });

  it("says that a text left in the field was lost, and does not bring it back", async () => {
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const door = new MockDoor();
    const opened = open({ door, known: true });
    await opened.user.type(await field(), "um rascunho");
    remove(opened);
    expect(said()).toBe(REMOVED + LOST);
    expect(page()).not.toContain("um rascunho");
    cleanup();
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    open({ door, link: door.link("N".repeat(22)) });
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
    expect(said()).toBe(REMOVED + LOST);
  });

  it("says so of an answer half filled in", async () => {
    window.location.hash = `#/c/${channelOf(CORAL)}`;
    const opened = open({ known: true, name: "requests" });
    const [option] = await screen.findAllByRole("checkbox");
    if (option === undefined) throw new Error("the letter has no option");
    await opened.user.click(option);
    remove(opened);
    expect(said()).toBe(REMOVED + LOST);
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
    expect(said()).toBe(REMOVED + LOST);
  });

  it("says nothing of a text for a field of spaces only", async () => {
    window.location.hash = `#/c/${channelOf(MUSGO)}`;
    const opened = open({ known: true });
    await opened.user.type(await field(), "   ");
    remove(opened);
    expect(said()).toBe(REMOVED);
  });
});
