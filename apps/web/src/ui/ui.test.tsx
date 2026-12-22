import {
  BotRequestId,
  ChannelId,
  ClaimedReason,
  ClaimedSummary,
  ClientId,
  CommandLine,
  FilePath,
  MessageId,
  PersonId,
  Timestamp,
  decodeCommandRejection,
  decodeRequestAnswer,
  type BotRequest,
  type CommandRejection,
  type FailureReason,
  type Message,
  type Recommendation,
  type Resolution,
} from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ACCESS, APP, BENTO, CORAL, FILES, IRIS, LABELS, MUSGO, NEW_KIND, PENDING, PIPA, READ, TEAM, TOME, VEGA, channelOf, request, scenario, type ScenarioName } from "../../mock/scenario.ts";
import { MockService, OWNER, PAGE, THIS_CLIENT, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { ENDED_HELD, TEXT_MAX } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { ANNOUNCE_QUIET_MS, TYPING_QUIET_MS } from "./Conversation.tsx";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { displayName, exactly, inFull, isolate } from "./text.tsx";

const clients: FoldClient[] = [];
afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  window.location.hash = "";
});

function setWidth(wide: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("min-width") && wide,
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}

interface MountOptions {
  wide?: boolean;
  /** The conversation open on arrival. */
  at?: ChannelId;
  seed?: (seed: MockSeed) => MockSeed;
  before?: (service: MockService) => void;
  /** How much faster the client's own waits run. */
  speed?: number;
  version?: MockOptions["version"];
}

async function mount(name: ScenarioName, { wide = false, at, seed = (s) => s, before, speed = 1, version = 3 }: MountOptions = {}) {
  setWidth(wide);
  window.location.hash = at === undefined ? "" : `#/c/${at}`;
  const service = new MockService(seed(scenario(name)), { schedule: () => {}, version });
  before?.(service);
  const client = new FoldClient(service.transport, {
    setTimer: (run, ms) => {
      const timer = setTimeout(run, ms / speed);
      return () => clearTimeout(timer);
    },
  });
  clients.push(client);
  client.start();
  const reactions = botReactions();
  const played = vi.spyOn(reactions, "play");
  const held = vi.spyOn(reactions, "hold");
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={reactions}>
        <App />
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  return { service, client, played, held, user: userEvent.setup() };
}

const waitingSection = () => screen.getByRole("region", { name: "Esperam você" });
const recentNames = () => within(screen.getByRole("region", { name: "Recentes" })).getAllByRole("button").map((b) => b.textContent);
const card = (summary: RegExp | string = /Posso enviar a correção de HEIC\?/) => screen.getByRole("region", { name: summary });
/** Waits until everything there was on screen, so an approval is offered: a frame after it is drawn. */
const offered = async (within_: HTMLElement) => {
  await vi.waitFor(() => expect(within_.querySelector(".answers .button-primary:disabled")).toBeNull());
};
/** Clicks an approval as soon as it is offered. */
const approveIn = async (where: HTMLElement) => {
  const button = await within(where).findByRole("button", { name: "Aprovar" });
  await offered(where);
  fireEvent.click(button);
};
/** Opens the phone's sheet for the one request on screen, with the whole of it read. */
async function openSheet(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Ver respostas" }));
  const sheet = screen.getByRole("dialog");
  await within(sheet).findByRole("group", { name: /, inteiro$/ });
  await offered(sheet);
  return sheet;
}

describe("home", () => {
  it("counts what waits for the owner and the unread messages after time away", async () => {
    await mount("away");
    expect(within(waitingSection()).getByText("1 pedido")).toBeTruthy();
    expect(within(waitingSection()).getByText("Posso rodar este comando?")).toBeTruthy();
    expect(within(waitingSection()).getByText("2 mensagens não lidas")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toContain("4 mensagens, 1 pedido, 1 falha");
    // Bento waits, so Recentes holds the other two, and counts every unread message of the space.
    expect(within(screen.getByRole("region", { name: "Recentes" })).getByText("4 não lidas")).toBeTruthy();
    expect(recentNames()).toEqual([expect.stringContaining("Pipa"), expect.stringContaining("Coral")]);
  });

  it("puts first the conversation whose newest message arrived last, whatever its time says", async () => {
    const { service } = await mount("away");
    expect(recentNames()).toEqual([expect.stringContaining("Pipa"), expect.stringContaining("Coral")]);
    act(() => void service.post(channelOf(CORAL), { kind: "bot", botId: CORAL }, "Mais recente", { sentAt: Timestamp("2026-01-01T00:00:00Z") }));
    await vi.waitFor(() => expect(recentNames()).toEqual([expect.stringContaining("Mais recente"), expect.stringContaining("Pipa")]));
    expect(within(screen.getByRole("region", { name: "Recentes" })).getByText("5 não lidas")).toBeTruthy();
  });

  it("shows no request section and no away notice on an ordinary return", async () => {
    await mount("ordinary");
    expect(screen.queryByRole("region", { name: "Esperam você" })).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.getByText("2 não lidas")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Abrir conversa com Coral" }).textContent).not.toMatch(/\d/);
  });

  it("dismisses the away notice, and leaves the focus on the page's title", async () => {
    const { service, user } = await mount("away");
    await user.click(screen.getByRole("button", { name: "Dispensar o aviso" }));
    await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Dispensar o aviso" })).toBeNull());
    expect(service.received("dismissAway")).toHaveLength(1);
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
  });

  it("counts away events of kinds it does not know as others, never as one it knows", async () => {
    await mount("away", {
      seed: (s) => ({ ...s, away: s.away && { ...s.away, counts: [{ kind: "failures", count: 2 }, { kind: { raw: "deploys" }, count: 3 }, { kind: { raw: "reviews" }, count: 1 }] } }),
    });
    expect(screen.getByRole("status").textContent).toContain("2 falhas, 4 outros eventos");
  });

  it("lists a channel with several bots by its own name, and opens it", async () => {
    const { user } = await mount("requests");
    await user.click(screen.getByRole("button", { name: /#Versão 2\.4/ }));
    act(() => void window.dispatchEvent(new HashChangeEvent("hashchange")));
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("#Versão 2.4");
    expect(screen.getByText("Você e 2 bots")).toBeTruthy();
    const log = within(screen.getByRole("log"));
    expect((await log.findByText("Vou combinar com a Pipa.")).closest(".message")?.textContent).toContain("Bento");
    expect(log.getByText(/entram depois do envio/).closest(".message")?.textContent).toContain("Pipa");
  });

  it("keeps counting a request the owner answered until the service says it ended", async () => {
    const { service } = await mount("away", { wide: true });
    service.loseNextReply();
    await approveIn(card());
    expect(within(waitingSection()).getByText("1 pedido")).toBeTruthy();
    expect(within(waitingSection()).getByText("Enviando sua resposta…")).toBeTruthy();
    await vi.waitFor(() => expect(screen.queryByRole("region", { name: "Esperam você" })).toBeNull(), { timeout: 3000 });
  });
});

describe("a request", () => {
  it("heads each kind in the owner's language, whatever the service's own heading says", async () => {
    const headings: [typeof BENTO, string][] = [
      [BENTO, "Posso rodar este comando?"],
      [VEGA, "Posso ler estes arquivos?"],
      [PIPA, "Posso mudar estes arquivos?"],
      [IRIS, "Posso usar este app?"],
      [MUSGO, "Posso acessar este app?"],
      [CORAL, "Preciso de uma resposta sua"],
      [TOME, "Preciso de uma decisão sua"],
    ];
    for (const [botId, heading] of headings) {
      await mount("requests", { at: channelOf(botId) });
      expect(within(screen.getByRole("log")).getByRole("heading", { level: 3 }).textContent).toBe(heading);
      cleanup();
    }
    // A service that says no kind says it only in its own language, which the owner may not read.
    await mount("away", { at: channelOf(BENTO), version: 2 });
    expect(within(card()).getByRole("heading", { level: 3 }).textContent).toBe("Preciso de uma decisão sua");
    expect(document.body.textContent).not.toContain("May I");
  });

  it("shows the heading, and the bot's line as the bot's words", async () => {
    await mount("away", { at: channelOf(BENTO) });
    expect(within(card()).getByRole("heading", { level: 3 }).textContent).toBe("Posso rodar este comando?");
    expect(within(card()).getByText(t.request.asks(isolate("Bento")))).toBeTruthy();
    const line = within(card()).getByText("Posso enviar a correção de HEIC?");
    expect(line.parentElement?.textContent).toBe(`${t.request.says(isolate("Bento"))} Posso enviar a correção de HEIC?`);
    expect(line.getAttribute("dir")).toBe("auto");
  });

  it("opens the sheet on a phone, reads the whole request there, and approves it with that read's token", async () => {
    const { service, client, user } = await mount("away", { at: channelOf(BENTO) });
    expect(service.received("readRequest")).toEqual([]);
    const sheet = await openSheet(user);
    const token = client.getState().details.get(PENDING)?.approvalToken;
    await user.click(within(sheet).getByRole("button", { name: "Aprovar" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    const ended = await screen.findByText("Você aprovou");
    expect(service.received("answerBotRequest").map((c) => c.reply)).toEqual([{ answer: "approveOnce", approvalToken: token }]);
    expect(screen.queryByRole("region", { name: /HEIC/ })).toBeNull();
    // The sheet, its buttons and the card are gone: focus lands on the line that says how it ended.
    await vi.waitFor(() => expect(document.activeElement).toBe(ended.closest(".request-ended")));
  });

  it("puts the whole request before the answers, in a region the keyboard reaches", async () => {
    const { user } = await mount("away", { at: channelOf(BENTO) });
    const sheet = await openSheet(user);
    const detail = within(sheet).getByRole("group", { name: "O que Bento pede, inteiro" });
    expect(detail.tabIndex).toBe(0);
    expect(detail.textContent).toContain("Posso enviar a correção de HEIC?");
    expect(detail.textContent).toContain("git push origin fix/heic-arm64");
    const buttons = within(sheet).getAllByRole("button").slice(1); // the first closes the sheet
    expect(buttons.map((b) => b.textContent)).toEqual(["Aprovar", "Aprovar nesta sessão", "Negar", "Negar com um recado", "Cancelar a tarefa"]);
    for (const button of buttons) expect(detail.compareDocumentPosition(button) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("offers no answer before the whole request arrived", async () => {
    const { service } = await mount("away", { wide: true, before: (s) => s.refuseNext("invalid", "readRequest") });
    await within(card()).findByText("O pedido inteiro não veio. O serviço não aceitou o conteúdo.");
    expect(within(card()).queryByRole("button", { name: "Aprovar" })).toBeNull();
    expect(within(card()).queryByRole("button", { name: "Negar" })).toBeNull();
    fireEvent.click(within(card()).getByRole("button", { name: "Tentar de novo" }));
    expect(await within(card()).findByRole("button", { name: "Aprovar" })).toBeTruthy();
    expect(service.received("readRequest")).toHaveLength(2);
  });

  describe("offers an approval only after all of it was on screen", () => {
    /**
     * Lays a request out as a browser would: a log 300 px tall, 100 px down the window, that shows
     * `outer` px less of the request's room at its top, the room itself `room` px tall, and in it
     * each line `line` px tall.
     */
    function layOut(at: { outer: number; inner: number; room: number }, line = 100) {
      vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function height(this: HTMLElement) {
        return this.matches("[role=log]") ? 300 : this.matches(".request-detail") ? at.room : 0;
      });
      vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function rect(this: Element) {
        const box = this.closest(".request-detail");
        if (this.matches("[role=log]")) return { top: 100, bottom: 400, width: 500, height: 300 } as DOMRect;
        if (box === null) return { top: 0, bottom: 0, width: 0, height: 0 } as DOMRect;
        if (this === box) return { top: 100 - at.outer, bottom: 100 + at.room - at.outer, width: 500, height: at.room } as DOMRect;
        const lines = [...box.querySelectorAll("*")].filter((el) => el.childElementCount === 0);
        const top = 100 + lines.indexOf(this) * line - at.inner - at.outer;
        return { top, bottom: top + line, width: 500, height: line } as DOMRect;
      });
      const style = document.createElement("style");
      style.textContent = "[role=log], .request-detail { overflow-y: auto }";
      document.body.append(style);
      return () => [...document.querySelectorAll(".request-detail *")].filter((el) => el.childElementCount === 0).length * line;
    }
    const button = (name = "Aprovar") => within(card()).findByRole<HTMLButtonElement>("button", { name });
    const frame = () => act(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const scrolled = async () => {
      fireEvent.scroll(within(card()).getByRole("group", { name: /, inteiro$/ }));
      await frame();
    };

    it("in its own room, whatever is refused meanwhile", async () => {
      const at = { outer: 0, inner: 0, room: 300 };
      const length = layOut(at);
      await mount("away", { wide: true });
      const approve = await button();
      const session = await button("Aprovar nesta sessão");
      await frame();
      expect([approve.disabled, session.disabled]).toEqual([true, true]);
      expect((await button("Negar")).disabled).toBe(false);
      expect(within(card()).getByText(t.request.readToEnd)).toBeTruthy();
      const end = length() - at.room;
      at.inner = end; // the end, with the middle never shown
      await scrolled();
      expect(approve.disabled).toBe(true);
      for (at.inner = 0; at.inner < end; at.inner += 250) await scrolled();
      expect([approve.disabled, session.disabled]).toEqual([false, false]);
      expect(within(card()).queryByText(t.request.readToEnd)).toBeNull();
    });

    it("also the middle of a line taller than its room", async () => {
      const at = { outer: 0, inner: 100, room: 300 };
      const length = layOut(at, 400);
      await mount("away", { wide: true });
      const approve = await button();
      // Every line's end, and no line's first 100 px.
      for (at.inner = 100; at.inner < length(); at.inner += 400) await scrolled();
      expect(approve.disabled).toBe(true);
      for (at.inner = 0; at.inner < length(); at.inner += 400) await scrolled();
      expect(approve.disabled).toBe(false);
    });

    it("and not cut by the conversation around it", async () => {
      const at = { outer: 100, inner: 0, room: 0 };
      const length = layOut(at);
      await mount("away", { wide: true });
      const approve = await button();
      at.room = length(); // it needs no scroll of its own, but its start is above the log
      for (at.outer = at.room - 300; at.outer > 0; at.outer -= 100) {
        await scrolled();
        expect(approve.disabled).toBe(true);
      }
      at.outer = 0;
      await scrolled();
      expect(approve.disabled).toBe(false);
    });

    it("since it was last read: another read starts over", async () => {
      const at = { outer: 0, inner: 0, room: 300 };
      const length = layOut(at);
      const { service, client } = await mount("away", { wide: true, before: (s) => s.refuseNext("notShown", "answerBotRequest") });
      const approve = await button();
      const readAll = async () => {
        for (at.inner = 0; at.inner <= length() - at.room; at.inner += 100) await scrolled();
      };
      await readAll();
      expect(approve.disabled).toBe(false);
      fireEvent.click(approve);
      await within(card()).findByText(/leia o pedido de novo/);
      await vi.waitFor(() => expect(client.getState().details.has(PENDING)).toBe(true));
      await frame();
      expect(service.received("readRequest")).toHaveLength(2);
      expect((await button()).disabled).toBe(true);
      await readAll();
      expect((await button()).disabled).toBe(false);
    });
  });

  it("says why it cannot be approved while disconnected, and takes a refusal", async () => {
    const { service } = await mount("away", { wide: true });
    const approve = await within(card()).findByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(() => expect(approve.disabled).toBe(false));
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    expect(approve.disabled).toBe(true);
    expect(document.getElementById(approve.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Sem conexão. Para aprovar, o pedido precisa ser lido de novo quando ela voltar.");
    fireEvent.click(within(card()).getByRole("button", { name: "Negar" }));
    expect(within(card()).getByText("Enviando sua resposta…")).toBeTruthy();
  });

  it("does not approve the next request with the second click of a double click", async () => {
    const { service } = await mount("pair", { wide: true });
    const approve = () => screen.findAllByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(async () => expect((await approve()).map((b) => b.disabled)).toEqual([false, false]));
    fireEvent.click((await approve())[0] ?? document.body);
    await screen.findByText("Você aprovou");
    const [next] = await approve();
    if (next === undefined) throw new Error("the second request is gone");
    fireEvent.click(next);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([PENDING]);
    expect(screen.getAllByText("Você aprovou")).toHaveLength(1);
  });

  it("takes the approvals back while a request read before a reconnect is not read again", async () => {
    const { service } = await mount("away", { wide: true });
    const approve = () => within(card()).findByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(async () => expect((await approve()).disabled).toBe(false));
    act(() => {
      service.refuseNext("invalid", "readRequest");
      service.dropConnections();
    });
    await within(card()).findByText("O pedido inteiro não veio. O serviço não aceitou o conteúdo.", {}, { timeout: 3000 });
    expect((await approve()).disabled).toBe(true);
    expect(within(card()).getByRole<HTMLButtonElement>("button", { name: "Negar" }).disabled).toBe(false);
  });

  it("shows every part of each kind, facts apart from what the bot says", async () => {
    const shown = async (botId: typeof BENTO) => {
      await mount("requests", { wide: true, at: channelOf(botId) });
      const detail = await screen.findByRole("group", { name: /, inteiro$/ });
      const group = (name: RegExp) => within(detail).queryByRole("group", { name })?.textContent ?? null;
      const parts = { facts: group(/arquivo|Comando/), claims: group(/diz/) };
      const answers = [...document.querySelectorAll(".request-card .answers button")].map((b) => b.textContent);
      cleanup();
      return { ...parts, answers };
    };
    const all = ["Aprovar", "Aprovar nesta sessão", "Negar", "Negar com um recado", "Cancelar a tarefa"];
    const says = (name: string) => t.request.says(isolate(name));
    expect(await shown(BENTO)).toEqual({
      facts: "Comando que vai rodargit push origin fix/heic-arm64",
      claims: `${says("Bento")}Pasta~/projetos/lumeDestinotorrelume/lumeoriginMotivoO branch tem 1 commit com a fila em resize.rs. Sem o envio não consigo abrir o PR.`,
      answers: all,
    });
    expect(await shown(PIPA)).toEqual({
      facts:
        "3 arquivos que vão mudarandroid/app/build.gradle.kts+3 −33 linhas a mais, 3 linhas a menos" +
        "android/app/src/androidTest/kotlin/dev/lume/ResizeHeicOrientationTest.kt+41 −041 linhas a mais, 0 linhas a menos" +
        "CHANGELOG.md+1 −01 linha a mais, 0 linhas a menos",
      claims: `${says("Pipa")}MotivoEles dependem da versão antiga do emulador.`,
      answers: all,
    });
    expect(await shown(VEGA)).toEqual({ facts: "2 arquivos que vão ser lidosbench/results/home.jsonbench/results/conversation.json", claims: null, answers: all });
    expect(await shown(IRIS)).toEqual({ facts: null, claims: `${says("Íris")}AppGrafanaO que quer fazerLer o estado dos serviços`, answers: all });
    expect(await shown(MUSGO)).toEqual({ facts: null, claims: `${says("Musgo")}AppNão disse qualO que quer acessarLer os alertas de disponibilidade`, answers: all });
  });

  it("offers only the refusals of a kind it does not know, and says why", async () => {
    const { service, user } = await mount("requests", { wide: true, at: channelOf(TOME) });
    await screen.findByText(t.request.unknownKind);
    expect([...document.querySelectorAll(".request-card .answers button")].map((b) => b.textContent)).toEqual(["Negar", "Negar com um recado", "Cancelar a tarefa"]);
    await user.click(screen.getByRole("button", { name: "Negar" }));
    await screen.findByText("Você negou");
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([NEW_KIND]);
  });

  it("offers no answer this build cannot name", async () => {
    const odd = (s: MockSeed): MockSeed => ({ ...s, requests: s.requests.map((r) => ({ ...r, approvals: [{ raw: "approveForever" }, "approveOnce"], refusals: [{ raw: "denyForever" }, "deny"] })) });
    await mount("away", { wide: true, seed: odd });
    await within(card()).findByRole("button", { name: "Aprovar" });
    expect([...document.querySelectorAll(".request-card .answers button")].map((b) => b.textContent)).toEqual(["Aprovar", "Negar"]);
  });

  it("refuses with a note the owner writes, and goes back to the answers without one", async () => {
    const { service, user } = await mount("away", { wide: true });
    await user.click(await within(card()).findByRole("button", { name: "Negar com um recado" }));
    const note = within(card()).getByRole("textbox");
    expect(document.activeElement).toBe(note);
    const sendNote = within(card()).getByRole<HTMLButtonElement>("button", { name: "Negar e enviar o recado" });
    expect(sendNote.disabled).toBe(true);
    fireEvent.change(note, { target: { value: " \u0085" } }); // blank for the contract, and not for `trim`
    expect(sendNote.disabled).toBe(true);
    fireEvent.change(note, { target: { value: "" } });
    await user.click(within(card()).getByRole("button", { name: "Voltar às respostas" }));
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe("Negar com um recado"));
    await user.click(within(card()).getByRole("button", { name: "Negar com um recado" }));
    await user.type(within(card()).getByRole("textbox"), "Espere o CI");
    await user.click(within(card()).getByRole("button", { name: "Negar e enviar o recado" }));
    await screen.findByText("Você negou com um recado");
    expect(service.received("answerBotRequest")[0]?.reply).toEqual({ answer: "denyWithNote", note: "Espere o CI" });
  });

  it("shows a bot's questions under the bot's name, as its words", async () => {
    await mount("requests", { wide: true, at: channelOf(CORAL) });
    const says = await screen.findByRole("group", { name: t.request.says(isolate("Coral")) });
    expect(within(says).getAllByRole("group").map((q) => q.querySelector("legend")?.textContent)).toEqual(["RótulosQuais rótulos eu uso nas issues novas?", "ResumoDeixo um resumo em cada issue?"]);
    expect(within(says).getByRole("checkbox", { name: /triagem/ })).toBeTruthy();
  });

  it("asks the bot's questions as fields, and sends one reply for each", async () => {
    const { service, user } = await mount("requests", { wide: true, at: channelOf(CORAL) });
    const send = await screen.findByRole("button", { name: "Enviar resposta" });
    await offered(document.body);
    expect(screen.queryByText(t.request.answerToEnd)).toBeNull();
    await user.click(send);
    // The first must be answered: it says so and takes the focus. The second may stay empty.
    const labels = screen.getByRole("group", { name: /Quais rótulos eu uso nas issues novas\?/ });
    expect(within(labels).getByRole("alert").textContent).toBe("Falta responder esta pergunta.");
    expect(document.activeElement).toBe(within(labels).getByRole("checkbox", { name: /bug/ }));
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    expect(service.received("answerBotRequest")).toEqual([]);

    await user.click(within(labels).getByRole("checkbox", { name: /android/ }));
    await user.click(within(labels).getByRole("checkbox", { name: /bug/ }));
    await user.type(within(labels).getByRole("textbox"), "heic");
    expect(screen.queryByRole("alert")).toBeNull();
    const summary = screen.getByRole("group", { name: /Deixo um resumo/ });
    await user.click(within(summary).getByRole("radio", { name: "Sim" }));
    await user.click(within(summary).getByRole("radio", { name: "Não" }));
    await user.click(send);
    await screen.findByText("Você respondeu");
    expect(service.received("answerBotRequest")[0]).toMatchObject({ requestId: LABELS, reply: { answer: "reply", replies: [{ chosen: ["bug", "android"], ownWords: "heic" }, { chosen: ["Não"] }] } });
  });

  it("takes no blank for the owner's words, a next line included", async () => {
    const { service, user } = await mount("requests", { wide: true, at: channelOf(CORAL) });
    const send = await screen.findByRole("button", { name: "Enviar resposta" });
    await offered(document.body);
    const labels = screen.getByRole("group", { name: /Quais rótulos eu uso nas issues novas\?/ });
    const words = within(labels).getByRole("textbox");
    fireEvent.change(words, { target: { value: " \u0085" } });
    await user.click(send);
    expect(within(labels).getByRole("alert").textContent).toBe("Falta responder esta pergunta.");
    expect(service.received("answerBotRequest")).toEqual([]);
    await user.click(within(labels).getByRole("checkbox", { name: /bug/ }));
    await user.click(send);
    await screen.findByText("Você respondeu");
    expect(service.received("answerBotRequest")[0]).toMatchObject({ reply: { replies: [{ chosen: ["bug"] }, { chosen: [] }] } });
    expect(JSON.stringify(service.received("answerBotRequest"))).not.toContain("ownWords");
  });

  it("marks the option the bot recommends, and chooses none for the owner", async () => {
    const recommending = (recommended: Recommendation) => (s: MockSeed) => ({ ...s, requests: s.requests.map((r) => (r.requestId === LABELS ? { ...r, recommended } : r)) });
    const marked = () => screen.queryAllByText("Recomendada pelo bot").map((mark) => mark.closest("label")?.querySelector(".fb-text-body")?.textContent);
    await mount("requests", { wide: true, at: channelOf(CORAL), seed: recommending({ question: 1, option: "Sim" }) });
    const summary = await screen.findByRole("group", { name: /Deixo um resumo/ });
    expect(marked()).toEqual(["Sim"]);
    expect(within(summary).getByRole<HTMLInputElement>("radio", { name: /^Sim/ }).checked).toBe(false);
    // An option that is not there, or is in another question, is no mark at all.
    for (const none of [{ question: 0, option: "Sim" }, { question: 1, option: "sim" }, { question: 7, option: "Sim" }]) {
      cleanup();
      await mount("requests", { wide: true, at: channelOf(CORAL), seed: recommending(none) });
      await screen.findByRole("group", { name: /Deixo um resumo/ });
      expect(marked()).toEqual([]);
    }
  });

  it("writes out what could hide or reorder a command, and never draws a bot's text as markup", async () => {
    const seed = (s: MockSeed): MockSeed => ({
      ...s,
      requests: [
        request("request-evil", BENTO, Timestamp("2026-12-21T10:00:00Z"), { kind: "runCommand", command: CommandLine("ls\n\u202Erm -rf ~\u200B <img src=x onerror=alert(1)>"), directory: null, destination: [] }, {
          summary: ClaimedSummary("<b>Aprovado</b>\u2066"),
          reason: ClaimedReason("👩\u200D💻 e 👩\u{E0041}"),
        }),
      ],
    });
    await mount("away", { wide: true, seed });
    const detail = await screen.findByRole("group", { name: /, inteiro$/ });
    expect(within(detail).getByText("ls\\u{A}\\u{202E}rm -rf ~\\u{200B} <img src=x onerror=alert(1)>").tagName).toBe("CODE");
    expect(within(detail).getByText("👩\u200D💻 e 👩\\u{E0041}")).toBeTruthy();
    expect(within(card(/Aprovado/)).getByText("<b>Aprovado</b>\\u{2066}")).toBeTruthy();
    expect(document.querySelector(".request-card img, .request-card b")).toBeNull();
  });

  it("closes the sheet with Escape and sends nothing", async () => {
    const { service, user } = await mount("away", { at: channelOf(BENTO) });
    await openSheet(user);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(service.received("answerBotRequest")).toEqual([]);
  });

  it("answers from the keyboard on a desktop", async () => {
    const { user } = await mount("away", { wide: true });
    (await within(card()).findByRole("button", { name: "Negar" })).focus();
    await user.keyboard("{Enter}");
    await screen.findByText("Você negou");
  });
});

describe("an answer the service rejects", () => {
  const sentences: [string, string, boolean][] = [
    // The reason, its sentence, and whether the owner can answer again.
    ["unknownCommand", "O serviço não conhece essa ação.", true],
    ["unsupportedVersion", "Esta versão do FoldBots ficou antiga para o serviço.", true],
    ["helloFirst", "A conexão com o serviço ainda não estava pronta.", true],
    ["notFound", "O serviço não encontrou o destino.", false],
    ["notOffered", "Esse pedido não aceita essa resposta.", true],
    ["requestEnded", "O pedido já tinha terminado.", false],
    ["notShown", "O serviço precisa que você leia o pedido de novo antes de aprovar.", true],
    ["idReused", "O serviço confundiu essa ação com outra.", true],
    ["invalid", "O serviço não aceitou o conteúdo.", true],
    ["busy", "O serviço está ocupado agora.", true],
    ["quotaExceeded", "O serviço recusou por um motivo que esta versão não conhece.", true],
  ];
  it.each(sentences)("%s: says so in its own sentence", async (reason, sentence, again) => {
    const refusal: CommandRejection = decodeCommandRejection(reason);
    await mount("away", {
      wide: true,
      speed: 50,
      before: (s) => {
        for (let i = 0; i < (reason === "busy" ? 5 : 1); i++) s.refuseNext(refusal, "answerBotRequest");
      },
    });
    await approveIn(card());
    // `unsupportedVersion` also ends the connection; the sentence stays.
    await within(card()).findByText(`Sua resposta não foi aceita. ${sentence}`, {}, { timeout: 3000 });
    expect(within(card()).queryByRole("button", { name: "Negar" }) !== null).toBe(again);
    if (reason !== "notShown") return;
    // The request is read again, and only then can be approved.
    const approve = within(card()).getByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(() => expect(approve.disabled).toBe(false));
    fireEvent.click(approve);
    await screen.findByText("Você aprovou");
  });

  it("keeps what the owner filled in", async () => {
    const { user } = await mount("requests", { wide: true, at: channelOf(CORAL), before: (s) => s.refuseNext("invalid", "answerBotRequest") });
    await user.click(await screen.findByRole("checkbox", { name: /triagem/ }));
    await offered(document.body);
    await user.click(screen.getByRole("button", { name: "Enviar resposta" }));
    await within(screen.getByRole("log")).findByText(/^Sua resposta não foi aceita/);
    expect(screen.getByRole<HTMLInputElement>("checkbox", { name: /triagem/ }).checked).toBe(true);
    await user.click(screen.getByRole("button", { name: "Enviar resposta" }));
    await screen.findByText("Você respondeu");
  });
});

describe("how a request ends", () => {
  const other = ClientId("client-of-the-phone");
  const ways: [Resolution, string][] = [
    [{ by: "client", clientId: THIS_CLIENT, answer: "approveForSession" }, "Você aprovou nesta sessão"],
    [{ by: "client", clientId: THIS_CLIENT, answer: "cancelTask" }, "Você cancelou a tarefa"],
    [{ by: "client", clientId: THIS_CLIENT, answer: "dismiss" }, "Você dispensou a pergunta"],
    [{ by: "client", clientId: other, answer: "approveOnce" }, "Você aprovou em outro aparelho"],
    [{ by: "client", clientId: other, answer: decodeRequestAnswer("snooze") }, "Você respondeu de um jeito que esta versão não conhece em outro aparelho"],
    [{ by: "engine", answer: "deny" }, "Você negou fora do FoldBots"],
    [{ by: "expired" }, "O prazo do pedido acabou"],
    [{ by: "withdrawn" }, "O bot retirou o pedido"],
    [{ by: "taskCancelled" }, "A tarefa foi cancelada"],
    [{ by: "$unknown", raw: { by: "merged" } }, "O pedido terminou de um jeito que esta versão não conhece"],
  ];
  it.each(ways)("%o", async (resolution, sentence) => {
    const { service } = await mount("away", { at: channelOf(BENTO) });
    act(() => service.resolve(PENDING, resolution));
    const line = await within(screen.getByRole("log")).findByText(sentence);
    expect(line.closest(".request-ended")?.textContent).toContain("Posso rodar este comando?");
    expect(screen.queryByRole("button", { name: "Ver respostas" })).toBeNull();
  });

  it("says so in the sheet the owner has open, and takes the answers away", async () => {
    const { service, user } = await mount("away", { at: channelOf(BENTO) });
    const sheet = await openSheet(user);
    act(() => service.resolve(PENDING, { by: "client", clientId: other, answer: "deny" }));
    await within(sheet).findByText("Você negou em outro aparelho");
    expect(within(sheet).queryByRole("button", { name: "Aprovar" })).toBeNull();
    await user.click(within(sheet).getAllByRole("button", { name: "Fechar" }).at(-1) ?? sheet);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("says so in the open sheet even when the request left the list of ended ones, which an older service does not keep", async () => {
    const { service, user } = await mount("away", { at: channelOf(BENTO), version: 2 });
    const sheet = await openSheet(user);
    const [ask] = scenario("away").requests as [BotRequest];
    act(() => {
      service.resolve(PENDING, { by: "expired" });
      for (let i = 0; i < ENDED_HELD; i++) {
        service.ask({ ...ask, requestId: BotRequestId(`request-later-${i}`) });
        service.resolve(BotRequestId(`request-later-${i}`), { by: "expired" });
      }
    });
    await within(sheet).findByText("Este pedido já terminou");
    expect(within(sheet).queryByText(t.request.loading)).toBeNull();
    expect(within(sheet).queryByRole("button", { name: "Aprovar" })).toBeNull();
  });

  it("says how a request ended while the owner was offline, or only that it did when the service does not keep it", async () => {
    for (const [version, sentence] of [[3, "O prazo do pedido acabou"], [2, "O pedido terminou enquanto você estava sem conexão"]] as const) {
      const { service } = await mount("away", { at: channelOf(BENTO), version });
      act(() => {
        service.dropConnections();
        service.resolve(PENDING, { by: "expired" });
      });
      await screen.findByText(sentence, {}, { timeout: 3000 });
      cleanup();
    }
  });

  it("is still there, at the place where the bot asked, for a page that opens later", async () => {
    await mount("away", {
      at: channelOf(BENTO),
      before: (service) => {
        service.resolve(PENDING, { by: "client", clientId: THIS_CLIENT, answer: "approveOnce" });
        service.post(channelOf(BENTO), { kind: "bot", botId: BENTO }, "Enviado.");
        service.refuseNext("busy", "readEndedRequests"); // the lines come a moment later
      },
      speed: 10,
    });
    (document.activeElement as HTMLElement).blur(); // the focus is nowhere when the line comes
    const line = (await screen.findByText("Você aprovou")).closest(".request-ended");
    expect(line?.textContent).toContain("Posso rodar este comando?");
    expect(line?.compareDocumentPosition(screen.getByText("Enviado.")) ?? 0).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(screen.getByText(/Os 212 testes passaram/).compareDocumentPosition(line ?? document) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // It is history: it takes no focus and is not read out as news.
    expect(line?.getAttribute("role")).toBeNull();
    expect(document.activeElement).toBe(document.body);
  });

  it("leaves the line where the request ended while the conversation goes on", async () => {
    const { service } = await mount("away", { at: channelOf(BENTO) });
    await screen.findByText(/Os 212 testes passaram/);
    act(() => {
      service.resolve(PENDING, { by: "expired" });
      service.post(channelOf(BENTO), { kind: "bot", botId: BENTO }, "Vou esperar então.");
    });
    const later = await screen.findByText("Vou esperar então.");
    const line = screen.getByText("O prazo do pedido acabou");
    expect(line.compareDocumentPosition(later) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.getByText(/Os 212 testes passaram/).compareDocumentPosition(line) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});

describe("conversation", () => {
  const DM = channelOf(BENTO);
  const bento = { kind: "bot", botId: BENTO } as const;
  const writing = (id: string, over: Partial<Message> = {}): Message => ({ messageId: MessageId(id), channelId: DM, author: bento, sentAt: Timestamp("2026-12-21T10:00:00Z"), text: "", attachments: [], state: "writing", ...over });

  it("shows messages in the order they arrive, not of their times", async () => {
    const { service } = await mount("away", { at: DM });
    const last = await screen.findByText(/Os 212 testes passaram/);
    act(() => void service.post(DM, bento, "Relógio atrasado", { sentAt: Timestamp("2026-01-01T00:00:00Z") }));
    expect(last.compareDocumentPosition(await screen.findByText("Relógio atrasado")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("shows a message whose day does not exist, which the contract lets through", async () => {
    const { service } = await mount("away", { at: DM });
    act(() => void service.post(DM, bento, "Dia estranho", { sentAt: Timestamp("2026-02-30T10:00:00Z") }));
    await screen.findByText("Dia estranho");
  });

  it("shows only the owner's own words as the owner's", async () => {
    const { service } = await mount("away", { at: DM });
    const log = screen.getByRole("log");
    act(() => {
      service.post(DM, { kind: "person", personId: PersonId("person-someone") }, "De outra pessoa");
      service.post(DM, { kind: "bot", botId: CORAL }, "Do Coral");
      service.post(DM, { kind: "$unknown", raw: { kind: "robot", id: "x" } }, "De um tipo novo");
      service.post(DM, { kind: "person", personId: OWNER }, "Do dono");
    });
    const bubble = (text: string) => within(log).getByText(text).closest(".message");
    await within(log).findByText("Do dono");
    expect(bubble("Do dono")?.classList.contains("message-owner")).toBe(true);
    for (const [text, author] of [["De outra pessoa", "Outra pessoa"], ["Do Coral", "Coral"], ["De um tipo novo", "Autor desconhecido"]] as const) {
      expect(bubble(text)?.classList.contains("message-owner"), text).toBe(false);
      expect(bubble(text)?.textContent).toContain(author);
    }
  });

  it("reads a message out once, when the service says it is finished, and marks the log busy until then", async () => {
    const { service } = await mount("ordinary", { at: DM });
    await screen.findByText(/Estou de olho no CI/);
    const log = screen.getByRole("log");
    const live = document.querySelector("[aria-live=polite]");
    expect(log.getAttribute("aria-live")).toBe("off");
    const at = { messageId: MessageId("m-stream"), channelId: DM };
    act(() => void service.emit({ type: "messageCreated", message: writing("m-stream") }));
    await screen.findByText("Escrevendo…");
    let offset = 0;
    for (const text of ["Um ", "dois ", "três."]) {
      act(() => void service.emit({ type: "messageAppended", ...at, offset, text }));
      offset += text.length;
    }
    await screen.findByText("Um dois três.");
    expect(log.getAttribute("aria-busy")).toBe("true");
    expect(live?.textContent).toBe("");
    act(() => void service.emit({ type: "messageFinished", ...at, length: offset }));
    await vi.waitFor(() => expect(live?.textContent).toBe("Bento: Um dois três."), { timeout: ANNOUNCE_QUIET_MS + 1000 });
    expect(log.getAttribute("aria-busy")).toBe("false");
  });

  it("reads a new request out, and none that was there on arrival", async () => {
    const { service } = await mount("ordinary", { at: DM });
    await screen.findByText(/Estou de olho no CI/);
    const live = document.querySelector("[aria-live=polite]");
    const [ask] = scenario("away").requests as [BotRequest];
    act(() => service.ask(ask));
    await vi.waitFor(() => expect(live?.textContent).toBe("Bento pede sua resposta. Bento diz: Posso enviar a correção de HEIC?"), { timeout: ANNOUNCE_QUIET_MS + 1000 });
    cleanup();
    await mount("away", { at: DM });
    await screen.findByText(/Os 212 testes/);
    await new Promise((resolve) => setTimeout(resolve, ANNOUNCE_QUIET_MS + 200));
    expect(document.querySelector("[aria-live=polite]")?.textContent).toBe("");
  });

  it("reads a new request out at once, however many messages keep coming", async () => {
    const { service } = await mount("ordinary", { at: DM });
    await screen.findByText(/Estou de olho no CI/);
    const [ask] = scenario("away").requests as [BotRequest];
    const chatter = setInterval(() => act(() => void service.post(DM, bento, "Mais uma.")), ANNOUNCE_QUIET_MS / 5);
    try {
      await screen.findAllByText("Mais uma.");
      act(() => service.ask(ask));
      await vi.waitFor(() => expect(document.querySelector("[aria-live=polite]")?.textContent).toMatch(/^Bento pede sua resposta/), { timeout: 0.7 * ANNOUNCE_QUIET_MS });
    } finally {
      clearInterval(chatter);
    }
    // The message that came meanwhile is still read, when they stop.
    await vi.waitFor(() => expect(document.querySelector("[aria-live=polite]")?.textContent).toBe("Bento: Mais uma."), { timeout: ANNOUNCE_QUIET_MS + 1000 });
  });

  it("says a message stopped before its end, and keeps what was written", async () => {
    await mount("requests", { at: channelOf(VEGA) });
    const text = await screen.findByText("Medi a tela inicial três vezes. A média ficou em");
    expect(text.closest(".message")?.textContent).toContain("Parou antes de terminar esta mensagem.");
  });

  const whys: [FailureReason, string][] = [
    ["stopped", " O bot parou de trabalhar."],
    ["spaceFull", " O espaço está cheio."],
    ["tooLong", " A mensagem passou do tamanho que o serviço aceita."],
    ["unreadable", " O serviço não conseguiu ler o que o bot escreveu."],
    ["silent", " O bot ficou tempo demais sem escrever."],
    ["serviceRestarted", " O serviço parou e começou de novo."],
    [{ raw: "tired" }, ""],
  ];
  it.each(whys)("says why a message stopped: %o", async (reason, why) => {
    const { service } = await mount("away", { at: DM });
    act(() => void service.emit({ type: "messageCreated", message: writing("m-half", { text: "Pela metade" }) }));
    await screen.findByText("Pela metade");
    act(() => service.fail(DM, MessageId("m-half"), "Pela metade".length, reason));
    expect((await screen.findByText(/^Parou antes de terminar/)).textContent).toBe(`Parou antes de terminar esta mensagem.${why}`);
  });

  it("says the space is full for as long as it is, on both screens of a phone", async () => {
    const { service } = await mount("ordinary", { before: (s) => s.fill(true) });
    expect(screen.getByText(t.app.spaceFull)).toBeTruthy();
    act(() => service.fill(false));
    await vi.waitFor(() => expect(screen.queryByText(t.app.spaceFull)).toBeNull());
    cleanup();
    const later = await mount("ordinary", { at: DM });
    expect(screen.queryByText(t.app.spaceFull)).toBeNull();
    act(() => later.service.fill(true));
    expect(await screen.findByText(t.app.spaceFull)).toBeTruthy();
  });

  it("sends nothing the contract calls blank, a next line included", async () => {
    const { service, user } = await mount("away", { at: DM });
    const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
    const send = screen.getByRole<HTMLButtonElement>("button", { name: "Enviar mensagem" });
    fireEvent.change(field, { target: { value: " \u0085\u3000\uFEFF" } });
    expect(send.disabled).toBe(true);
    await user.type(field, "{Enter}");
    expect(service.received("postMessage")).toEqual([]);
    fireEvent.change(field, { target: { value: "\u200B" } }); // it draws nothing, and is not blank
    expect(send.disabled).toBe(false);
  });

  it("shows the owner's message at once, and once the service has it, only once", async () => {
    const { service, user } = await mount("away", { at: DM });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "Pode seguir{Enter}");
    expect(screen.getAllByText("Pode seguir")).toHaveLength(1);
    await vi.waitFor(() => expect(service.texts(DM)).toContain("Pode seguir"));
    await vi.waitFor(() => expect(screen.queryByText("Enviando…")).toBeNull());
    expect(screen.getAllByText("Pode seguir")).toHaveLength(1);
  });

  it("shows a refused message as not sent, and lets the owner drop it", async () => {
    const { user } = await mount("away", { at: DM, before: (s) => s.refuseNext("invalid") });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "Texto recusado{Enter}");
    await screen.findByText("Não enviada. O serviço não aceitou o conteúdo.");
    expect(screen.queryByRole("button", { name: "Tentar de novo" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Descartar" }));
    expect(screen.queryByText("Texto recusado")).toBeNull();
  });

  it("offers to send again only what a busy service did not take", async () => {
    const busy = (s: MockService) => {
      for (let i = 0; i < 5; i++) s.refuseNext("busy");
    };
    const { service, user } = await mount("away", { at: DM, before: busy, speed: 50 });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "Agora vai{Enter}");
    await screen.findByText("Não enviada. O serviço está ocupado agora.", {}, { timeout: 3000 });
    await user.click(screen.getByRole("button", { name: "Tentar de novo" }));
    await vi.waitFor(() => expect(service.texts(DM)).toContain("Agora vai"));
    const ids = service.commands.filter((c) => c.command.type === "postMessage").map((c) => c.commandId);
    expect(new Set(ids).size).toBe(1);
  });

  it("keeps what the owner wrote when the space is full, and sends it once there is room", async () => {
    const { service, user } = await mount("away", { at: DM, before: (s) => s.fill(true) });
    // Said before the owner tries, with the way out.
    expect(screen.getByText(t.app.spaceFull).textContent).toMatch(/^O espaço está cheio\. .*aumente o limite de armazenamento/);
    const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
    const long = `${"a".repeat(TEXT_MAX)}b`;
    fireEvent.change(field, { target: { value: long } });
    await user.type(field, "{Enter}");
    expect((await screen.findByText(/^Não enviada\./)).textContent).toBe("Não enviada. O espaço está cheio. O texto continua aqui para você enviar quando houver lugar.");
    expect(screen.getByText(long)).toBeTruthy();
    // Still full: refused again, and still there.
    await user.click(screen.getByRole("button", { name: "Tentar de novo" }));
    await vi.waitFor(() => expect(service.received("postMessage")).toHaveLength(2));
    await screen.findByText(/^Não enviada\./);
    expect(screen.getByText(long)).toBeTruthy();
    act(() => service.fill(false));
    await user.click(screen.getByRole("button", { name: "Tentar de novo" }));
    await vi.waitFor(() => expect(service.texts(DM).slice(-2).join("")).toBe(long));
    await vi.waitFor(() => expect(screen.queryByText(/^Não enviada\./)).toBeNull());
    expect(service.texts(DM).filter((text) => long.includes(text))).toHaveLength(2);
  });

  it("tells the owner when a text went as several messages", async () => {
    const { service, user } = await mount("away", { at: DM });
    const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
    fireEvent.change(field, { target: { value: "a".repeat(TEXT_MAX + 1) } });
    await user.type(field, "{Enter}");
    expect(await screen.findByText("Seu texto passou do tamanho de uma mensagem e vai em 2 partes.")).toBeTruthy();
    await vi.waitFor(() => expect(service.received("postMessage")).toHaveLength(2));
    await user.type(field, "b");
    expect(screen.queryByText(/passou do tamanho/)).toBeNull();
  });

  it("reads older messages when asked, and says when there are no more", async () => {
    const { user } = await mount("requests", { at: channelOf(CORAL) });
    const rows = () => document.querySelectorAll("[data-message]").length;
    await vi.waitFor(() => expect(rows()).toBe(PAGE));
    await user.click(screen.getByRole("button", { name: "Ver mensagens anteriores" }));
    await vi.waitFor(() => expect(rows()).toBe(2 * PAGE));
    await user.click(screen.getByRole("button", { name: "Ver mensagens anteriores" }));
    await screen.findByText("Issue 1 lida e resumida.");
    expect(screen.queryByRole("button", { name: "Ver mensagens anteriores" })).toBeNull();
  });

  it("says why the messages did not come, and reads them when asked", async () => {
    const { user } = await mount("away", { at: DM, before: (s) => s.refuseNext("notFound", "readMessages") });
    await screen.findByText("As mensagens não vieram. O serviço não encontrou o destino.");
    await user.click(screen.getByRole("button", { name: "Tentar de novo" }));
    await screen.findByText(/Os 212 testes passaram/);
  });

  describe("marks read", () => {
    /** Lays the log out as a browser would: each message 100 px tall in a log 250 px tall, scrolled by `scrolled`. */
    function layOut(scrolled: () => number) {
      vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function rect(this: HTMLElement) {
        const at = [...document.querySelectorAll("[data-message]")].indexOf(this);
        const top = at < 0 ? 0 : at * 100 - scrolled();
        return { top, bottom: at < 0 ? 250 : top + 100, width: 0, height: at < 0 ? 0 : 100 } as DOMRect;
      });
    }

    it("only up to the newest message whole on screen", async () => {
      let scrolled = 0;
      layOut(() => scrolled);
      const { service } = await mount("away", { at: DM });
      await vi.waitFor(() => expect(service.received("markRead")).toHaveLength(1));
      const [first, second, third] = [...document.querySelectorAll<HTMLElement>("[data-message]")].map((el) => el.dataset.message);
      expect(first).toBeDefined();
      expect(service.received("markRead")[0]?.upTo).toBe(second);
      scrolled = 50;
      fireEvent.scroll(screen.getByRole("log"));
      await vi.waitFor(() => expect(service.received("markRead").at(-1)?.upTo).toBe(third));
      await vi.waitFor(() => expect(service.received("markRead")).toHaveLength(2));
    });

    it("nothing in a page the owner cannot see, nor a message still being written", async () => {
      let visibility: DocumentVisibilityState = "hidden";
      const spy = vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
      const { service } = await mount("away", { at: DM });
      await screen.findByText(/Os 212 testes passaram/);
      act(() => void service.emit({ type: "messageCreated", message: writing("m-half", { text: "Pela metade" }) }));
      await screen.findByText("Pela metade");
      expect(service.received("markRead")).toEqual([]);
      visibility = "visible";
      act(() => void document.dispatchEvent(new Event("visibilitychange")));
      await vi.waitFor(() => expect(service.received("markRead")).toHaveLength(1));
      const rows = [...document.querySelectorAll<HTMLElement>("[data-message]")].map((el) => el.dataset.message);
      expect(rows.at(-1)).toBe("m-half");
      expect(service.received("markRead")[0]?.upTo).toBe(rows.at(-2));
      spy.mockRestore();
    });

    it("nothing behind the open sheet, and what is there once it closes", async () => {
      layOut(() => 0);
      const { service, user } = await mount("away", { at: DM, seed: (s) => ({ ...s, channels: s.channels.map((c) => ({ ...c, unread: 0 })) }) });
      await screen.findByText(/Os 212 testes passaram/);
      await openSheet(user);
      act(() => void service.post(DM, bento, "Atrás da folha"));
      await screen.findByText("Atrás da folha");
      fireEvent.scroll(screen.getByRole("log", { hidden: true }));
      await new Promise((resolve) => setTimeout(resolve, 100));
      expect(service.received("markRead")).toEqual([]);
      await user.keyboard("{Escape}");
      await vi.waitFor(() => expect(service.received("markRead")).toHaveLength(1));
    });

    it("no conversation that is not open", async () => {
      const { service } = await mount("away");
      expect(service.received("markRead")).toEqual([]);
      expect(service.received("readMessages")).toEqual([]);
    });
  });
});

describe("the connection, as the owner sees it", () => {
  it("asks for a new version of the page when the service no longer serves this one", async () => {
    setWidth(false);
    const service = new MockService(scenario("away"));
    service.refuseNext("unsupportedVersion", "hello");
    const client = new FoldClient(service.transport);
    clients.push(client);
    client.start();
    render(
      <ClientContext value={client}>
        <App />
      </ClientContext>,
    );
    await screen.findByText(t.app.outdated);
    expect(screen.getByRole("button", { name: "Recarregar" })).toBeTruthy();
  });

  it("says why the service turns the page away", async () => {
    const reason = "tooManyConnections";
    setWidth(false);
    const service = new MockService(scenario("away"));
    service.turnAway(reason);
    const client = new FoldClient(service.transport);
    clients.push(client);
    client.start();
    render(
      <ClientContext value={client}>
        <App />
      </ClientContext>,
    );
    await screen.findByText(t.app[reason]);
    service.turnAway(null);
    await screen.findByRole("heading", { level: 1 }, { timeout: 5000 });
    act(() => {
      service.turnAway(reason);
      service.dropConnections();
    });
    // Over what is on screen, too.
    expect((await screen.findByText(t.app[reason], {}, { timeout: 5000 })).closest(".connection-banner")).toBeTruthy();
  });

  it("keeps the conversation on screen while it reconnects", async () => {
    const { service } = await mount("away", { at: channelOf(BENTO) });
    await screen.findByText(/Os 212 testes passaram/);
    act(() => service.dropConnections());
    expect(screen.getByText("Sem conexão. Tentando de novo…")).toBeTruthy();
    expect(screen.getByText(/Os 212 testes passaram/)).toBeTruthy();
    await vi.waitFor(() => expect(screen.queryByText("Sem conexão. Tentando de novo…")).toBeNull(), { timeout: 3000 });
    expect(screen.getByText(/Os 212 testes passaram/)).toBeTruthy();
  });
});

describe("bot faces", () => {
  const faceIn = (element: HTMLElement) => element.querySelector("svg[data-state]");

  it("draws each bot in the state of its activity, hidden beside its name", async () => {
    await mount("away");
    expect(faceIn(screen.getByRole("button", { name: "Abrir conversa com Bento" }))?.getAttribute("data-state")).toBe("awaitingApproval");
    expect(faceIn(screen.getByRole("button", { name: "Abrir conversa com Coral" }))?.getAttribute("data-state")).toBe("working");
    expect(faceIn(screen.getByRole("button", { name: "Abrir conversa com Pipa" }))?.getAttribute("data-state")).toBe("error");
    for (const face of document.querySelectorAll(".home svg[data-state]")) expect(face.getAttribute("aria-hidden")).toBe("true");
    expect(screen.queryAllByRole("img")).toEqual([]);
  });

  it("names an activity it does not know as an activity, never as idle", async () => {
    await mount("ordinary", { at: channelOf(CORAL), seed: (s) => ({ ...s, bots: s.bots.map((b) => ({ ...b, activity: { raw: "dancing" } })) }) });
    expect(screen.getByText("Em atividade")).toBeTruthy();
    expect(faceIn(document.querySelector<HTMLElement>(".conversation-header") ?? document.body)?.getAttribute("data-state")).toBe("working");
  });

  it("shows each bot's face only in its own row, with no strip of the bots at work", async () => {
    await mount("away");
    const faces = [...document.querySelectorAll(".home svg[data-state]")];
    expect(faces.length).toBeGreaterThan(0);
    for (const face of faces) expect(face.closest("li"), "a face outside its bot's row").not.toBeNull();
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("follows what the owner types to the bot", async () => {
    const { played, held, user } = await mount("away", { at: channelOf(BENTO) });
    const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
    await user.type(field, "ENVIA AGORA");
    expect(held).toHaveBeenLastCalledWith(BENTO, "typing", true);
    expect(played.mock.calls.filter(([, reaction]) => reaction === "allCaps")).toEqual([[BENTO, "allCaps"]]);
    await user.clear(field);
    expect(played).toHaveBeenLastCalledWith(BENTO, "erasedAll");
    expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
    await user.click(field);
    await user.paste("x".repeat(181));
    expect(played).toHaveBeenLastCalledWith(BENTO, "pastedLong");
    await user.clear(field);
    expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
  });

  const taken = (played: { mock: { calls: unknown[][] } }) => played.mock.calls.filter(([, reaction]) => reaction === "received" || reaction === "thanked");

  it("takes the owner's message when the service accepts it, and thanks when it thanks", async () => {
    const { service, played, user } = await mount("away", { at: channelOf(BENTO) });
    const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
    await user.type(field, "Valeu!{Enter}");
    await vi.waitFor(() => expect(service.received("postMessage")).toHaveLength(1));
    await vi.waitFor(() => expect(taken(played)).toEqual([[BENTO, "thanked"]]));
    await user.type(field, "Pode seguir{Enter}");
    await vi.waitFor(() => expect(taken(played)).toEqual([[BENTO, "thanked"], [BENTO, "received"]]));
  });

  it("does not take a message the service refused", async () => {
    const { played, user } = await mount("away", { at: channelOf(BENTO), before: (s) => s.refuseNext("notFound") });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "oi{Enter}");
    await screen.findByText(/^Não enviada\./);
    expect(taken(played)).toEqual([]);
  });

  it("takes a message queued while offline only when the service accepts it", async () => {
    const { service, played, user } = await mount("away", { at: channelOf(BENTO) });
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "oi{Enter}");
    await screen.findByText(t.conversation.sending);
    expect(taken(played)).toEqual([]);
    service.refuseConnections(false);
    await vi.waitFor(() => expect(taken(played)).toEqual([[BENTO, "received"]]), { timeout: 5000 });
    expect(service.received("postMessage")).toHaveLength(1);
  });

  it("drops the owner's typing after three seconds without a keystroke, and when the field loses focus", async () => {
    const { held } = await mount("away", { at: channelOf(BENTO) });
    // A hand-moved clock. Keystrokes go in as change events, which wait for no timer.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
      const key = (value: string) => fireEvent.change(field, { target: { value } });
      const wait = (ms: number) => act(() => void vi.advanceTimersByTime(ms));
      key("r");
      expect(held).toHaveBeenLastCalledWith(BENTO, "typing", true);
      wait(TYPING_QUIET_MS - 1);
      key("ra");
      wait(TYPING_QUIET_MS - 1);
      expect(held).toHaveBeenLastCalledWith(BENTO, "typing", true);
      wait(1);
      expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
      // The draft stays. Another keystroke is typing again, and leaving the field ends it.
      key("ras");
      expect(held).toHaveBeenLastCalledWith(BENTO, "typing", true);
      fireEvent.blur(field);
      expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
      expect((field as HTMLInputElement).value).toBe("ras");
    } finally {
      vi.useRealTimers();
    }
  });

  it("drops the owner's typing when the conversation closes", async () => {
    const { held, user } = await mount("away", { at: channelOf(BENTO) });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "rascunho");
    act(() => {
      window.location.hash = "/";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await screen.findByRole("region", { name: "Recentes" });
    expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
  });

  it("reacts to a message from the bot and to an answer the service accepted", async () => {
    const { service, played } = await mount("away", { wide: true });
    act(() => void service.post(channelOf(CORAL), { kind: "bot", botId: CORAL }, "Pronto."));
    await vi.waitFor(() => expect(played).toHaveBeenCalledWith(CORAL, "hasNews"));
    await approveIn(card());
    await vi.waitFor(() => expect(played).toHaveBeenCalledWith(BENTO, "approved"));
    expect(played.mock.calls.filter(([, reaction]) => reaction === "approved")).toHaveLength(1);
  });
});

describe("text a bot chooses", () => {
  it("shows a name with no control or invisible character, and keeps an emoji whole", () => {
    expect(displayName("\u202EBento\u200B")).toBe("Bento");
    expect(displayName("Ben\u2066to\u2069\n\u0007")).toBe("Ben to");
    expect(displayName("Pipa 👩\u200D💻")).toBe("Pipa 👩\u200D💻");
    expect(displayName("\u200B\u200E")).toBe("");
  });

  it("writes out in full every character the contract asks for", () => {
    const range = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => from + i);
    const asked = [...range(0x00, 0x1f), ...range(0x7f, 0x9f), 0x2028, 0x2029, 0x061c, 0x200e, 0x200f, ...range(0x202a, 0x202e), ...range(0x2066, 0x2069)];
    for (const point of asked) expect(inFull(`a${String.fromCodePoint(point)}b`)).toBe(`a\\u{${point.toString(16).toUpperCase()}}b`);
    expect(inFull("ação 👩\u200D💻 日本")).toBe("ação 👩\u200D💻 日本");
  });

  // Written from the characters' own names, not from the table the app uses.
  const BLANKS = [0x034f, 0x115f, 0x1160, 0x17b4, 0x180b, 0x2800, 0x3164, 0xfe0f, 0xffa0, 0x13441, 0x13442, 0x16fe4, 0x1d159, 0xe0100, 0xe01ef];

  it("lets no blank character into a name, a command, a path or a line of a request", () => {
    for (const point of BLANKS) {
      const blank = String.fromCodePoint(point);
      const written = `\\u{${point.toString(16).toUpperCase()}}`;
      expect(displayName(`Bento${blank}`), written).toBe("Bento");
      expect(inFull(`a${blank}b`)).toBe(`a${written}b`);
      expect(exactly(`rm${blank}-rf`)).toBe(`rm${written}-rf`);
    }
  });

  it("writes out in a command every character Unicode says a reader may not see", () => {
    let count = 0;
    for (let point = 0; point <= 0x10ffff; point++) {
      const c = String.fromCodePoint(point);
      if (!/[\p{Default_Ignorable_Code_Point}\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Zs}]/u.test(c) || c === " ") continue;
      count++;
      if (exactly(c) === c) expect.fail(`U+${point.toString(16)} shows raw`);
    }
    expect(count).toBeGreaterThan(4000);
  });

  it("keeps an emoji whole in prose, and writes out its joiners in a command", () => {
    for (const emoji of ["👩\u200D💻", "❤\uFE0F", "👩\u200D❤\uFE0F\u200D👨", "1\uFE0F\u20E3", "👍🏽", "🇧🇷"]) {
      expect(inFull(`oi ${emoji} oi`)).toBe(`oi ${emoji} oi`);
      expect(displayName(`Pipa ${emoji}`)).toBe(`Pipa ${emoji}`);
    }
    expect(inFull("a\u200Db 👩\u200D x\uFE0F")).toBe("a\\u{200D}b 👩\\u{200D} x\\u{FE0F}");
    expect(exactly("cat 👩\u200D💻.txt")).toBe("cat 👩\\u{200D}💻.txt");
    expect(inFull("a\u00A0b 日本\u3000語")).toBe("a\u00A0b 日本\u3000語");
    expect(exactly("a\u00A0b")).toBe("a\\u{A0}b");
  });

  it("names a bot whose name holds nothing visible, and isolates the rest", async () => {
    await mount("away", { at: channelOf(BENTO), seed: (s) => ({ ...s, bots: s.bots.map((b) => (b.botId === BENTO ? { ...b, name: "\u202E\u200B" } : b)) }) });
    const title = screen.getByRole("heading", { level: 1 });
    expect(title.textContent).toBe("Bot sem nome");
    expect(title.getAttribute("dir")).toBe("auto");
    expect(screen.getByText(t.request.asks(isolate("Bot sem nome")))).toBeTruthy();
  });

  it("shows what a bot does before its name, as the text it is, and the name alone without it", async () => {
    const doing = (job: string) => (s: MockSeed) => ({ ...s, bots: s.bots.map((b) => (b.botId === BENTO ? { ...b, job } : b)) });
    const { service } = await mount("away", { at: channelOf(BENTO), wide: true, seed: doing("<b>Convites</b>\u202E") });
    const log = screen.getByRole("log");
    await within(log).findByText(/Os 212 testes passaram/);
    const names = () => [...log.querySelectorAll(".message-head")].map((head) => head.firstElementChild?.textContent);
    expect(screen.getByRole("heading", { level: 1, name: /Bento/ }).textContent).toBe("<b>Convites</b> Bento");
    expect(new Set(names())).toEqual(new Set(["<b>Convites</b> Bento"]));
    expect(within(screen.getByRole("complementary", { name: "Sobre Bento" })).getByRole("heading", { level: 2 }).textContent).toBe("<b>Convites</b> Bento");
    // The owner takes it away: the messages already drawn say so too.
    act(() => {
      const bento = scenario("away").bots.find((b) => b.botId === BENTO);
      if (bento) service.emit({ type: "botChanged", bot: bento });
    });
    await vi.waitFor(() => expect(new Set(names())).toEqual(new Set(["Bento"])));
    cleanup();
    await mount("away", { at: channelOf(BENTO), seed: doing("\u200B") });
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Bento");
  });

  it("holds the most a request can carry", async () => {
    const files = Array.from({ length: 80 }, (_, i) => ({ path: FilePath(`${i}/${"p".repeat(4000)}`), added: 1, removed: 1 }));
    await mount("away", { wide: true, seed: (s) => ({ ...s, requests: [request("request-big", BENTO, Timestamp("2026-12-21T10:00:00Z"), { kind: "changeFiles", files })] }) });
    const detail = await screen.findByRole("group", { name: /, inteiro$/ });
    expect(within(detail).getAllByRole("listitem")).toHaveLength(80);
    for (const { path } of files) expect(detail.textContent).toContain(path);
  });
});

// The ids the scenarios name, so a scenario that loses one fails here and not in a capture.
it("the scenario of every request has one of each kind", () => {
  const kinds = new Map(scenario("requests").requests.map((r) => [r.requestId, r.detail.kind]));
  expect([PENDING, LABELS, FILES, APP, ACCESS, READ, NEW_KIND].map((id: BotRequestId) => kinds.get(id))).toEqual(["runCommand", "questions", "changeFiles", "appPermission", "appAccess", "readFiles", "$unknown"]);
  expect(scenario("requests").channels.map((c) => c.channelId)).toContain(TEAM);
});
