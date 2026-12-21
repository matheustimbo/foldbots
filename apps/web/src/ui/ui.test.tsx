import { CommandId, MessageId, decodeEventEnvelope, type EventEnvelope } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BENTO, CORAL, PENDING, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, OWNER } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { t } from "../i18n/index.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { STREAM_QUIET_MS, TYPING_QUIET_MS } from "./Conversation.tsx";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { displayName, isolate } from "./text.tsx";

afterEach(() => {
  cleanup();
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

async function mount(name: "away" | "ordinary", { wide = false, hash = "" } = {}) {
  setWidth(wide);
  window.location.hash = hash;
  const service = new MockService(scenario(name), { schedule: () => {} });
  let n = 0;
  const client = new FoldClient(service.transport, { newCommandId: () => CommandId(`command-${++n}`) });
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
  return { service, client, played, held };
}

describe("home counters", () => {
  it("counts what waits for the owner and the unread messages after time away", async () => {
    await mount("away");
    const waiting = screen.getByRole("region", { name: "Esperam você" });
    expect(within(waiting).getByText("1 pedido")).toBeTruthy();
    expect(within(waiting).getByText("1 pedido de aprovação")).toBeTruthy();
    expect(within(waiting).getByText("2 mensagens não lidas")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toContain("6 eventos, 1 falha");
    // Bento waits, so Recentes holds the other two, and counts every unread message of the space.
    const recent = screen.getByRole("region", { name: "Recentes" });
    expect(within(recent).getByText("4 não lidas")).toBeTruthy();
    expect(within(recent).getAllByRole("button").map((b) => b.textContent)).toEqual([
      expect.stringContaining("Pipa"),
      expect.stringContaining("Coral"),
    ]);
  });

  it("orders the recent bots by the seq of their last message, never by its time", async () => {
    const { service } = await mount("away");
    const recent = screen.getByRole("region", { name: "Recentes" });
    const names = () => within(recent).getAllByRole("button").map((b) => b.textContent);
    expect(names()).toEqual([expect.stringContaining("Pipa"), expect.stringContaining("Coral")]);
    act(() =>
      service.deliver(
        decodeEventEnvelope(
          JSON.stringify({
            seq: String(service.seq + 2n),
            at: "2026-01-01T00:00:00Z",
            event: { type: "messageAdded", messageId: "m-coral-late-clock", channelId: channelOf(CORAL), author: { kind: "bot", botId: CORAL }, text: "Mais recente", attachments: [], editedAt: null, reactions: {} },
          }),
        ),
      ),
    );
    await vi.waitFor(() => expect(names()).toEqual([expect.stringContaining("Coral"), expect.stringContaining("Pipa")]));
  });

  it("shows no request section and no away notice on an ordinary return", async () => {
    await mount("ordinary");
    expect(screen.queryByRole("region", { name: "Esperam você" })).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.getByText("2 não lidas")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Abrir conversa com Coral" }).textContent).not.toMatch(/\d/);
  });

  it("keeps counting a request the owner answered until the service drops it, and shows the answer on its way", async () => {
    const { client, service } = await mount("away");
    act(() => {
      client.answer(PENDING, "approve");
    });
    const waiting = screen.getByRole("region", { name: "Esperam você" });
    expect(within(waiting).getByText("1 pedido")).toBeTruthy();
    expect(await within(waiting).findByText(/^(Enviando sua resposta…|Você aprovou)$/)).toBeTruthy();
    await within(waiting).findByText("Você aprovou");
    // The service resolved it; the next state read says so, and only then does it leave.
    act(() => service.dropConnections());
    await vi.waitFor(() => expect(screen.queryByRole("region", { name: "Esperam você" })).toBeNull(), { timeout: 3000 });
  });
});

describe("request card", () => {
  it("opens the sheet on a phone, and answers once", async () => {
    const user = userEvent.setup();
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    const card = screen.getByRole("region", { name: "Posso enviar a correção de HEIC?" });
    expect(within(card).getByText(t.request.asks(isolate("Bento")))).toBeTruthy();

    await user.click(within(card).getByRole("button", { name: "Ver respostas" }));
    const sheet = screen.getByRole("dialog", { name: "Posso enviar a correção de HEIC?" });
    await user.click(within(sheet).getByRole("button", { name: "Aprovar" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    await vi.waitFor(() => expect(within(card).getByRole("status").textContent).toBe("Você aprovou"));
    expect(service.receivedCount(CommandId("command-1"))).toBe(1);
    expect(service.receivedCount(CommandId("command-2"))).toBe(0);
    // The sheet and its buttons are gone: focus lands on the card that says where the answer stands.
    expect(document.activeElement).toBe(card);
  });

  it("puts the whole request before the answers in the sheet, isolated in its own direction", async () => {
    const user = userEvent.setup();
    await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    await user.click(screen.getByRole("button", { name: "Ver respostas" }));
    const sheet = screen.getByRole("dialog");
    const summary = within(sheet).getByRole("heading", { level: 2 });
    const approve = within(sheet).getByRole("button", { name: "Aprovar" });
    expect(summary.getAttribute("dir")).toBe("auto");
    expect(summary.compareDocumentPosition(approve) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // The summary scrolls inside a region the keyboard reaches before the answers.
    expect(summary.parentElement?.tabIndex).toBe(0);
  });

  it("shows a refused answer, and offers to try again only when the service may take it later", async () => {
    const user = userEvent.setup();
    const { service } = await mount("away", { wide: true });
    service.refuseNext("busy");
    const card = screen.getByRole("region", { name: "Posso enviar a correção de HEIC?" });
    await user.click(within(card).getByRole("button", { name: "Aprovar" }));
    await within(card).findByText("Sua resposta não foi aceita. O serviço está ocupado agora.");
    await user.click(within(card).getByRole("button", { name: "Tentar de novo" }));
    await vi.waitFor(() => expect(within(card).getByRole("status").textContent).toBe("Você aprovou"));
  });

  it("closes the sheet with Escape and sends nothing", async () => {
    const user = userEvent.setup();
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    await user.click(screen.getByRole("button", { name: "Ver respostas" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(service.receivedCount(CommandId("command-1"))).toBe(0);
  });

  it("holds the answers in the balloon on a desktop, reachable by keyboard", async () => {
    const user = userEvent.setup();
    await mount("away", { wide: true });
    const card = screen.getByRole("region", { name: "Posso enviar a correção de HEIC?" });
    const deny = within(card).getByRole("button", { name: "Negar" });
    deny.focus();
    await user.keyboard("{Enter}");
    await vi.waitFor(() => expect(within(card).getByRole("status").textContent).toBe("Você negou"));
    expect(within(card).queryByRole("button", { name: "Aprovar" })).toBeNull();
  });
});

describe("conversation", () => {
  const message = (seq: bigint, when: string, id: string, author: unknown, text: string): EventEnvelope =>
    decodeEventEnvelope(
      JSON.stringify({
        seq: String(seq),
        at: when,
        event: { type: "messageAdded", messageId: id, channelId: channelOf(BENTO), author, text, attachments: [], editedAt: null, reactions: {} },
      }),
    );

  it("places a message by seq, after the request, though its time is earlier", async () => {
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    act(() => service.deliver(message(service.seq + 2n, "2026-01-01T00:00:00Z", "message-old-clock", { kind: "bot", botId: BENTO }, "Relógio atrasado")));
    const card = screen.getByRole("region", { name: "Posso enviar a correção de HEIC?" });
    const late = await screen.findByText("Relógio atrasado");
    expect(card.compareDocumentPosition(late) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("shows only the owner's own words as the owner's", async () => {
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    const log = screen.getByRole("log");
    act(() => {
      service.deliver(message(service.seq + 2n, "2026-12-21T10:00:00Z", "m-other-person", { kind: "person", personId: "person-someone" }, "De outra pessoa"));
      service.deliver(message(service.seq + 4n, "2026-12-21T10:00:01Z", "m-other-bot", { kind: "bot", botId: CORAL }, "Do Coral"));
      service.deliver(message(service.seq + 6n, "2026-12-21T10:00:02Z", "m-unknown", { kind: "robot", id: "x" }, "De um tipo novo"));
      service.deliver(message(service.seq + 8n, "2026-12-21T10:00:03Z", "m-owner", { kind: "person", personId: OWNER }, "Do dono"));
    });
    const bubble = (text: string) => within(log).getByText(text).closest(".message");
    await within(log).findByText("Do dono");
    expect(bubble("Do dono")?.classList.contains("message-owner")).toBe(true);
    for (const [text, author] of [["De outra pessoa", "Outra pessoa"], ["Do Coral", "Coral"], ["De um tipo novo", "Autor desconhecido"]] as const) {
      expect(bubble(text)?.classList.contains("message-owner"), text).toBe(false);
      expect(bubble(text)?.textContent).toContain(author);
    }
  });

  it("reads a streamed message out once, when it is finished, and marks the log busy until then", async () => {
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    const log = screen.getByRole("log");
    const live = document.querySelector("[aria-live=polite]");
    expect(log.getAttribute("aria-live")).toBe("off");
    let id = MessageId("");
    act(() => {
      const added = service.emit({ type: "messageAdded", messageId: MessageId("m-stream"), channelId: channelOf(BENTO), author: { kind: "bot", botId: BENTO }, text: "", attachments: [], editedAt: null, reactions: {} });
      if (added.event.type === "messageAdded") id = added.event.messageId;
    });
    for (const delta of ["Um ", "dois ", "três."]) {
      act(() => void service.emit({ type: "messageDelta", messageId: id, delta }));
      expect(log.getAttribute("aria-busy")).toBe("true");
      expect(live?.textContent).toBe("");
    }
    await vi.waitFor(() => expect(live?.textContent).toBe("Bento: Um dois três."), { timeout: STREAM_QUIET_MS + 1000 });
    expect(log.getAttribute("aria-busy")).toBe("false");
  });

  it("shows a refused message as not sent, and lets the owner drop it", async () => {
    const user = userEvent.setup();
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    service.refuseNext("invalid");
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "Texto recusado{Enter}");
    await screen.findByText("Não enviada. O serviço não aceitou o conteúdo.");
    expect(screen.queryByRole("button", { name: "Tentar de novo" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Descartar" }));
    expect(screen.queryByText("Texto recusado")).toBeNull();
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

  it("shows each bot's face only in its own row, with no strip of the bots at work", async () => {
    await mount("away");
    const faces = [...document.querySelectorAll(".home svg[data-state]")];
    expect(faces.length).toBeGreaterThan(0);
    for (const face of faces) expect(face.closest("li"), "a face outside its bot's row").not.toBeNull();
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("follows what the owner types to the bot", async () => {
    const user = userEvent.setup();
    const { played, held } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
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

  it("takes the owner's message when the service accepts it, and thanks when it thanks", async () => {
    const user = userEvent.setup();
    const { service, played } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    const field = screen.getByRole("textbox", { name: "Mensagem para Bento" });
    await user.type(field, "Valeu!{Enter}");
    await vi.waitFor(() => expect(service.appliedCount(CommandId("command-1"))).toBe(1));
    await vi.waitFor(() => expect(played).toHaveBeenLastCalledWith(BENTO, "thanked"));
    await user.type(field, "Pode seguir{Enter}");
    await vi.waitFor(() => expect(played).toHaveBeenLastCalledWith(BENTO, "received"));
    expect(played.mock.calls.filter(([, reaction]) => reaction === "received" || reaction === "thanked")).toHaveLength(2);
  });

  it("does not take a message the service refused", async () => {
    const user = userEvent.setup();
    const { service, played } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    service.refuseNext("notAllowed");
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "oi{Enter}");
    await screen.findByText(/^Não enviada\./);
    expect(played.mock.calls.filter(([, reaction]) => reaction === "received" || reaction === "thanked")).toEqual([]);
  });

  it("takes a message queued while offline only when the service accepts it", async () => {
    const user = userEvent.setup();
    const { service, played } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "oi{Enter}");
    await screen.findByText(t.conversation.sending);
    const taken = () => played.mock.calls.filter(([, reaction]) => reaction === "received" || reaction === "thanked");
    expect(taken()).toEqual([]);
    service.refuseConnections(false);
    await vi.waitFor(() => expect(taken()).toEqual([[BENTO, "received"]]), { timeout: 5000 });
    expect(service.appliedCount(CommandId("command-1"))).toBe(1);
  });

  it("drops the owner's typing after three seconds without a keystroke, and when the field loses focus", async () => {
    const { held } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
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
    const user = userEvent.setup();
    const { held } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "rascunho");
    act(() => {
      window.location.hash = "/";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await screen.findByRole("region", { name: "Recentes" });
    expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
  });

  it("reacts to a message from the bot and to an answer the service accepted", async () => {
    const { service, client, played } = await mount("away");
    act(() => void service.emit({ type: "messageAdded", messageId: MessageId("m-coral-news"), channelId: channelOf(CORAL), author: { kind: "bot", botId: CORAL }, text: "Pronto.", attachments: [], editedAt: null, reactions: {} }));
    await vi.waitFor(() => expect(played).toHaveBeenCalledWith(CORAL, "hasNews"));
    act(() => {
      client.answer(PENDING, "approve");
    });
    await vi.waitFor(() => expect(played).toHaveBeenCalledWith(BENTO, "approved"));
    expect(played.mock.calls.filter(([, reaction]) => reaction === "approved")).toHaveLength(1);
  });
});

describe("names a bot chooses", () => {
  it("shows a name with no control or invisible character, and keeps an emoji whole", () => {
    expect(displayName("\u202EBento\u200B")).toBe("Bento");
    expect(displayName("Ben\u2066to\u2069\n\u0007")).toBe("Ben to");
    expect(displayName("Pipa 👩\u200D💻")).toBe("Pipa 👩\u200D💻");
    expect(displayName("\u200B\u200E")).toBe("");
  });

  it("names a bot whose name holds nothing visible, and isolates the rest", async () => {
    const seed = scenario("away");
    setWidth(false);
    window.location.hash = `#/c/${channelOf(BENTO)}`;
    const service = new MockService(
      { ...seed, bots: seed.bots.map((b) => (b.botId === BENTO ? { ...b, name: "\u202E\u200B" } : b)) },
      { schedule: () => {} },
    );
    const client = new FoldClient(service.transport);
    client.start();
    render(
      <ClientContext value={client}>
        <App />
      </ClientContext>,
    );
    const title = await screen.findByRole("heading", { level: 1 });
    expect(title.textContent).toBe("Bot sem nome");
    expect(title.getAttribute("dir")).toBe("auto");
    expect(screen.getByText(t.request.asks(isolate("Bot sem nome")))).toBeTruthy();
    client.stop();
  });
});
