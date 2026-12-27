// "Aparência" as the owner uses it: the row that says the theme, the page that changes it at once, and what this
// browser remembers. What the theme does to the page itself is in theme.test.ts.
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { scenario } from "../../mock/scenario.ts";
import { MockService, type MockOptions } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { followDevice } from "../theme/theme.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";

const LOOK = "#/ajustes/aparencia";
const kept = new Map<string, string>();
const watching = new Set<() => void>();
const stops: (() => void)[] = [];
let light = false;
let width = 390;

beforeEach(() => {
  kept.clear();
  light = false;
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value) });
  vi.stubGlobal("matchMedia", (query: string) => {
    const least = /min-width: (\d+)px/.exec(query)?.[1];
    return {
      get matches() {
        return least === undefined ? query === "(prefers-color-scheme: light)" && light : width >= Number(least);
      },
      addEventListener: (_: string, notify: () => void) => void watching.add(notify),
      removeEventListener: (_: string, notify: () => void) => void watching.delete(notify),
    };
  });
});
const close = () => {
  cleanup();
  for (const stop of stops.splice(0)) stop();
};
afterEach(() => {
  close();
  window.history.replaceState(null, "", "/");
  delete document.documentElement.dataset.theme;
  vi.unstubAllGlobals();
});

async function open({ at = LOOK, px = 390, service }: { at?: string; px?: number; service?: MockOptions } = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const client = new FoldClient(new MockService(scenario("busy"), { schedule: () => {}, ...service }).transport);
  stops.push(followDevice(), () => client.stop());
  client.start();
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={botReactions()}>
        <App />
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  return userEvent.setup();
}

const turns = (to: "light" | "dark") =>
  act(() => {
    light = to === "light";
    for (const notify of [...watching]) notify();
  });
const theme = () => document.documentElement.dataset.theme;
const h1 = () => screen.getAllByRole("heading", { level: 1 }).map((h) => h.textContent);
/** The one of that group itself: the dark for the night is asked inside the group of the themes. */
const radio = (name: string | RegExp, group = "Tema") => {
  const themes = screen.getByRole("radiogroup", { name: group });
  const found = within(themes).getAllByRole<HTMLInputElement>("radio", { name }).find((r) => r.closest("[role=radiogroup]") === themes);
  if (found === undefined) throw new Error(`no ${String(name)} in ${group}`);
  return found;
};
const NIGHT = "Quando ele estiver escuro, usar";
const chosen = () => screen.getAllByRole<HTMLInputElement>("radio").filter((r) => r.checked).map((r) => r.closest("label")?.textContent);
const row = () => screen.getByRole("button", { name: /^Aparência/ });

describe("the appearance", () => {
  it("is a row of the settings that says the theme, and leads to its page and back to the row", async () => {
    const user = await open({ at: "#/ajustes" });
    expect(row().textContent).toBe("AparênciaSegue o aparelho");
    await user.click(row());
    expect(window.location.hash).toBe(LOOK);
    expect(h1()).toEqual(["Aparência"]);
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
    expect(screen.getByText("Vale só neste aparelho.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Voltar aos ajustes" }));
    await vi.waitFor(() => expect(h1()).toEqual(["Ajustes"]));
    expect(document.activeElement).toBe(row());
  });

  it.each([
    ["Escuro", "dark"],
    ["Azul", "blue"],
    ["Claro", "light"],
  ])("changes to %s at once, whatever the device is", async (name, is) => {
    const user = await open({ px: 720 });
    await user.click(radio(name));
    expect(theme()).toBe(is);
    expect(chosen()).toEqual([name]);
    expect(row().textContent).toBe(`Aparência${name}`);
    turns("light");
    expect(theme()).toBe(is);
    turns("dark");
    expect(theme()).toBe(is);
  });

  it("follows the device with the page open, in the dark that the owner chose", async () => {
    const user = await open();
    expect(chosen()).toEqual(["Seguir o aparelhoFica claro ou escuro junto com ele.", "Escuro"]);
    await user.click(radio("Azul", NIGHT));
    expect(theme()).toBe("blue");
    turns("light");
    expect(theme()).toBe("light");
    expect(radio("Azul", NIGHT).checked).toBe(true);
    turns("dark");
    expect(theme()).toBe("blue");
  });

  it("asks which dark only while it follows the device, and comes back to the one last used", async () => {
    const user = await open();
    await user.click(radio("Azul"));
    expect(screen.queryByRole("radiogroup", { name: NIGHT })).toBeNull();
    await user.click(radio(/^Seguir o aparelho/));
    expect(radio("Azul", NIGHT).checked).toBe(true);
    expect(theme()).toBe("blue");
  });

  it("is as it was after the page loads again", async () => {
    const user = await open();
    await user.click(radio("Claro"));
    close();
    delete document.documentElement.dataset.theme;
    await open();
    expect([theme(), chosen()]).toEqual(["light", ["Claro"]]);
  });

  it("shows here what was chosen in another tab", async () => {
    await open();
    act(() => {
      kept.set("foldbots.theme", "blue");
      window.dispatchEvent(new StorageEvent("storage", { key: "foldbots.theme" }));
    });
    expect([theme(), chosen()]).toEqual(["blue", ["Azul"]]);
  });

  it("holds for the visit when the browser keeps nothing", async () => {
    vi.stubGlobal("localStorage", {
      getItem: () => null,
      setItem: () => {
        throw new DOMException("full", "QuotaExceededError");
      },
    });
    const user = await open();
    await user.click(radio("Claro"));
    expect([theme(), chosen()]).toEqual(["light", ["Claro"]]);
  });

  it("is there with a service that says nothing of devices", async () => {
    await open({ service: { version: 3 } });
    expect(h1()).toEqual(["Aparência"]);
  });

  it("stands beside the settings with more room, and Escape leaves both", async () => {
    const user = await open({ at: "#/ajustes", px: 1440 });
    await user.click(row());
    expect(h1()).toEqual(["Ajustes", "Aparência"]);
    expect(row().getAttribute("aria-current")).toBe("true");
    expect(screen.getByRole("button", { name: /^Aparelhos/ }).getAttribute("aria-current")).toBeNull();
    expect(screen.queryByRole("button", { name: "Voltar aos ajustes" })).toBeNull();
    await user.keyboard("{Escape}");
    expect(window.location.hash).toBe("#/");
  });

  it("returns to the conversation when opened from Profile, and to home when opened from Ações", async () => {
    const user = await open({ at: "#/c/channel-bot-bento", px: 390 });
    await user.click(screen.getByRole("button", { name: /^Sobre / }));
    await user.click(screen.getByRole("button", { name: /^Aparência/ }));
    expect(window.location.hash).toBe(LOOK);
    await user.click(screen.getByRole("button", { name: "Voltar" }));
    await vi.waitFor(() => expect(window.location.hash).toBe("#/c/channel-bot-bento"));

    close();
    const userHome = await open({ at: "#/", px: 390 });
    await userHome.click(screen.getByRole("button", { name: "Ações" }));
    await userHome.click(screen.getByRole("button", { name: "Aparência" }));
    expect(window.location.hash).toBe(LOOK);
    await userHome.click(screen.getByRole("button", { name: "Voltar ao início" }));
    await vi.waitFor(() => expect(window.location.hash).toBe("#/"));
  });
});
