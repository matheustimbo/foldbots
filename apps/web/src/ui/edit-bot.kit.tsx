// What the tests about editing a bot share: the app open on the busy space, and what the owner sees and does there.
import type { Bot } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, vi } from "vitest";
import type { Clock } from "../../mock/clock.ts";
import { devicesOf } from "../../mock/devices.ts";
import { IRIS, channelOf, scenario } from "../../mock/scenario.ts";
import { BOT_ABILITIES, MockService, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { GuardContext } from "./lock.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { ARM_MS } from "./second-press.ts";

const clients: FoldClient[] = [];
let width = 390;

beforeEach(() => {
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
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

export const BUSY = scenario("busy");
/** The busy space with one bot as `over` has it. */
export const having = (botId: Bot["botId"], over: Partial<Bot>): Partial<MockSeed> => ({ bots: BUSY.bots.map((b) => (b.botId === botId ? { ...b, ...over } : b)) });
export const FREE = having(IRIS, { activity: "idle" });
export const page = (botId: string) => `#/bot/${botId}`;
export const talk = (botId: Bot["botId"]) => `#/c/${channelOf(botId)}`;

interface Opened {
  seed?: Partial<MockSeed>;
  at?: string;
  px?: number;
  service?: MockOptions;
  /** How long a button has to be on screen before a press counts, in ms. */
  guard?: number;
  /** The client's own clock. Null: the real one. */
  clock?: Clock | null;
}

export async function open({ seed = FREE, at = "#/", px = 390, service: served, guard = 0, clock = null }: Opened = {}) {
  width = px;
  window.history.replaceState(null, "", at);
  const service = new MockService({ ...BUSY, devices: devicesOf("four", "cel"), ...seed }, { schedule: () => {}, abilities: BOT_ABILITIES, ...served });
  const client = new FoldClient(service.transport, { random: () => 0.5, ...(clock === null ? {} : { setTimer: clock.setTimer, now: clock.now }) });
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
  await settled();
  return { service, client, user: userEvent.setup() };
}

/** The text without the marks that keep each name's direction to itself. */
export const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2068\u2069]/g, "").replaceAll("\u00a0", " ").replace(/\s+/g, " ").trim();
export const button = (name: string | RegExp) => screen.getByRole("button", { name });
export const noButton = (name: string | RegExp) => expect(screen.queryByRole("button", { name })).toBeNull();
export const field = (name: string | RegExp) => screen.getByRole<HTMLInputElement>("textbox", { name });
export const sees = (text: string) => vi.waitFor(() => expect(plain(document.body.textContent)).toContain(text));
export const sees_not = (text: string) => expect(plain(document.body.textContent)).not.toContain(text);
export const toast = (text: string) => vi.waitFor(() => expect(plain(document.querySelector(".toast")?.textContent)).toBe(text));
export const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
export const passes = (clock: Clock, ms: number) => act(() => clock.advance(ms));
export const armed = () => act(() => new Promise((resolve) => setTimeout(resolve, ARM_MS + 60)));
export const row = (botId: Bot["botId"]) => {
  const found = document.querySelector<HTMLElement>(`.home [data-channel="${channelOf(botId)}"]`);
  if (found === null) throw new Error(`no row of ${botId}`);
  return found;
};
export const menuRows = () => within(screen.getByRole("dialog")).getAllByRole("button").map((b) => plain(b.textContent));
/** The name stands between two marks that keep its direction to itself. */
export const REMOVE = /^Remover .?Íris/;
export const RENAME = "Texto novo";
export const rename = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.clear(field(/^Função/));
  await user.type(field(/^Função/), RENAME);
};

/** The page is loaded again on the same service. */
export async function reopen(service: MockService): Promise<FoldClient> {
  const client = new FoldClient(service.transport, { random: () => 0.5 });
  clients.push(client);
  client.start();
  render(
    <ClientContext value={client}>
      <BotReactionsContext value={botReactions()}>
        <GuardContext value={0}>
          <App />
        </GuardContext>
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  await settled();
  return client;
}
