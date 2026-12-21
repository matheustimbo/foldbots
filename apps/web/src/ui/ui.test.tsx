import { CommandId, MessageId, decodeEventEnvelope, type EventEnvelope } from "@foldbots/client-contract";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BENTO, CORAL, PENDING, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService, OWNER } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { t } from "../i18n/index.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { STREAM_QUIET_MS } from "./Conversation.tsx";
import { displayName, isolate } from "./text.tsx";

afterEach(() => {
  cleanup();
  window.location.hash = "";
});

function setWidth(wide: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: wide,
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
  render(
    <ClientContext value={client}>
      <App />
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  return { service, client };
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
