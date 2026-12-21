import { CommandId } from "@foldbots/client-contract";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BENTO, PENDING, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";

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

  it("shows no request section and no away notice on an ordinary return", async () => {
    await mount("ordinary");
    expect(screen.queryByRole("region", { name: "Esperam você" })).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.getByText("2 não lidas")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Abrir conversa com Coral" }).textContent).not.toMatch(/\d/);
  });

  it("drops the request from the counters as soon as the owner answers it", async () => {
    const { client } = await mount("away");
    act(() => {
      client.answer(PENDING, "approve");
    });
    expect(screen.queryByRole("region", { name: "Esperam você" })).toBeNull();
  });
});

describe("request card", () => {
  it("opens the sheet on a phone, and answers once", async () => {
    const user = userEvent.setup();
    const { service } = await mount("away", { hash: `#/c/${channelOf(BENTO)}` });
    const card = screen.getByRole("region", { name: "Posso enviar a correção de HEIC?" });
    expect(within(card).getByText("Bento pede sua resposta")).toBeTruthy();

    await user.click(within(card).getByRole("button", { name: "Ver respostas" }));
    const sheet = screen.getByRole("dialog", { name: "Posso enviar a correção de HEIC?" });
    await user.click(within(sheet).getByRole("button", { name: "Aprovar" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    await vi.waitFor(() => expect(within(card).getByRole("status").textContent).toBe("Você aprovou"));
    expect(service.receivedCount(CommandId("command-1"))).toBe(1);
    expect(service.receivedCount(CommandId("command-2"))).toBe(0);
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
