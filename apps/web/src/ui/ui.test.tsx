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
  RoutineId,
  Timestamp,
  decodeCommandRejection,
  decodeRequestAnswer,
  type BotActivity,
  type BotId,
  type BotRequest,
  type CommandRejection,
  type FailureReason,
  type Message,
  type Recommendation,
  type Resolution,
} from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ACCESS, APP, BENTO, CORAL, FILES, IRIS, JADE, LABELS, MUSGO, NEW_KIND, PENDING, PIPA, PLURAL, READ, RELEASE, ROUNDS, SECOND, TEAM, TOME, VEGA, channelOf, request, scenario, type ScenarioName } from "../../mock/scenario.ts";
import { MockService, OWNER, PAGE, THIS_CLIENT, type MockOptions, type MockSeed } from "../../mock/service.ts";
import { ANSWER_GUARD_MS, FoldClient } from "../core/client.ts";
import { ENDED_HELD, TEXT_MAX } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { App } from "./App.tsx";
import { ClientContext } from "./client-context.ts";
import { ANNOUNCE_QUIET_MS, TYPING_QUIET_MS } from "./Conversation.tsx";
import { BotReactionsContext, botReactions } from "./reactions.ts";
import { GuardContext } from "./lock.ts";
import { displayName, exactly, inFull, isolate } from "./text.tsx";

const clients: FoldClient[] = [];
afterEach(async () => {
  // A test that ran out of its time may be moving its clock: React draws no other page until that step is over.
  clock = null;
  await step;
  cleanup();
  for (const client of clients.splice(0)) client.stop();
  window.location.hash = "";
  // What one test pressed, and the clock it moved, do not go on into the next.
  if (vi.isFakeTimers()) vi.runOnlyPendingTimers();
  fireEvent.blur(window);
  for (const pointerId of [0, 1, 2, 3]) window.dispatchEvent(new PointerEvent("pointercancel", { pointerId }));
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

/** The most that a clock moved by hand moves at once, in ms: as often as the client publishes what is new. */
const STEP_MS = 50;
/** The clock that the test which runs now moves by hand. */
let clock: object | null = null;
/** The move of it that is being made, or the last one. */
let step: Promise<void> = Promise.resolve();
/**
 * Called before `mount`, for what is about time: the clock moves only when the test says so, and the frames with it, so
 * no machine is too slow for it. Returns what moves it.
 */
const byHand = () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame", "performance"] });
  vi.stubGlobal("jest", { advanceTimersByTime: (ms: number) => void vi.advanceTimersByTime(ms) }); // Testing Library waits on a fake clock only when it finds this
  vi.spyOn(Event.prototype, "timeStamp", "get").mockImplementation(() => performance.now());
  const mine = (clock = {});
  // In steps, and the page draws after each: what it then starts to wait for counts from there. A test that ran out of
  // its time runs on beside the next one, whose clock and page are not its own.
  return async (ms: number) => {
    for (let left = ms; left > 0; left -= STEP_MS) {
      if (clock !== mine) throw new Error("this test is over");
      step = act(async () => { await vi.advanceTimersByTimeAsync(Math.min(left, STEP_MS)); });
      await step;
    }
  };
};

/** The window's width, which a media query reads and `resize` changes. */
let width = 390;
const queries = new Set<() => void>();

function setWidth(to: number) {
  width = to;
  queries.clear();
  vi.stubGlobal("matchMedia", (query: string) => {
    const least = /min-width: (\d+)px/.exec(query)?.[1];
    return {
      get matches() {
        return least !== undefined && width >= Number(least);
      },
      media: query,
      addEventListener: (_: string, notify: () => void) => queries.add(notify),
      removeEventListener: (_: string, notify: () => void) => queries.delete(notify),
    };
  });
}

const resize = (to: number) =>
  act(() => {
    width = to;
    for (const notify of [...queries]) notify();
  });

interface MountOptions {
  /** A desktop with room for the list, the conversation and the third column. */
  wide?: boolean;
  /** Another width of the window, in px. */
  px?: number;
  /** The conversation open on arrival. */
  at?: ChannelId;
  seed?: (seed: MockSeed) => MockSeed;
  before?: (service: MockService) => void;
  /** How much faster the client's own waits run. */
  speed?: number;
  version?: MockOptions["version"];
  /** How long the letters must stand still before their buttons work, in ms. */
  steady?: number;
}

async function mount(name: ScenarioName, { wide = false, px = wide ? 1440 : 390, at, seed = (s) => s, before, speed = 1, version = 3, steady = 0 }: MountOptions = {}) {
  setWidth(px);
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
        <GuardContext value={steady}>
          <App />
        </GuardContext>
      </BotReactionsContext>
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  return { service, client, played, held, user: userEvent.setup(vi.isFakeTimers() ? { advanceTimers: (ms) => void vi.advanceTimersByTime(ms) } : {}) };
}

const group = (name: string) => screen.getByRole("region", { name });
const waitingSection = () => group("Precisam de você");
const rowsIn = (name: string) => within(group(name)).getAllByRole("listitem").map((row) => row.textContent);
const row = (name: RegExp) => {
  const buttons = within(document.querySelector<HTMLElement>(".home") ?? document.body)
    .getAllByRole("button", { name })
    .filter((el) => !el.classList.contains("pin"));
  if (buttons.length !== 1 || buttons[0] === undefined) throw new Error(`expected 1 non-pin button matching ${String(name)}, got ${buttons.length}`);
  return buttons[0];
};
const letter = (title: RegExp | string = /Posso rodar este comando\?/) => screen.getByRole("region", { name: title });
/** Waits until everything there was on screen, so an approval is offered: a frame after it is drawn. */
const offered = async (within_: HTMLElement) => {
  await vi.waitFor(() => {
    expect(within_.querySelector(".answer-approves")).not.toBeNull();
    expect(within_.querySelector(".answer-approves:disabled")).toBeNull();
  });
};
/** The button that opens a request that arrived with the conversation open, once it is there. */
const arrivedClosed = async (question: string) => {
  const closed = await vi.waitFor(() => {
    const found = [...document.querySelectorAll<HTMLElement>(".letter-closed")].find((el) => el.textContent.includes(question));
    if (found === undefined) throw new Error(`no closed letter asks ${question}`);
    return found;
  }, { timeout: 4000 }); // how soon it is drawn is the machine's to say
  return within(closed).getByRole("button", { expanded: false });
};
/** Clicks an approval as soon as it is offered. */
const approveIn = async (where: HTMLElement) => {
  const button = await within(where).findByRole("button", { name: "Aprovar" });
  await offered(where);
  fireEvent.click(button);
};
/** Every frame of the service goes through `hear`, which passes it on, changed or later. */
const between = (service: MockService, hear: (text: string, pass: (text: string) => void) => void) => {
  const connect = service.transport.connect.bind(service.transport);
  service.transport.connect = (handlers, signal) =>
    connect(
      {
        ...handlers,
        frame: (text) => {
          hear(text, (passed) => {
            handlers.frame(passed);
          });
        },
      },
      signal,
    );
};
/** What cannot be taken back: the first press only asks. */
const confirm = async (user: ReturnType<typeof userEvent.setup>, button: HTMLElement) => {
  await user.click(button);
  await vi.waitFor(() => expect(button.dataset.asking).toBe("ready"), { timeout: ANSWER_GUARD_MS * 2 });
  await user.click(button);
};
/** The line of a request that ended, once it is there. */
const endedLetter = async (head = "Respondido", timeout = 4000) => {
  const line = (await within(screen.getByRole("log")).findByText(head, { selector: ".request-ended *" }, { timeout })).closest<HTMLElement>(".request-ended");
  if (line === null) throw new Error("no line of an ended request");
  return line;
};
/** The owner's balloon that follows a letter, or null. */
const answerUnder = (line: HTMLElement) => (line.nextElementSibling?.classList.contains("message-owner") ? line.nextElementSibling.textContent : null);

describe("home", () => {
  it("counts what waits for the owner and the unread messages after time away", async () => {
    await mount("away");
    // Bento asks, and Pipa stopped.
    expect(within(waitingSection()).getByRole("button", { name: /^Precisam de você/ }).textContent).toBe("Precisam de você2");
    expect(rowsIn("Precisam de você")).toEqual([expect.stringMatching(/^Bento.*Posso enviar a correção de HEIC\?.*Pergunta/), expect.stringMatching(/^Pipa.*Parou.*Dois testes falharam no Android\./)]);
    expect(within(waitingSection()).getByText("2 mensagens não lidas")).toBeTruthy();
    expect(screen.getByText("4 mensagens, 1 pedido, 1 falha").closest("[role=status]")).not.toBeNull();
  });

  it("starts with all groups open, and closing one keeps its place and says who is inside", async () => {
    const { user } = await mount("busy");
    const head = (name: string) => within(group(name)).getByRole("button", { name: new RegExp(`^${name}`) });
    expect(["Precisam de você", "Trabalhando", "Conversas"].map((name) => head(name).getAttribute("aria-expanded"))).toEqual(["true", "true", "true"]);
    expect(rowsIn("Trabalhando")).toHaveLength(4);
    const order = () => [...document.querySelectorAll(".group-name")].map((name) => name.textContent);
    const before = order();
    await user.click(head("Trabalhando"));
    expect(head("Trabalhando").textContent).toBe(`Trabalhando4${isolate("Alertas")} e mais 3`);
    expect(within(group("Trabalhando")).queryAllByRole("listitem")).toEqual([]);
    await user.click(head("Trabalhando"));
    expect(rowsIn("Trabalhando")).toHaveLength(4);
    await user.click(head("Precisam de você"));
    // Closed, it keeps its place and says who is inside.
    expect(order()).toEqual(before);
    expect(within(waitingSection()).queryAllByRole("listitem")).toEqual([]);
    expect(head("Precisam de você").textContent).toBe(`Precisam de você4${isolate("Compilação")} e mais 3`);
    await user.click(head("Conversas"));
    expect(head("Conversas").textContent).toBe("Conversas81 terminou, 3 novas");
  });

  it("says on the closed line of who works how much there is to read", async () => {
    const { service, user } = await mount("busy");
    await user.click(within(group("Trabalhando")).getByRole("button", { name: /^Trabalhando/ }));
    act(() => void service.post(channelOf(IRIS), { kind: "bot", botId: IRIS }, "Achei a origem"));
    await vi.waitFor(() => expect(within(group("Trabalhando")).getByRole("button", { name: /^Trabalhando/ }).textContent).toMatch(/e mais 3, 1 nova$/));
  });

  it("puts first the conversation whose newest message arrived last, whatever its time says", async () => {
    const { service } = await mount("away", { seed: (s) => ({ ...s, bots: s.bots.map((b) => (b.botId === BENTO ? b : { ...b, activity: "idle" })) }) });
    expect(rowsIn("Conversas")).toEqual([expect.stringContaining("Pipa"), expect.stringContaining("Coral")]);
    act(() => void service.post(channelOf(CORAL), { kind: "bot", botId: CORAL }, "Mais recente", { sentAt: Timestamp("2026-01-01T00:00:00Z") }));
    await vi.waitFor(() => expect(rowsIn("Conversas")).toEqual([expect.stringContaining("Mais recente"), expect.stringContaining("Pipa")]));
    expect(within(group("Conversas")).getByText("2 mensagens não lidas")).toBeTruthy();
  });

  it("shows no one waiting and no away notice on an ordinary return", async () => {
    await mount("ordinary");
    expect(screen.queryByRole("region", { name: "Precisam de você" })).toBeNull();
    expect(screen.getByText("Ninguém precisa de você agora.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Dispensar o aviso" })).toBeNull();
    expect(screen.getAllByText("1 mensagem não lida")).toHaveLength(2);
    expect(row(/^Coral/).textContent).not.toContain("não lida");
  });

  it("only points at a request: the owner reads it and answers in the conversation", async () => {
    const { service, user } = await mount("away");
    expect(service.received("readRequest")).toEqual([]);
    expect(screen.queryByRole("button", { name: "Aprovar" })).toBeNull();
    await user.click(row(/^Bento/));
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1, name: "Bento" }));
    // Back in the list, the focus is on the row the owner left from.
    await user.click(screen.getByRole("button", { name: "Voltar ao início" }));
    await vi.waitFor(() => expect(document.activeElement).toBe(row(/^Bento/)));
    await user.keyboard("{Enter}");
    await approveIn(letter());
    await endedLetter();
    expect(service.received("answerBotRequest")).toHaveLength(1);
    // Answered, the bot moves to working (open by default): focus returns to Bento's row.
    await user.click(screen.getByRole("button", { name: "Voltar ao início" }));
    await vi.waitFor(() => expect(document.activeElement).toBe(row(/^Bento/)));
  });

  it("finds a bot by what it does or by its name, and a channel, in a closed group too, and clears with X or Escape", async () => {
    const { user } = await mount("busy");
    await user.click(within(group("Trabalhando")).getByRole("button", { name: /^Trabalhando/ }));
    const field = screen.getByRole("searchbox", { name: "Buscar bot ou canal" });
    expect(screen.queryByRole("button", { name: "Fechar a busca" })).toBeNull();
    const found = () => [...document.querySelectorAll(".row-name")].map((name) => name.textContent);
    await user.type(field, "ALERT");
    expect(found()).toEqual(["Alertas Íris"]);
    // Touch clear button clears query and keeps focus in the search field.
    await user.click(screen.getByRole("button", { name: "Fechar a busca" }));
    expect(field).toHaveProperty("value", "");
    expect(screen.queryByRole("button", { name: "Fechar a busca" })).toBeNull();
    await user.type(field, "sol");
    expect(found()).toEqual(["Notas da versão Sol"]);
    await user.clear(field);
    await user.type(field, "#site");
    expect(found()).toEqual(["#site"]);
    await user.clear(field);
    await user.type(field, "zebra");
    expect(screen.getByText(`Nenhum bot ou canal com “${isolate("zebra")}”.`)).toBeTruthy();
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1, name: "Lume" })));
    expect(found().length).toBeGreaterThan(5);
  });

  it("goes from row to row with the arrows, and opens with Enter", async () => {
    const { user } = await mount("busy");
    within(waitingSection()).getByRole("button", { name: /^Precisam de você/ }).focus();
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(row(/^Compilação/));
    await user.keyboard("{ArrowDown}{ArrowDown}{ArrowUp}{Enter}");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Medições Vega");
  });

  it("says which places this version does not have yet", async () => {
    const { user } = await mount("ordinary");
    await user.click(screen.getByRole("button", { name: "Lugares" }));
    const places = within(screen.getByRole("navigation", { name: "Lugares" }));
    expect(places.getByRole("button", { name: "Bots" }).getAttribute("aria-current")).toBe("page");
    for (const place of ["Tarefas", "Rotinas", "Biblioteca"]) {
      const button = screen.getByRole("button", { name: place });
      expect(button.getAttribute("aria-disabled")).toBe("true");
      await user.click(button);
      expect(screen.getByText(`${place}: ainda não existe nesta versão.`).getAttribute("role")).toBe("status");
      await user.click(screen.getByRole("button", { name: "Lugares" }));
    }
    await user.click(screen.getByRole("button", { name: "Fechar" }));
    const plus = screen.getByRole("button", { name: "Novo pedido" });
    expect(plus.getAttribute("aria-disabled")).toBe("true");
    await user.click(plus);
    expect(screen.getByText("Novo pedido: ainda não existe nesta versão.").getAttribute("role")).toBe("status");
  });

  it("dismisses the away notice, and leaves the focus on the page's title", async () => {
    const { service, user } = await mount("away");
    await confirm(user, screen.getByRole("button", { name: "Dispensar o aviso" }));
    await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Dispensar o aviso" })).toBeNull());
    expect(service.received("dismissAway")).toHaveLength(1);
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
  });

  it("counts away events of kinds it does not know as others, never as one it knows", async () => {
    await mount("away", {
      seed: (s) => ({ ...s, away: s.away && { ...s.away, counts: [{ kind: "failures", count: 2 }, { kind: { raw: "deploys" }, count: 3 }, { kind: { raw: "reviews" }, count: 1 }] } }),
    });
    expect(screen.getByText("2 falhas, 4 outros eventos")).toBeTruthy();
  });

  it("lists a channel with several bots by its own name, and opens it", async () => {
    const { user } = await mount("requests");
    await user.click(row(/^#Versão 2\.4/));
    act(() => void window.dispatchEvent(new HashChangeEvent("hashchange")));
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("#Versão 2.4");
    expect(screen.getByText("Você e mais 2 bots")).toBeTruthy();
    const log = within(screen.getByRole("log"));
    expect((await log.findByText("Vou combinar com a Pipa.")).closest(".message")?.textContent).toContain("Bento");
    expect(log.getByText(/entram depois do envio/).closest(".message")?.textContent).toContain("Pipa");
  });

  it("keeps counting a request the owner answered until the service says it ended", async () => {
    const { service } = await mount("away", { wide: true, at: channelOf(BENTO) });
    service.loseNextReply();
    await approveIn(letter());
    expect(row(/^Precisam de você/).textContent).toBe("Precisam de você2");
    expect(row(/^Bento/).textContent).toContain("Enviando sua resposta…");
    await vi.waitFor(() => expect(row(/^Precisam de você/).textContent).toBe("Precisam de você1"), { timeout: 3000 });
  });
});

describe("the open conversation in the list beside it", () => {
  const head = (name: string) => within(group(name)).getByRole("button", { name: new RegExp(`^${name}`) });
  const shown = (name: string) => [...group(name).querySelectorAll(".row-name")].map((found) => found.textContent);
  const become = (service: MockService, client: FoldClient, botId: BotId, activity: BotActivity) => {
    const bot = client.getState().bots.find((b) => b.botId === botId);
    if (bot === undefined) throw new Error(`no bot ${botId}`);
    act(() => void service.emit({ type: "botChanged", bot: { ...bot, activity } }));
  };

  it("stands alone under the head of its closed group, which still says that it is closed and who is inside", async () => {
    const { user } = await mount("busy", { wide: true, at: channelOf(IRIS) });
    await user.click(head("Trabalhando"));
    expect(shown("Trabalhando")).toEqual(["Alertas Íris"]);
    expect(row(/^Alertas/).getAttribute("aria-current")).toBe("true");
    expect(head("Trabalhando").getAttribute("aria-expanded")).toBe("false");
    expect(head("Trabalhando").textContent).toBe(`Trabalhando4${isolate("Alertas")} e mais 3`);
    await user.click(head("Trabalhando"));
    expect(head("Trabalhando").getAttribute("aria-expanded")).toBe("true");
    expect(shown("Trabalhando")).toHaveLength(4);
    await user.click(head("Trabalhando"));
    expect(shown("Trabalhando")).toEqual(["Alertas Íris"]);
  });

  it("goes with its row to a closed group and back, and so does the focus that was on it", async () => {
    const { service, client, user } = await mount("ordinary", { wide: true, at: channelOf(CORAL) });
    await user.click(screen.getByRole("textbox", { name: "Mensagem para Coral" }));
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(row(/^Coral/));
    become(service, client, CORAL, "working");
    await vi.waitFor(() => expect(shown("Trabalhando")).toEqual(["Coral"]));
    await user.click(head("Trabalhando"));
    expect(head("Trabalhando").getAttribute("aria-expanded")).toBe("false");
    expect(shown("Conversas")).not.toContain("Coral");
    act(() => row(/^Coral/).focus());
    expect(document.activeElement).toBe(row(/^Coral/));
    become(service, client, CORAL, "idle");
    await vi.waitFor(() => expect(shown("Conversas")).toContain("Coral"));
    expect(document.activeElement).toBe(row(/^Coral/));
  });

  it("leaves the focus in the field when its row changes group", async () => {
    const { service, client, user } = await mount("ordinary", { wide: true, at: channelOf(CORAL) });
    const field = screen.getByRole("textbox", { name: "Mensagem para Coral" });
    await user.click(field);
    become(service, client, CORAL, "working");
    await vi.waitFor(() => expect(shown("Trabalhando")).toEqual(["Coral"]));
    expect(document.activeElement).toBe(field);
  });

  /** Coral's conversation, with the focus on its row. */
  const onItsRow = async () => {
    const mounted = await mount("ordinary", { wide: true, at: channelOf(CORAL) });
    act(() => row(/^Coral/).focus());
    const works = async (botId: BotId, name: string) => {
      become(mounted.service, mounted.client, botId, "working");
      await vi.waitFor(() => expect(shown("Trabalhando")).toContain(name));
    };
    return { ...mounted, works };
  };

  it("keeps the focus on its row when the row changes group while the owner is in another window", async () => {
    const { works } = await onItsRow();
    // A window that loses the focus tells the row, which is still the page's active element.
    fireEvent.blur(row(/^Coral/));
    await works(CORAL, "Coral");
    expect(document.activeElement).toBe(row(/^Coral/));
  });

  it("does not take the focus back to its row after the owner left it for nothing", async () => {
    const { works } = await onItsRow();
    act(() => row(/^Coral/).blur());
    await works(CORAL, "Coral");
    expect(document.activeElement).toBe(document.body);
  });

  it("never takes the focus from where it is, also when the list did not hear it leave", async () => {
    const { works, user } = await onItsRow();
    const unheard = (e: Event) => e.stopImmediatePropagation();
    window.addEventListener("focusout", unheard, true);
    try {
      await user.click(screen.getByRole("textbox", { name: "Mensagem para Coral" }));
    } finally {
      window.removeEventListener("focusout", unheard, true);
    }
    await works(CORAL, "Coral");
    expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Mensagem para Coral" }));
  });

  it("does not get the focus that was on the row of another conversation", async () => {
    const { works } = await onItsRow();
    act(() => row(/^Pipa/).focus());
    await works(PIPA, "Pipa");
    expect(shown("Trabalhando")).toEqual(["Pipa"]);
    expect(document.activeElement).not.toBe(row(/^Coral/));
  });

  it("closes with the focus on its row, or on the page's title when the row goes with it", async () => {
    const { works, user } = await onItsRow();
    await user.keyboard("{Escape}");
    await screen.findByRole("region", { name: "Nenhuma conversa aberta" });
    expect(document.activeElement).toBe(row(/^Coral/));
    await user.keyboard("{Enter}");
    await works(CORAL, "Coral");
    await user.click(head("Trabalhando"));
    act(() => row(/^Coral/).focus());
    await user.keyboard("{Escape}");
    await screen.findByRole("region", { name: "Nenhuma conversa aberta" });
    expect(shown("Trabalhando")).toEqual([]);
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1, name: "Lume" }));
  });

  it("is reached with the arrows under the head of its closed group", async () => {
    const { user } = await mount("busy", { wide: true, at: channelOf(IRIS) });
    await user.click(head("Trabalhando"));
    act(() => head("Trabalhando").focus());
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(row(/^Alertas/));
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(head("Conversas"));
  });

  it.each([
    ["Precisam de você", BENTO, "Compilação Bento"],
    ["Conversas", CORAL, "Triagem Coral"],
  ])("stands alone under %s too, once the owner closes it", async (name, botId, itsRow) => {
    const { user } = await mount("busy", { wide: true, at: channelOf(botId) });
    await user.click(head(name));
    expect(head(name).getAttribute("aria-expanded")).toBe("false");
    expect(shown(name)).toEqual([itsRow]);
  });

  it("shows no row of a closed group when it is in another one, or when nothing is open", async () => {
    const { user } = await mount("busy", { wide: true, at: channelOf(CORAL) });
    await user.click(head("Trabalhando"));
    expect(shown("Trabalhando")).toEqual([]);
    await user.click(row(/^Triagem/));
    await user.keyboard("{Escape}{Escape}");
    await screen.findByRole("region", { name: "Nenhuma conversa aberta" });
    await user.click(head("Conversas"));
    expect(shown("Conversas")).toEqual([]);
    expect(shown("Trabalhando")).toEqual([]);
  });

  it("is hidden by a search that it does not match", async () => {
    const { user } = await mount("busy", { wide: true, at: channelOf(IRIS) });
    await user.click(head("Trabalhando"));
    await user.type(screen.getByRole("searchbox"), "infra");
    expect(shown("Trabalhando")).toEqual(["Infraestrutura Tomé"]);
    await user.clear(screen.getByRole("searchbox"));
    expect(shown("Trabalhando")).toEqual(["Alertas Íris"]);
  });
});

describe("the layout, by the width of the window", () => {
  const parts = () => ({
    layout: document.querySelector<HTMLElement>(".app")?.dataset.width,
    list: document.querySelector(".home") !== null,
    conversation: screen.queryByRole("log") !== null,
    back: screen.queryByRole("button", { name: "Voltar ao início" }) !== null,
    panel: screen.queryByRole("complementary") !== null,
  });

  it("shows one thing at a time on a phone, then two, and from 1200 px a third column", async () => {
    await mount("away", { px: 599, at: channelOf(BENTO) });
    expect(parts()).toEqual({ layout: "phone", list: false, conversation: true, back: true, panel: false });
    for (const [px, layout] of [[600, "halves"], [839, "halves"], [840, "side"], [1199, "side"], [1200, "three"]] as const) {
      resize(px);
      expect(parts(), String(px)).toEqual({ layout, list: true, conversation: true, back: false, panel: layout === "three" });
    }
  });

  it("cancels the space's animations before the browser detaches the conversation", async () => {
    await mount("away", { at: channelOf(BENTO) });
    const root = document.querySelector(".app");
    if (!root) throw new Error("Missing space");
    const cancel = vi.fn();
    Object.defineProperty(root, "getAnimations", {
      value: () => root.isConnected ? [{ id: "lume-motion", cancel }] : [],
    });
    cleanup();
    expect(cancel).toHaveBeenCalledOnce();
  });

  it("keeps the inert list behind a row opening until its reveal ends", async () => {
    await mount("away");
    const source = row(/^Bento/);
    const pending = Promise.withResolvers<null>();
    const animate = () => ({ finished: pending.promise, cancel: vi.fn() });
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(15, 80, 360, 64));
    Object.defineProperty(HTMLElement.prototype, "animate", { value: animate, configurable: true });
    try {
      fireEvent.click(source);
      await screen.findByRole("log");
      expect(source.closest(".home[inert]")?.isConnected).toBe(true);
      expect(document.querySelector(".traveller svg")).not.toBeNull();
      await act(async () => { pending.resolve(null); await pending.promise; });
      expect(parts().list).toBe(false);
    } finally {
      Reflect.deleteProperty(HTMLElement.prototype, "animate");
    }
  });

  it("keeps Enter for the input method when only keyCode says so", async () => {
    const { user, service } = await mount("away", { at: channelOf(BENTO) });
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem para Bento" });
    await user.type(field, "Pode");
    fireEvent.keyDown(field, { key: "Enter", keyCode: 229 });
    expect(field.value).toBe("Pode");
    expect(service.received("postMessage")).toEqual([]);
  });

  it("an edge swipe cancels with the draft intact, closes the profile first, then returns home", async () => {
    const { user } = await mount("away", { at: channelOf(BENTO) });
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem para Bento" });
    await user.type(field, "Pode");
    const talk = document.querySelector<HTMLElement>(".conversation");
    if (!talk) throw new Error("Missing conversation");
    const drag = (start: number, end: number, y = 0, target = talk) => {
      const point = (clientX: number, clientY: number) => ({ identifier: 1, clientX, clientY });
      fireEvent.touchStart(target, { touches: [point(start, 0)] });
      fireEvent.touchMove(talk, { touches: [point(end, y)] });
      fireEvent.touchEnd(talk, { touches: [], changedTouches: [point(end, y)] });
    };
    const patch = document.createElement("div");
    patch.style.overflowX = "auto";
    patch.scrollLeft = 60;
    const line = patch.appendChild(document.createElement("code"));
    talk.appendChild(patch);
    drag(20, 380, 0, line);
    expect(field.isConnected).toBe(true);
    patch.remove();
    drag(63, 380);
    drag(16, 180, 200);
    drag(16, 52);
    expect(field.isConnected).toBe(true);
    expect(field.value).toBe("Pode");
    await user.click(screen.getByRole("button", { name: /^Sobre Bento/ }));
    drag(20, 380);
    expect(screen.queryByRole("button", { name: "Fechar perfil" })).toBeNull();
    expect(field.isConnected).toBe(true);
    drag(20, 380);
    await screen.findByRole("searchbox");
    expect(parts().conversation).toBe(false);
  });

  it("keeps the open conversation, and what the owner is writing, while a device opens and closes", async () => {
    const { user } = await mount("away", { at: channelOf(BENTO) });
    const field = screen.getByRole<HTMLInputElement>("textbox", { name: "Mensagem para Bento" });
    await user.type(field, "Pode");
    for (const px of [720, 1440, 390]) {
      resize(px);
      expect(screen.getByRole("textbox", { name: "Mensagem para Bento" }), String(px)).toBe(field);
      expect(field.value).toBe("Pode");
      expect(document.activeElement).toBe(field);
    }
  });

  it("keeps a text not sent yet for the owner to come back to", async () => {
    const { user } = await mount("away", { wide: true, at: channelOf(BENTO) });
    await user.type(screen.getByRole("textbox", { name: "Mensagem para Bento" }), "Espere o");
    await user.click(row(/^Pipa/));
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Mensagem para Pipa" }).value).toBe("");
    await user.click(row(/^Bento/));
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Mensagem para Bento" }).value).toBe("Espere o");
  });

  it("has who needs the owner standing beside the list while nothing is open, and each opens their conversation", async () => {
    const { user } = await mount("busy", { px: 1024 });
    const side = within(screen.getByRole("region", { name: "Nenhuma conversa aberta" }));
    expect(side.getByRole("heading", { level: 2 }).textContent).toBe("4 bots precisam de você.");
    expect(side.getAllByRole("button").map((b) => b.getAttribute("aria-label"))).toEqual(["Compilação, Bento", "Medições, Vega", "Traduções, Jade", "Testes do Android, Pipa"].map((name) => `Abrir a conversa com ${name}`));
    expect(screen.queryByRole("log")).toBeNull();
    await user.click(side.getByRole("button", { name: /Jade/ }));
    expect(screen.getByRole("heading", { level: 1, name: /Jade/ })).toBeTruthy();
    expect(row(/^Traduções/).getAttribute("aria-current")).toBe("true");
  });

  it("goes back with Escape: first to the open row, and then the conversation closes", async () => {
    const { service, user } = await mount("away", { wide: true, at: channelOf(BENTO) });
    await user.click(screen.getByRole("textbox", { name: "Mensagem para Bento" }));
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(row(/^Bento/));
    expect(screen.getByRole("log")).toBeTruthy();
    await user.keyboard("{Escape}");
    await screen.findByRole("region", { name: "Nenhuma conversa aberta" });
    expect(screen.queryByRole("log")).toBeNull();
    expect(service.received("answerBotRequest")).toEqual([]);
  });

  it("says in the third column what each answer does, and who is in a channel", async () => {
    const { user } = await mount("requests", { wide: true, at: channelOf(BENTO) });
    const about = within(screen.getByRole("complementary", { name: "Sobre Bento" }));
    expect(about.getByText("Compilação e versões")).toBeTruthy();
    const does = await about.findByRole("region", { name: "O que cada resposta faz" });
    for (const answer of ["Aprovar", "Aprovar nesta sessão", "Negar", "Negar com um recado", "Cancelar a tarefa"]) expect(within(does).getByText(answer)).toBeTruthy();
    // It explains. It does not answer.
    expect(within(does).queryByRole("button")).toBeNull();
    await user.click(about.getByRole("button", { name: /#Versão 2\.4/ }));
    const here = within(screen.getByRole("complementary", { name: "Sobre #Versão 2.4" }));
    expect(here.getAllByRole("listitem").map((member) => member.textContent)).toEqual([expect.stringMatching(/^Bento.*Pergunta$/), expect.stringMatching(/^Pipa.*Pergunta$/)]);
    await user.click(here.getByRole("button", { name: /^Pipa/ }));
    expect(screen.getByRole("heading", { level: 1, name: "Pipa" })).toBeTruthy();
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
      [CORAL, "Quais rótulos eu uso?"], // what the bot wants to know, in its words
      [TOME, "Preciso de uma decisão sua"],
    ];
    for (const [botId, heading] of headings) {
      await mount("requests", { at: channelOf(botId) });
      expect(within(screen.getByRole("log")).getByRole("heading", { level: 3 }).textContent).toBe(heading);
      cleanup();
    }
    // A service that says no kind says it only in its own language, which the owner may not read.
    await mount("away", { at: channelOf(BENTO), version: 2 });
    expect(within(letter("Pedido de Bento Preciso de uma decisão sua")).getByRole("heading", { level: 3 })).toBeTruthy();
    expect(document.body.textContent).not.toContain("May I");
  });

  it("shows the heading, and the bot's line as the bot's words", async () => {
    await mount("away", { at: channelOf(BENTO) });
    expect(within(letter()).getByRole("heading", { level: 3 }).textContent).toBe("Posso rodar este comando?");
    await within(letter()).findByRole("group", { name: /, inteiro$/ });
    expect(within(letter()).getByText(/^Pedido de/).textContent).toBe("Pedido de Bento");
    const line = within(letter()).getByText("Posso enviar a correção de HEIC?");
    expect(line.parentElement?.textContent).toBe(`${t.request.says(isolate("Bento"))} Posso enviar a correção de HEIC?`);
    expect(line.getAttribute("dir")).toBe("auto");
  });

  it("is read whole in the conversation, approved with that read's token, and shrinks to a line with the answer as the owner's", async () => {
    const { service, client, user } = await mount("away", { at: channelOf(BENTO) });
    await offered(letter());
    const token = client.getState().details.get(PENDING)?.approvalToken;
    await user.click(within(letter()).getByRole("button", { name: "Aprovar" }));
    const line = await endedLetter();
    expect(service.received("answerBotRequest").map((c) => c.reply)).toEqual([{ answer: "approveOnce", approvalToken: token }]);
    expect(line.textContent).toBe("RespondidoagoraPosso rodar este comando?");
    expect(within(line).queryByRole("button")).toBeNull();
    expect(answerUnder(line)).toBe("Aprovar");
    expect(document.querySelectorAll(".letter")).toHaveLength(1);
    // The buttons are gone: focus lands on the line that says how it ended.
    await vi.waitFor(() => expect(document.activeElement).toBe(line));
  });

  it("puts the whole request before the answers, in a region the keyboard reaches", async () => {
    await mount("away", { at: channelOf(BENTO) });
    const detail = await within(letter()).findByRole("group", { name: "O que Bento pede, inteiro" });
    expect(detail.tabIndex).toBe(0);
    expect(detail.textContent).toContain("Posso enviar a correção de HEIC?");
    expect(detail.textContent).toContain("git push origin fix/heic-arm64");
    const buttons = within(letter()).getAllByRole("button");
    expect(buttons.map((b) => b.textContent)).toEqual(["Aprovar", "Aprovar nesta sessão", "Negar", "Negar com um recado", "Cancelar a tarefa"]);
    for (const button of buttons) expect(detail.compareDocumentPosition(button) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("gives every answer of an approval the same weight, also when the service recommends one", async () => {
    await mount("away", { at: channelOf(BENTO), seed: (s) => ({ ...s, requests: s.requests.map((r) => ({ ...r, recommended: { question: 0, option: "Aprovar" } })) }) });
    await offered(letter());
    const kinds = within(letter()).getAllByRole("button").map((b) => b.className.replace(/ answer-approves| confirm/, ""));
    expect(new Set(kinds).size).toBe(1);
    expect(document.querySelector(".answer-recommended")).toBeNull();
  });

  it("offers no answer before the whole request arrived", async () => {
    const { service } = await mount("away", { wide: true, at: channelOf(BENTO), before: (s) => s.refuseNext("invalid", "readRequest") });
    await within(letter()).findByText("O pedido inteiro não veio. O serviço não aceitou o conteúdo.");
    expect(within(letter()).queryByRole("button", { name: "Aprovar" })).toBeNull();
    expect(within(letter()).queryByRole("button", { name: "Negar" })).toBeNull();
    fireEvent.click(within(letter()).getByRole("button", { name: "Tentar de novo" }));
    expect(await within(letter()).findByRole("button", { name: "Aprovar" })).toBeTruthy();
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
    const button = (name = "Aprovar") => within(letter()).findByRole<HTMLButtonElement>("button", { name });
    const frame = () => act(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const scrolled = async () => {
      fireEvent.scroll(within(letter()).getByRole("group", { name: /, inteiro$/ }));
      await frame();
    };

    it("in its own room, whatever is refused meanwhile", async () => {
      const at = { outer: 0, inner: 0, room: 300 };
      const length = layOut(at);
      await mount("away", { wide: true, at: channelOf(BENTO) });
      const approve = await button();
      const session = await button("Aprovar nesta sessão");
      await frame();
      expect([approve.disabled, session.disabled]).toEqual([true, true]);
      expect((await button("Negar")).disabled).toBe(false);
      expect(within(letter()).getByText(t.request.readToEnd)).toBeTruthy();
      const end = length() - at.room;
      at.inner = end; // the end, with the middle never shown
      await scrolled();
      expect(approve.disabled).toBe(true);
      for (at.inner = 0; at.inner < end; at.inner += 250) await scrolled();
      expect([approve.disabled, session.disabled]).toEqual([false, false]);
      expect(within(letter()).queryByText(t.request.readToEnd)).toBeNull();
    });

    it("also the middle of a line taller than its room", async () => {
      const at = { outer: 0, inner: 100, room: 300 };
      const length = layOut(at, 400);
      await mount("away", { wide: true, at: channelOf(BENTO) });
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
      await mount("away", { wide: true, at: channelOf(BENTO) });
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
      const { service, client } = await mount("away", { wide: true, at: channelOf(BENTO), before: (s) => s.refuseNext("notShown", "answerBotRequest") });
      const approve = await button();
      const readAll = async () => {
        for (at.inner = 0; at.inner <= length() - at.room; at.inner += 100) await scrolled();
      };
      await readAll();
      expect(approve.disabled).toBe(false);
      fireEvent.click(approve);
      await within(letter()).findByText(/leia o pedido de novo/);
      await vi.waitFor(() => expect(client.getState().details.has(PENDING)).toBe(true));
      await frame();
      expect(service.received("readRequest")).toHaveLength(2);
      expect((await button()).disabled).toBe(true);
      await readAll();
      expect((await button()).disabled).toBe(false);
    });
  });

  it("says why it cannot be approved while disconnected, and takes a refusal", async () => {
    const { service, user } = await mount("away", { wide: true, at: channelOf(BENTO) });
    const approve = await within(letter()).findByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(() => expect(approve.disabled).toBe(false));
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    expect(approve.disabled).toBe(true);
    expect(document.getElementById(approve.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Sem conexão. Para aprovar, o pedido precisa ser lido de novo quando ela voltar.");
    await confirm(user, within(letter()).getByRole("button", { name: "Negar" }));
    expect(within(letter()).getByText("Enviando sua resposta…")).toBeTruthy();
  });

  it("does not approve the next request with the second click of a double click", async () => {
    const { service } = await mount("pair", { wide: true, at: channelOf(BENTO) });
    const approve = () => screen.findAllByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(async () => expect((await approve()).map((b) => b.disabled)).toEqual([false, false]));
    fireEvent.click((await approve())[0] ?? document.body);
    await endedLetter();
    const [next] = await approve();
    if (next === undefined) throw new Error("the second request is gone");
    fireEvent.click(next);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([PENDING]);
    expect(document.querySelectorAll(".request-ended")).toHaveLength(1);
  });

  it.each(["Negar", "Cancelar a tarefa"])("does not give the next request one more click on %s", async (name) => {
    const { service, user } = await mount("pair", { wide: true, at: channelOf(BENTO) });
    const buttons = () => screen.findAllByRole<HTMLButtonElement>("button", { name });
    await vi.waitFor(async () => expect(await buttons()).toHaveLength(2));
    await vi.waitFor(() => expect(document.querySelector("[data-moved]")).toBeNull(), { timeout: 3000 });
    await confirm(user, (await buttons())[1] ?? document.body);
    await endedLetter();
    await user.click((await buttons())[0] ?? document.body);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([SECOND]);
  });

  it("takes the approvals back while a request read before a reconnect is not read again", async () => {
    const { service } = await mount("away", { wide: true, at: channelOf(BENTO) });
    const approve = () => within(letter()).findByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(async () => expect((await approve()).disabled).toBe(false));
    act(() => {
      service.refuseNext("invalid", "readRequest");
      service.dropConnections();
    });
    await within(letter()).findByText("O pedido inteiro não veio. O serviço não aceitou o conteúdo.", {}, { timeout: 3000 });
    expect((await approve()).disabled).toBe(true);
    expect(within(letter()).getByRole<HTMLButtonElement>("button", { name: "Negar" }).disabled).toBe(false);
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
    await confirm(user, screen.getByRole("button", { name: "Negar" }));
    expect(answerUnder(await endedLetter())).toBe("Negar");
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([NEW_KIND]);
  });

  it("offers no answer this build cannot name", async () => {
    const odd = (s: MockSeed): MockSeed => ({ ...s, requests: s.requests.map((r) => ({ ...r, approvals: [{ raw: "approveForever" }, "approveOnce"], refusals: [{ raw: "denyForever" }, "deny"] })) });
    await mount("away", { wide: true, at: channelOf(BENTO), seed: odd });
    await within(letter()).findByRole("button", { name: "Aprovar" });
    expect([...document.querySelectorAll(".request-card .answers button")].map((b) => b.textContent)).toEqual(["Aprovar", "Negar"]);
  });

  it("refuses with a note the owner writes, and goes back to the answers without one", async () => {
    const { service, user } = await mount("away", { wide: true, at: channelOf(BENTO) });
    await user.click(await within(letter()).findByRole("button", { name: "Negar com um recado" }));
    const note = within(letter()).getByRole("textbox");
    expect(document.activeElement).toBe(note);
    const sendNote = within(letter()).getByRole<HTMLButtonElement>("button", { name: "Negar e enviar o recado" });
    expect(sendNote.disabled).toBe(true);
    fireEvent.change(note, { target: { value: " \u0085" } }); // blank for the contract, and not for `trim`
    expect(sendNote.disabled).toBe(true);
    fireEvent.change(note, { target: { value: "Espere" } });
    await user.click(within(letter()).getByRole("button", { name: "Voltar às respostas" }));
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe("Negar com um recado"));
    await user.click(within(letter()).getByRole("button", { name: "Negar com um recado" }));
    // Going back is one tap, so it throws nothing away.
    expect(within(letter()).getByRole<HTMLTextAreaElement>("textbox").value).toBe("Espere");
    await user.type(within(letter()).getByRole("textbox"), " o CI");
    await confirm(user, within(letter()).getByRole("button", { name: "Negar e enviar o recado" }));
    expect(answerUnder(await endedLetter())).toBe("Negar\nEspere o CI");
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
    expect(answerUnder(await endedLetter())).toBe("bug, android, heic\nNão");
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
    await endedLetter();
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
    await mount("away", { wide: true, at: channelOf(BENTO), seed });
    const detail = await screen.findByRole("group", { name: /, inteiro$/ });
    expect(within(detail).getByText("ls\\u{A}\\u{202E}rm -rf ~\\u{200B} <img src=x onerror=alert(1)>").tagName).toBe("CODE");
    expect(within(detail).getByText("👩\u200D💻 e 👩\\u{E0041}")).toBeTruthy();
    expect(within(letter()).getByText("<b>Aprovado</b>\\u{2066}")).toBeTruthy();
    expect(document.querySelector(".request-card img, .request-card b")).toBeNull();
  });

  it("answers from the keyboard on a desktop", async () => {
    const { user } = await mount("away", { wide: true, at: channelOf(BENTO) });
    (await within(letter()).findByRole("button", { name: "Negar" })).focus();
    await user.keyboard("{Enter}");
    await vi.waitFor(() => expect(within(letter()).getByRole("button", { name: "Negar?" }).dataset.asking).toBe("ready"));
    await user.keyboard("{Enter}");
    expect(answerUnder(await endedLetter())).toBe("Negar");
  });

  it("in a channel says which bot asks, by what it does", async () => {
    const seed = (s: MockSeed): MockSeed => ({ ...s, requests: s.requests.map((r) => ({ ...r, channelId: RELEASE })) });
    await mount("busy", { at: RELEASE, seed });
    expect(screen.getAllByRole("region", { name: /^Pedido de/ }).map((r) => r.querySelector(".letter-from")?.textContent)).toEqual(["Pedido de Compilação Bento", "Pedido de Medições Vega", "Pedido de Traduções Jade"]);
  });
});

describe("a request that asks one thing", () => {
  const ask = () => letter(/Uso a forma curta ou a completa\?/);

  it("is the letter's question, and an answer goes at once", async () => {
    const { service, user } = await mount("busy", { at: channelOf(JADE) });
    await screen.findByRole("heading", { level: 3, name: "Uso a forma curta ou a completa?" });
    await offered(ask());
    await user.click(within(ask()).getByRole("button", { name: "Completa" }));
    const line = await endedLetter();
    expect(line.textContent).toBe("RespondidoagoraUso a forma curta ou a completa?");
    expect(answerUnder(line)).toBe("Completa");
    expect(service.received("answerBotRequest").map((c) => [c.requestId, c.reply])).toEqual([[PLURAL, expect.objectContaining({ answer: "reply", replies: [{ chosen: ["Completa"] }] })]]);
  });

  it("marks only the answer the bot recommends, to a screen reader too", async () => {
    await mount("busy", { at: channelOf(JADE) });
    await offered(ask());
    expect([...document.querySelectorAll(".answer-recommended")].map((b) => b.textContent)).toEqual(["Curta, Recomendada pelo bot"]);
    expect(within(ask()).getByRole("button", { name: "Completa" })).toBeTruthy();
  });

  it("takes the owner's own words from the conversation's field, which then writes messages again", async () => {
    const { service, user } = await mount("busy", { at: channelOf(JADE) });
    const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Responder com suas palavras: Uso a forma curta ou a completa?" });
    await offered(ask());
    await user.type(field, "A curta no celular{Enter}");
    expect(answerUnder(await endedLetter())).toBe("A curta no celular");
    expect(service.received("answerBotRequest")[0]?.reply).toMatchObject({ answer: "reply", replies: [{ chosen: [], ownWords: "A curta no celular" }] });
    expect(service.received("postMessage")).toEqual([]);
    expect(screen.getByRole("textbox", { name: "Mensagem para Traduções" })).toBe(field);
    expect(field.value).toBe("");
    await user.type(field, "Obrigado{Enter}");
    await vi.waitFor(() => expect(service.received("postMessage").map((c) => c.text)).toEqual(["Obrigado"]));
  });

  it("keeps the owner's words, and says why, when they cannot go yet", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    const field = await screen.findByRole<HTMLInputElement>("textbox", { name: /^Responder com suas palavras/ });
    await vi.waitFor(() => expect(screen.queryByText(t.request.answerToEnd)).toBeNull()); // all of it was on screen
    fireEvent.change(field, { target: { value: "a".repeat(4001) } });
    await user.type(field, "{Enter}");
    expect(screen.getByText("Uma resposta vai até 4.000 caracteres. O texto continua aqui para você encurtar.")).toBeTruthy();
    act(() => {
      service.refuseConnections(true);
      service.dropConnections();
    });
    fireEvent.change(field, { target: { value: "Três" } });
    await user.type(field, "{Enter}");
    expect(within(document.querySelector<HTMLElement>(".writing") ?? document.body).getByText("Sem conexão. Para responder, o pedido precisa ser lido de novo quando ela voltar.")).toBeTruthy();
    expect(field.value).toBe("Três");
    expect(service.received("answerBotRequest")).toEqual([]);
    service.refuseConnections(false);
    await vi.waitFor(
      () => {
        fireEvent.submit(field);
        expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([ROUNDS]);
      },
      { timeout: 5000 },
    );
    expect(answerUnder(await endedLetter())).toBe("Três");
  });

  it("can go without an answer when it may stay without one", async () => {
    const optional = (s: MockSeed): MockSeed => ({ ...s, requests: s.requests.map((r) => (r.requestId === PLURAL && r.detail.kind === "questions" ? { ...r, detail: { ...r.detail, questions: r.detail.questions.map((q) => ({ ...q, required: false })) } } : r)) });
    const { service, user } = await mount("busy", { at: channelOf(JADE), seed: optional });
    const send = await screen.findByRole("button", { name: "Enviar resposta" });
    await offered(document.body);
    await user.click(send);
    await endedLetter();
    expect(service.received("answerBotRequest")[0]?.reply).toMatchObject({ answer: "reply", replies: [{ chosen: [] }] });
  });

  it("writes out in the owner's balloon what an option hides", async () => {
    const hiding = (s: MockSeed): MockSeed => ({ ...s, requests: s.requests.map((r) => (r.requestId === PLURAL && r.detail.kind === "questions" ? { ...r, detail: { ...r.detail, questions: r.detail.questions.map((q) => ({ ...q, options: [{ label: "Não\u202Emis", description: "" }] })) } } : r)) });
    const { user } = await mount("busy", { at: channelOf(JADE), seed: hiding });
    await offered(ask());
    await user.click(within(ask()).getByRole("button", { name: /^Não/ }));
    expect(answerUnder(await endedLetter())).toBe(inFull("Não\u202Emis"));
  });

  it("can be left, or have its task stopped, like any other question", async () => {
    const { service, user } = await mount("busy", { at: channelOf(JADE) });
    await offered(ask());
    await confirm(user, within(ask()).getByRole("button", { name: "Dispensar a pergunta" }));
    expect(answerUnder(await endedLetter())).toBe("Dispensar a pergunta");
    expect(service.received("answerBotRequest")[0]?.reply).toEqual({ answer: "dismiss" });
  });
});

describe("where the owner's text goes", () => {
  /** A question of one thing that takes the owner's words. */
  const asks = (id: string, prompt: string, botId = JADE, channelId = channelOf(botId)): BotRequest => ({
    ...request(id, botId, Timestamp(new Date().toISOString()), { kind: "questions", questions: [{ header: "", prompt, options: [], multiple: false, ownWords: true, required: true }] }, { summary: ClaimedSummary(prompt) }),
    channelId,
  });
  const field = () => document.querySelector<HTMLTextAreaElement>(".composer textarea") ?? document.createElement("textarea");
  /** Where the text goes, as the line above the field says. */
  const line = () => [...document.querySelectorAll(".going-to")].at(-1)?.textContent ?? null;
  const arrives = async (service: MockService, asked: BotRequest) => {
    act(() => service.ask(asked));
    await arrivedClosed(asked.summary);
  };
  const answersTo = (service: MockService) => service.received("answerBotRequest").map((c) => [c.requestId, c.reply.answer === "reply" ? c.reply.replies[0]?.ownWords : c.reply]);
  const posted = (service: MockService) => service.received("postMessage").map((c) => c.text);
  const offeredField = () => vi.waitFor(() => expect(screen.queryByText(t.request.answerToEnd)).toBeNull());
  const inWords = (question: string) => within(letter(new RegExp(question.replace("?", "\\?")))).findByRole("button", { name: "Responder com suas palavras" });

  it("a message stays a message when a request arrives while it is written", async () => {
    const { service, user } = await mount("busy", { at: channelOf(CORAL) });
    await user.type(field(), "Espere, não publique");
    await arrives(service, asks("request-publish", "Posso publicar agora?", CORAL));
    expect(line()).toMatch(/^Vai como mensagem\./);
    await user.type(field(), "{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Espere, não publique"]));
    expect(answersTo(service)).toEqual([]);
    // Nor does the next one become an answer by itself.
    await user.type(field(), "Obrigado{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Espere, não publique", "Obrigado"]));
    expect(answersTo(service)).toEqual([]);
  });

  it("an answer stays with its question when another question arrives while it is written", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    await user.type(field(), "Três vezes");
    await arrives(service, asks("request-delete", "Apago os dados antigos?", VEGA));
    expect(line()).toContain("Quantas vezes eu repito a medição?");
    await user.type(field(), "{Enter}");
    await vi.waitFor(() => expect(answersTo(service)).toEqual([[ROUNDS, "Três vezes"]]));
    expect(posted(service)).toEqual([]);
  });

  it("a text for an answer stays one when another request arrives after the owner went to the field", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    await user.click(await screen.findByRole("textbox", { name: /^Responder com suas palavras/ }));
    await arrives(service, asks("request-delete", "Apago os dados antigos?", VEGA));
    expect(line()).toContain("Quantas vezes eu repito a medição?");
    await user.keyboard("Três vezes{Enter}");
    await vi.waitFor(() => expect(answersTo(service)).toEqual([[ROUNDS, "Três vezes"]]));
    expect(posted(service)).toEqual([]);
  });

  it("a text for a message stays one when a question comes whole after the owner went to the field", async () => {
    const held: (() => void)[] = [];
    const slow = (service: MockService) => 
      between(service, (text, pass) => {
        if (text.includes('"requestRead"')) held.push(() => pass(text));
        else pass(text);
      });
    const { service, user } = await mount("busy", { at: channelOf(VEGA), before: slow });
    await user.click(await screen.findByRole("textbox", { name: /^Mensagem para/ }));
    await vi.waitFor(() => expect(held).toHaveLength(1));
    act(() => held.splice(0).forEach((say) => say()));
    await inWords("Quantas vezes eu repito a medição?");
    await offeredField();
    expect(line()).toMatch(/^Vai como mensagem\./);
    await user.keyboard("bom dia{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["bom dia"]));
    expect(answersTo(service)).toEqual([]);
  });

  it("a field the owner left empty goes where it is offered next", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    await user.click(await screen.findByRole("textbox", { name: /^Responder com suas palavras/ }));
    await user.tab();
    await arrives(service, asks("request-delete", "Apago os dados antigos?", VEGA));
    expect(field().getAttribute("placeholder")).toMatch(/^Mensagem para/);
  });

  it("an answer whose question changed goes nowhere, and says why", async () => {
    let changed = false;
    const before = (service: MockService) => 
      between(service, (text, pass) => {
        pass(changed ? text.replaceAll("Quantas vezes eu repito a medição?", "Apago tudo?") : text);
      });
    const { service, user } = await mount("busy", { at: channelOf(VEGA), before });
    await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    await user.type(field(), "Três");
    changed = true;
    act(() => service.dropConnections());
    await vi.waitFor(() => expect(line()).toContain("A pergunta mudou. O seu texto continua aqui."), { timeout: 3000 });
    await user.type(field(), "{Enter}");
    expect([posted(service), answersTo(service), field().value]).toEqual([[], [], "Três"]);
  });

  it("a text left for later comes back with where it was going", async () => {
    const { service, user } = await mount("busy", { wide: true, at: channelOf(CORAL) });
    await user.type(field(), "Feche as repetidas");
    await user.click(row(/^Alertas/));
    act(() => service.ask(asks("request-publish", "Posso publicar agora?", CORAL)));
    // The question moves the row to another group: a press on the row that leaves opens nothing.
    await user.click(await vi.waitFor(() => within(waitingSection()).getByRole("button", { name: /^Triagem/ }), { timeout: 4000 }));
    await screen.findByRole("heading", { level: 3, name: "Posso publicar agora?" });
    await offeredField();
    expect(field().value).toBe("Feche as repetidas");
    await user.type(field(), "{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Feche as repetidas"]));
    expect(answersTo(service)).toEqual([]);
  });

  it("an answer whose question is gone goes nowhere, and the owner may send it as a message", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    await user.type(field(), "Três");
    act(() => service.resolve(ROUNDS, { by: "withdrawn" }));
    await endedLetter("O bot retirou o pedido");
    await user.type(field(), " vezes{Enter}");
    expect([posted(service), answersTo(service), field().value]).toEqual([[], [], "Três vezes"]);
    expect(line()).toContain("O bot retirou o pedido. O seu texto continua aqui.");
    expect(screen.getByText("Nada foi enviado.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Enviar como mensagem" }));
    await vi.waitFor(() => expect(posted(service)).toEqual(["Três vezes"]));
    expect([answersTo(service), field().value]).toEqual([[], ""]);
  });

  it("what the owner tried for one question offers nothing for another that is gone by itself", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    const second = asks("request-second", "E onde guardo?", VEGA);
    await user.type(field(), "Três");
    act(() => service.resolve(ROUNDS, { by: "withdrawn" }));
    await endedLetter("O bot retirou o pedido");
    await user.type(field(), "{Enter}");
    expect(screen.getByRole("button", { name: "Enviar como mensagem" })).toBeTruthy();
    // They choose another question for the same text, and that one goes too.
    act(() => service.ask(second));
    await user.click(await arrivedClosed("E onde guardo?"));
    await user.click(await screen.findByRole("button", { name: "Responder com suas palavras" }));
    act(() => service.resolve(BotRequestId("request-second"), { by: "withdrawn" }));
    await vi.waitFor(() => expect(line()).toContain("O bot retirou o pedido"));
    expect([screen.queryByRole("button", { name: "Enviar como mensagem" }), field().value]).toEqual([null, "Três"]);
    await user.type(field(), "{Enter}");
    expect(screen.getByRole("button", { name: "Enviar como mensagem" })).toBeTruthy();
    expect(posted(service)).toEqual([]);
  });

  it("a button that writes a message never becomes one that sends it", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA) });
    await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    await user.type(field(), "Três");
    const write = screen.getByRole("button", { name: "Escrever uma mensagem" });
    act(() => service.resolve(ROUNDS, { by: "client", clientId: ClientId("client-of-the-phone"), answer: "dismiss" }));
    await endedLetter("Respondido em outro aparelho");
    expect(screen.queryByRole("button", { name: "Enviar como mensagem" })).toBeNull();
    expect(write.isConnected).toBe(true);
    await user.click(write);
    expect([posted(service), field().value, line()]).toEqual([[], "Três", null]);
    await user.type(field(), "{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Três"]));
  });

  it("says where the text goes from its first letter on, after the question was answered by a button", async () => {
    const { service, user } = await mount("busy", { at: channelOf(JADE) });
    await user.click(await inWords("Uso a forma curta ou a completa?"));
    const short = await screen.findByRole("button", { name: /^Curta/ });
    await vi.waitFor(() => expect(short).toHaveProperty("disabled", false));
    await user.click(short);
    await vi.waitFor(() => expect(service.received("answerBotRequest")).toHaveLength(1));
    await vi.waitFor(() => expect(field().getAttribute("placeholder")).toMatch(/^Mensagem para/));
    await user.type(field(), "O");
    expect(field().labels[0]?.textContent).toMatch(/^Mensagem para/);
    await user.type(field(), "brigado{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Obrigado"]));
  });

  it("keeps the request the owner chose when they leave with nothing written", async () => {
    const { user } = await mount("busy", { wide: true, at: channelOf(VEGA), seed: (s) => ({ ...s, requests: [...s.requests, asks("request-delete", "Apago os dados antigos?", VEGA)] }) });
    await user.click(await inWords("Quantas vezes eu repito a medição?"));
    await user.click(row(/^Documentação/));
    await user.click(row(/^Medições/));
    expect(line()).toContain("Quantas vezes eu repito a medição?");
  });

  it("with two questions open it answers neither until the owner chooses one, the older too", async () => {
    const { service, user } = await mount("busy", { at: channelOf(VEGA), seed: (s) => ({ ...s, requests: [...s.requests, asks("request-delete", "Apago os dados antigos?", VEGA)] }) });
    const older = await inWords("Quantas vezes eu repito a medição?");
    const newer = await inWords("Apago os dados antigos?");
    await offeredField();
    expect(field().getAttribute("placeholder")).toMatch(/^Mensagem para/);
    await user.click(older);
    expect(document.activeElement).toBe(field());
    expect(line()).toContain("Quantas vezes eu repito a medição?");
    await user.click(newer);
    expect(line()).toContain("Apago os dados antigos?");
    await user.click(older);
    await user.type(field(), "Três{Enter}");
    await vi.waitFor(() => expect(answersTo(service)).toEqual([[ROUNDS, "Três"]]));
    // The other question waits, and what the owner writes next is not its answer.
    await user.type(field(), "Bom trabalho{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Bom trabalho"]));
    expect(answersTo(service)).toHaveLength(1);
  });

  it.each([
    ["older", "request-first", "Uso o texto curto?", "Traduções"],
    ["newer", "request-second", "Apago o rascunho?", "Documentação"],
  ])("in a channel, goes to the bot whose letter the owner chose, the %s", async (_, id, question, bot) => {
    const seed = (s: MockSeed): MockSeed => ({ ...s, requests: [asks("request-first", "Uso o texto curto?", JADE, RELEASE), asks("request-second", "Apago o rascunho?", MUSGO, RELEASE)] });
    const { service, user } = await mount("busy", { at: RELEASE, seed });
    await user.click(await inWords(question));
    await offeredField();
    expect(line()).toContain(bot);
    await user.type(field(), "Sim, pode{Enter}");
    await vi.waitFor(() => expect(answersTo(service)).toEqual([[id, "Sim, pode"]]));
  });

  it("the owner may write a message while a question waits", async () => {
    const { service, user } = await mount("busy", { at: channelOf(JADE) });
    await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    expect(line()).toContain("Uso a forma curta ou a completa?");
    await user.click(screen.getByRole("button", { name: "Escrever uma mensagem" }));
    expect(document.activeElement).toBe(field());
    await user.type(field(), "Já respondo{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Já respondo"]));
    expect(answersTo(service)).toEqual([]);
    expect(letter(/Uso a forma curta ou a completa\?/)).toBeTruthy();
  });

  it("never answers a request to do something", async () => {
    const { service, user } = await mount("away", { at: channelOf(BENTO) });
    await offered(letter());
    expect(within(letter()).queryByRole("button", { name: "Responder com suas palavras" })).toBeNull();
    await user.type(field(), "Sim, aprovo");
    expect(line()).toMatch(/^Vai como mensagem\./);
    await user.type(field(), "{Enter}");
    await vi.waitFor(() => expect(posted(service)).toEqual(["Sim, aprovo"]));
    expect(answersTo(service)).toEqual([]);
  });
});

describe("a request that arrives while the conversation is open", () => {
  const force = request("request-force", BENTO, Timestamp(new Date().toISOString()), { kind: "runCommand", command: CommandLine("git push --force"), directory: null, destination: [] });

  it("is closed until the owner opens it: no answer, nothing read, and one button", async () => {
    const { service, user } = await mount("away", { at: channelOf(BENTO) });
    await offered(letter());
    act(() => service.ask(force));
    const opener = await arrivedClosed("Posso rodar este comando?");
    expect(opener.textContent).toMatch(/^Pedido de Bento/);
    expect(screen.getAllByRole("button", { name: "Aprovar" })).toHaveLength(1);
    expect(screen.queryByText("git push --force")).toBeNull();
    expect(service.received("readRequest").map((c) => c.requestId)).toEqual([PENDING]);
    opener.focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("git push --force")).toBeTruthy();
    expect(screen.getAllByRole("button", { name: "Negar" })).toHaveLength(2);
    expect(document.querySelector(".letter-closed")).toBeNull();
    // The button is gone. The focus is on the letter it opened.
    expect(document.activeElement?.getAttribute("data-asks")).toBe("request-force");
  });

  it("is closed with nothing else open too, and open when the owner comes back to the conversation", async () => {
    const { service, user } = await mount("away", { wide: true, at: channelOf(CORAL) });
    act(() => service.ask({ ...force, botId: CORAL, channelId: channelOf(CORAL) }));
    await arrivedClosed("Posso rodar este comando?");
    await user.click(row(/^Bento/));
    await user.click(row(/^Coral/));
    expect(await screen.findByText("git push --force")).toBeTruthy();
  });
});

describe("buttons that move", () => {
  afterEach(() => void vi.restoreAllMocks());
  /** The second, from when the screen has what moved: two frames. */
  const SECOND = ANSWER_GUARD_MS + 2 * 16;
  const still = () => { expect(document.querySelector("[data-moved]")).toBeNull(); };
  /** What cannot be taken back, `ms` after the first press. */
  const confirmAfter = async (user: ReturnType<typeof userEvent.setup>, button: HTMLElement, pass: (ms: number) => Promise<void>, ms: number) => {
    await user.click(button);
    await pass(ms);
    expect(button.dataset.asking).toBe("ready");
    await user.click(button);
  };
  const force = request("request-force", BENTO, Timestamp(new Date().toISOString()), { kind: "runCommand", command: CommandLine("git push --force"), directory: null, destination: [] });

  it("do nothing for a second after a letter arrives, by pointer or keyboard, and then work", async () => {
    const pass = byHand();
    const { service, user } = await mount("away", { at: channelOf(BENTO), steady: ANSWER_GUARD_MS });
    const deny = await within(letter()).findByRole("button", { name: "Negar" });
    await user.click(deny);
    deny.focus();
    await user.keyboard("{Enter}");
    expect(deny.dataset.asking).toBeUndefined();
    await pass(SECOND);
    still();
    act(() => service.ask(force));
    await arrivedClosed("Posso rodar este comando?");
    await user.click(deny);
    // Another device answers the new one: the letters move again.
    await pass(ANSWER_GUARD_MS / 2);
    act(() => service.resolve(BotRequestId("request-force"), { by: "withdrawn" }));
    await endedLetter("O bot retirou o pedido");
    await pass(ANSWER_GUARD_MS * 0.7);
    await user.click(deny);
    expect(deny.dataset.asking).toBeUndefined();
    await pass(SECOND);
    still();
    await confirmAfter(user, deny, pass, SECOND);
    expect(service.received("answerBotRequest").map((c) => c.requestId)).toEqual([PENDING]);
  });

  it("say that they wait, and a press on one says why nothing happened", async () => {
    const pass = byHand();
    const { user } = await mount("away", { at: channelOf(BENTO), steady: ANSWER_GUARD_MS });
    const deny = await within(letter()).findByRole("button", { name: "Negar" });
    expect(deny.getAttribute("aria-disabled")).toBe("true");
    const why = "A conversa acabou de mudar. Os botões voltam em um segundo.";
    expect(screen.queryByText(why)).toBeNull();
    await user.click(deny);
    expect(screen.getByText(why).closest("[role=status]")).not.toBeNull();
    await pass(SECOND);
    still();
    expect(deny.hasAttribute("aria-disabled")).toBe(false);
    await pass(4000 - SECOND);
    expect(screen.queryByText(why)).toBeNull();
  });

  it("include the options of a form", async () => {
    const pass = byHand();
    const { user } = await mount("requests", { at: channelOf(CORAL), steady: ANSWER_GUARD_MS });
    const [option] = await screen.findAllByRole<HTMLInputElement>("checkbox");
    if (option === undefined) throw new Error("no option");
    await user.click(option);
    await user.click(option.closest("label") ?? option);
    option.focus();
    await user.keyboard(" ");
    expect(option.checked).toBe(false);
    await pass(SECOND);
    still();
    await user.click(option);
    expect(option.checked).toBe(true);
  });

  it("an answer pressed too soon after another is not sent, though the page hears of it later", async () => {
    // With no lock on the screen, what refuses it is the client: it must be told when the press was made.
    const pass = byHand();
    const { service } = await mount("away", { at: channelOf(BENTO), seed: (s) => ({ ...s, requests: [...s.requests, force] }) });
    const answered = () => service.received("answerBotRequest").map((c) => c.requestId);
    const [first, second] = await vi.waitFor(() => {
      const letters = [...document.querySelectorAll<HTMLElement>("[data-asks]")];
      expect(letters).toHaveLength(2);
      return letters as [HTMLElement, HTMLElement];
    });
    await offered(second);
    await approveIn(first);
    await endedLetter();
    const from = performance.now();
    await pass(ANSWER_GUARD_MS + 100);
    const approve = within(second).getByRole("button", { name: "Aprovar" });
    const tap = (at: number) => {
      for (const type of ["pointerdown", "click"]) {
        const event = new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 2, detail: type === "click" ? 1 : 0 });
        Object.defineProperty(event, "timeStamp", { value: at });
        fireEvent(approve, event);
      }
    };
    tap(from + ANSWER_GUARD_MS / 2);
    await pass(100);
    expect(answered()).toHaveLength(1);
    tap(performance.now());
    await pass(100);
    expect(answered()).toHaveLength(2);
  });

  it("an answer the client does not take yet is said at the top, and no longer than it is true", async () => {
    const pass = byHand();
    const { service, user } = await mount("away", { at: channelOf(BENTO), steady: 1, seed: (s) => ({ ...s, requests: [...s.requests, force] }) });
    await vi.waitFor(() => expect(screen.getAllByRole("button", { name: "Negar" })).toHaveLength(2));
    const second = screen.getAllByRole("button", { name: "Negar" })[1] ?? document.body;
    await pass(50);
    still();
    await confirmAfter(user, screen.getAllByRole("button", { name: "Negar" })[0] ?? document.body, pass, 50);
    await pass(50);
    still();
    await confirmAfter(user, second, pass, 50);
    expect(service.received("answerBotRequest")).toHaveLength(1);
    const said = "Sua resposta não saiu. Tente de novo em um instante.";
    expect(document.querySelector(".conversation-header [role=status]")?.textContent).toBe(said);
    await pass(4000);
    expect(screen.queryByText(said)).toBeNull();
  });
});

describe("what cannot be taken back", () => {
  type Mounted = Awaited<ReturnType<typeof mount>>;
  const answers = ({ service }: Mounted) => service.received("answerBotRequest").map((c) => c.reply.answer);
  const noted = async ({ user }: Mounted) => {
    await user.click(await within(letter()).findByRole("button", { name: "Negar com um recado" }));
    await user.type(within(letter()).getByRole("textbox"), "Espere o CI");
  };
  const refused = async ({ user }: Mounted) => {
    await user.type(await screen.findByRole("textbox", { name: "Mensagem para Bento" }), "Texto recusado{Enter}");
    await screen.findByText(/^Não enviada/);
  };
  const unsent = () => (screen.queryByText("Texto recusado") === null ? ["discarded"] : []);
  const away = ({ service }: Mounted) => service.received("dismissAway").map((c) => c.type);
  // Where it is, what the control says, what brings it there, and what was done.
  const acts: [string, ScenarioName, ChannelId | undefined, string, (m: Mounted) => Promise<void>, (m: Mounted) => string[], string][] = [
    ["denies", "away", channelOf(BENTO), "Negar", async () => {}, answers, "deny"],
    ["denies with a note", "away", channelOf(BENTO), "Negar e enviar o recado", noted, answers, "denyWithNote"],
    ["cancels the task", "away", channelOf(BENTO), "Cancelar a tarefa", async () => {}, answers, "cancelTask"],
    ["cancels the task of a question", "busy", channelOf(JADE), "Cancelar a tarefa", async () => {}, answers, "cancelTask"],
    ["dismisses a question", "busy", channelOf(JADE), "Dispensar a pergunta", async () => {}, answers, "dismiss"],
    ["dismisses a form", "requests", channelOf(CORAL), "Dispensar a pergunta", async () => {}, answers, "dismiss"],
    ["discards a text that was not sent", "away", channelOf(BENTO), "Descartar", refused, unsent, "discarded"],
    ["dismisses the notice of what happened", "away", undefined, "Dispensar o aviso", async () => {}, away, "dismissAway"],
  ];

  it.each(acts)("%s only at the second press, on the control that asked", async (_, name, at, says, reach, done, act_) => {
    const mounted = await mount(name, { ...(at && { at }), before: (s) => at === channelOf(BENTO) && s.refuseNext("invalid", "postMessage") });
    await reach(mounted);
    const button = await screen.findByRole("button", { name: says });
    await mounted.user.click(button);
    await vi.waitFor(() => expect(button.dataset.asking).toBe("ready"));
    expect(done(mounted)).toEqual([]);
    expect(screen.getByRole("button", { name: `${says}?` })).toBe(button);
    await mounted.user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: says })).toBe(button);
    await confirm(mounted.user, button);
    await vi.waitFor(() => expect(done(mounted)).toEqual([act_]));
  });

  it("asks again when the request is no longer the one it asked about", async () => {
    let changed = false;
    const before = (service: MockService) => 
      between(service, (text, pass) => {
        pass(changed ? text.replaceAll("Quantas vezes eu repito a medição?", "Apago tudo?") : text);
      });
    const { service, user } = await mount("busy", { at: channelOf(VEGA), before });
    const cancel = await screen.findByRole("button", { name: "Cancelar a tarefa" });
    await user.click(cancel);
    expect(cancel.textContent).toBe("Cancelar a tarefa?");
    changed = true;
    act(() => service.dropConnections());
    await vi.waitFor(() => expect(screen.getByRole("button", { name: "Cancelar a tarefa" })).toBeTruthy(), { timeout: 3000 });
    expect(service.received("answerBotRequest")).toEqual([]);
  });

  it("asks again when the note is no longer the one it asked about, however it changed", async () => {
    const mounted = await mount("away", { at: channelOf(BENTO) });
    await noted(mounted);
    const send = screen.getByRole("button", { name: "Negar e enviar o recado" });
    await mounted.user.click(send);
    await vi.waitFor(() => expect(send.dataset.asking).toBe("ready"));
    // Dictated or put in by the keyboard's own suggestions: no key says so.
    fireEvent.change(within(letter()).getByRole("textbox"), { target: { value: "Pode seguir" } });
    expect(send.dataset.asking).toBeUndefined();
    await mounted.user.click(send);
    expect(answers(mounted)).toEqual([]);
  });

  it("says aloud what the notice of what happened asks, and that nothing was done", async () => {
    const { user } = await mount("away");
    const button = screen.getByRole("button", { name: "Dispensar o aviso" });
    const aloud = () => [...(button.closest(".away")?.querySelectorAll(".visually-hidden[role=status]") ?? [])].map((el) => el.textContent);
    expect(aloud()).toEqual([""]);
    await user.click(button);
    expect(aloud()).toEqual(["Confirma mais uma vez. Ele não volta."]);
    await user.keyboard("{Escape}");
    expect(aloud()).toEqual(["Sem a confirmação, nada foi feito."]);
  });

  it("everything else takes one press", async () => {
    const approved = await mount("away", { at: channelOf(BENTO) });
    await approveIn(letter());
    expect(answers(approved)).toEqual(["approveOnce"]);
    cleanup();
    const chosen = await mount("busy", { at: channelOf(JADE) });
    await offered(document.body);
    await chosen.user.click(screen.getByRole("button", { name: /^Curta/ }));
    await vi.waitFor(() => expect(answers(chosen)).toEqual(["reply"]));
  });
});

describe("a bot that stopped", () => {
  it("and asks nothing says so in a letter with nothing to press", async () => {
    await mount("away", { at: channelOf(PIPA) });
    const stopped = await screen.findByRole("region", { name: "Tarefa interrompida A tarefa parou antes do fim" });
    expect(stopped.textContent).toContain("Escreva abaixo o que fazer agora.");
    expect(within(stopped).queryByRole("button")).toBeNull();
    expect(document.querySelector(".situation")?.textContent).toBe("Parou");
  });

  it("and asks heads its request so, with the answers it offers", async () => {
    await mount("away", { at: channelOf(BENTO), seed: (s) => ({ ...s, bots: s.bots.map((b) => (b.botId === BENTO ? { ...b, activity: "error" } : b)) }) });
    const stopped = letter("Tarefa interrompida Posso rodar este comando?");
    expect(await within(stopped).findByRole("button", { name: "Cancelar a tarefa" })).toBeTruthy();
    expect(document.querySelectorAll(".letter")).toHaveLength(1);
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
      at: channelOf(BENTO),
      speed: 50,
      before: (s) => {
        for (let i = 0; i < (reason === "busy" ? 5 : 1); i++) s.refuseNext(refusal, "answerBotRequest");
      },
    });
    await approveIn(letter());
    // `unsupportedVersion` also ends the connection; the sentence stays.
    await within(letter()).findByText(`Sua resposta não foi aceita. ${sentence}`, {}, { timeout: 3000 });
    expect(within(letter()).queryByRole("button", { name: "Negar" }) !== null).toBe(again);
    if (reason !== "notShown") return;
    // The request is read again, and only then can be approved.
    const approve = within(letter()).getByRole<HTMLButtonElement>("button", { name: "Aprovar" });
    await vi.waitFor(() => expect(approve.disabled).toBe(false));
    fireEvent.click(approve);
    await endedLetter();
  });

  it("keeps what the owner filled in", async () => {
    const { user } = await mount("requests", { wide: true, at: channelOf(CORAL), before: (s) => s.refuseNext("invalid", "answerBotRequest") });
    await user.click(await screen.findByRole("checkbox", { name: /triagem/ }));
    await offered(document.body);
    await user.click(screen.getByRole("button", { name: "Enviar resposta" }));
    await within(screen.getByRole("log")).findByText(/^Sua resposta não foi aceita/);
    expect(screen.getByRole<HTMLInputElement>("checkbox", { name: /triagem/ }).checked).toBe(true);
    await user.click(screen.getByRole("button", { name: "Enviar resposta" }));
    await endedLetter();
  });

  it("keeps a note not sent yet when the owner leaves the conversation, by Escape too", async () => {
    const { user } = await mount("away", { at: channelOf(BENTO) });
    await user.click(await within(letter()).findByRole("button", { name: "Negar com um recado" }));
    await user.type(within(letter()).getByRole("textbox"), "Espere o CI");
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(row(/^Bento/)).toBeTruthy());
    await user.click(row(/^Bento/));
    expect((await within(letter()).findByRole<HTMLTextAreaElement>("textbox")).value).toBe("Espere o CI");
  });

  it("keeps the note, and the words from the field, where the owner sees them", async () => {
    const refusing = (s: MockService) => s.refuseNext("invalid", "answerBotRequest");
    const noted = await mount("away", { at: channelOf(BENTO), before: refusing });
    await noted.user.click(await within(letter()).findByRole("button", { name: "Negar com um recado" }));
    await noted.user.type(within(letter()).getByRole("textbox"), "Espere o CI");
    await confirm(noted.user, within(letter()).getByRole("button", { name: "Negar e enviar o recado" }));
    await within(letter()).findByText(/^Sua resposta não foi aceita/);
    expect(within(letter()).getByRole<HTMLTextAreaElement>("textbox").value).toBe("Espere o CI");
    cleanup();
    const asked = await mount("busy", { at: channelOf(JADE), before: refusing });
    const field = await screen.findByRole("textbox", { name: /^Responder com suas palavras/ });
    await offered(document.body);
    await asked.user.type(field, "A curta no celular{Enter}");
    await screen.findByText(/^Sua resposta não foi aceita/, { selector: ".letter *" });
    expect(screen.getByText("A curta no celular").closest(".message-failed")).not.toBeNull();
  });
});

describe("how a request ends", () => {
  const other = ClientId("client-of-the-phone");
  // How it ended, the head of its letter, and the answer as the owner's balloon.
  const ways: [Resolution, string, string | null][] = [
    [{ by: "client", clientId: THIS_CLIENT, answer: "approveForSession" }, "Respondido", "Aprovar nesta sessão"],
    [{ by: "client", clientId: THIS_CLIENT, answer: "cancelTask" }, "Respondido", "Cancelar a tarefa"],
    [{ by: "client", clientId: THIS_CLIENT, answer: "dismiss" }, "Respondido", "Dispensar a pergunta"],
    [{ by: "client", clientId: other, answer: "approveOnce" }, "Respondido em outro aparelho", "Aprovar"],
    [{ by: "client", clientId: other, answer: decodeRequestAnswer("snooze") }, "Respondido em outro aparelho", null],
    [{ by: "engine", answer: "deny" }, "Respondido fora do FoldBots", "Negar"],
    [{ by: "expired" }, "O prazo do pedido acabou", null],
    [{ by: "withdrawn" }, "O bot retirou o pedido", null],
    [{ by: "taskCancelled" }, "A tarefa foi cancelada", null],
    [{ by: "$unknown", raw: { by: "merged" } }, "O pedido terminou de um jeito que esta versão não conhece", null],
  ];
  it.each(ways)("%o", async (resolution, head, answer) => {
    const { service } = await mount("away", { at: channelOf(BENTO) });
    await offered(letter());
    act(() => service.resolve(PENDING, resolution));
    const line = await endedLetter(head);
    expect(line.textContent).toContain("Posso rodar este comando?");
    expect(answerUnder(line)).toBe(answer);
    expect(within(line).getByRole("status").textContent).toContain(head);
    // The answers the owner was looking at are gone with it.
    expect(document.querySelectorAll(".letter")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Aprovar" })).toBeNull();
  });

  it("takes its answers away even when it left the list of ended ones, which an older service does not keep", async () => {
    const { service } = await mount("away", { at: channelOf(BENTO), version: 2 });
    const [ask] = scenario("away").requests as [BotRequest];
    await offered(letter("Pedido de Bento Preciso de uma decisão sua"));
    act(() => {
      service.resolve(PENDING, { by: "expired" });
      for (let i = 0; i < ENDED_HELD; i++) {
        service.ask({ ...ask, requestId: BotRequestId(`request-later-${i}`) });
        service.resolve(BotRequestId(`request-later-${i}`), { by: "expired" });
      }
    });
    await vi.waitFor(() => expect(document.querySelectorAll(".request-ended")).toHaveLength(ENDED_HELD));
    expect(screen.queryByText(t.request.loading)).toBeNull();
    expect(screen.queryByRole("button", { name: "Aprovar" })).toBeNull();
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
    const line = await endedLetter("Respondido", 3000);
    expect(answerUnder(line)).toBe("Aprovar");
    expect(line.textContent).toContain("Posso rodar este comando?");
    expect(line.compareDocumentPosition(screen.getByText("Enviado."))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(screen.getByText(/Os 212 testes passaram/).compareDocumentPosition(line) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // It is history: it takes no focus and is not read out as news.
    expect(line.querySelector("[role=status]")).toBeNull();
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
      service.post(DM, { kind: "routine", routineId: RoutineId("routine_1") }, "De uma rotina");
      service.post(DM, { kind: "person", personId: OWNER }, "Do dono");
    });
    const bubble = (text: string) => within(log).getByText(text).closest(".message");
    await within(log).findByText("Do dono");
    expect(bubble("Do dono")?.classList.contains("message-owner")).toBe(true);
    for (const [text, author] of [["De outra pessoa", "Outra pessoa"], ["Do Coral", "Coral"], ["De um tipo novo", "Autor desconhecido"], ["De uma rotina", "Autor desconhecido"]] as const) {
      expect(bubble(text)?.classList.contains("message-owner"), text).toBe(false);
      expect(bubble(text)?.querySelector("header:not(.visually-hidden)")?.textContent, text).toContain(author);
    }
  });

  it("reads a message out once, when the service says it is finished, and marks the log busy until then", async () => {
    const pass = byHand();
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
    await pass(ANNOUNCE_QUIET_MS + 1000);
    expect(live?.textContent).toBe("Bento: Um dois três.");
    expect(log.getAttribute("aria-busy")).toBe("false");
  });

  it("shows what a bot formatted without its marks while it comes, and reads it out the same way", async () => {
    const { service } = await mount("ordinary", { at: DM });
    await screen.findByText(/Estou de olho no CI/);
    const at = { messageId: MessageId("m-stream"), channelId: DM };
    act(() => void service.emit({ type: "messageCreated", message: writing("m-stream") }));
    let offset = 0;
    const shown = () => document.querySelector("[data-message=m-stream] :is(.message-text, .dots)")?.textContent;
    for (const [text, seen] of [["**", "Escrevendo…"], ["Pron", "Pron"], ["to*", "Pronto"], ["*:\n-", "Pronto:"], [" um", "Pronto:um"]] as const) {
      act(() => void service.emit({ type: "messageAppended", ...at, offset, text }));
      offset += text.length;
      await vi.waitFor(() => expect(shown()).toBe(seen));
    }
    act(() => void service.emit({ type: "messageFinished", ...at, length: offset }));
    await vi.waitFor(() => expect(document.querySelector("[aria-live=polite]")?.textContent).toBe("Bento: Pronto:\num"), { timeout: ANNOUNCE_QUIET_MS + 1000 });
  });

  it("shows the marks the owner typed, and formats only what a bot wrote", async () => {
    const { service } = await mount("away", { at: DM });
    act(() => {
      service.post(DM, { kind: "person", personId: OWNER }, "**dono** `x`");
      service.post(DM, bento, "**bot** [x](https://a.example/)", { state: "failed", failure: "silent" });
    });
    expect((await screen.findByText("**dono** `x`")).closest(".message-owner")).not.toBeNull();
    const [bold] = await screen.findAllByText("bot");
    expect(bold?.tagName).toBe("STRONG");
    // What the app says of the message is not part of what the bot wrote.
    const stopped = screen.getByText(/^O bot ficou tempo demais sem escrever|^Parou antes de terminar/);
    expect(stopped.closest(".message-text")).toBeNull();
    expect(stopped.closest(".balloon")).toBe(bold?.closest(".balloon"));
  });

  it("reads a new request out, and none that was there on arrival", async () => {
    const pass = byHand();
    const { service } = await mount("ordinary", { at: DM });
    await screen.findByText(/Estou de olho no CI/);
    const live = document.querySelector("[aria-live=polite]");
    const [ask] = scenario("away").requests as [BotRequest];
    act(() => service.ask(ask));
    await pass(ANNOUNCE_QUIET_MS + 1000);
    expect(live?.textContent).toBe(`Pedido de Bento. ${t.request.says("Bento")}: Posso enviar a correção de HEIC?`);
    cleanup();
    await mount("away", { at: DM });
    await screen.findByText(/Os 212 testes/);
    await pass(ANNOUNCE_QUIET_MS + 200);
    expect(document.querySelector("[aria-live=polite]")?.textContent).toBe("");
  });

  it("reads a new request out at once, however many messages keep coming", async () => {
    const pass = byHand();
    const { service } = await mount("ordinary", { at: DM });
    await screen.findByText(/Estou de olho no CI/);
    const [ask] = scenario("away").requests as [BotRequest];
    const read = () => document.querySelector("[aria-live=polite]")?.textContent;
    /** One more message, and less time than it takes to read it out. */
    const chatter = async () => {
      act(() => void service.post(DM, bento, "Mais uma."));
      await pass(ANNOUNCE_QUIET_MS / 5);
    };
    await chatter();
    await screen.findAllByText("Mais uma.");
    act(() => service.ask(ask));
    for (let i = 0; i < 3; i++) await chatter();
    expect(read()).toMatch(/^Pedido de Bento/);
    // The message that came meanwhile is still read, when they stop.
    await pass(ANNOUNCE_QUIET_MS + 1000);
    expect(read()).toBe("Bento: Mais uma.");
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
    expect((await screen.findByText(t.app.spaceFull)).closest("[role=log]")).not.toBeNull();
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
    await confirm(user, screen.getByRole("button", { name: "Descartar" }));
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

    it("no conversation that is not open", async () => {
      const { service } = await mount("away");
      expect(service.received("markRead")).toEqual([]);
      expect(service.received("readMessages")).toEqual([]);
    });
  });
});

describe("the connection, as the owner sees it", () => {
  it("asks for a new version of the page when the service no longer serves this one", async () => {
    setWidth(390);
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

  describe("a new version of the page", () => {
    type Mounted = Awaited<ReturnType<typeof mount>>;
    const reload = vi.fn();
    beforeEach(() => {
      reload.mockReset();
      const at = window.location;
      const watched = {
        get hash() {
          return at.hash;
        },
        set hash(to: string) {
          at.hash = to;
        },
        reload,
      };
      vi.stubGlobal("location", watched);
    });
    afterEach(() => void vi.unstubAllGlobals());
    const field = () => screen.findByRole("textbox", { name: "Mensagem para Bento" });
    const pressReload = async ({ service, user }: Mounted) => {
      act(() => {
        service.refuseNext("unsupportedVersion", "hello");
        service.dropConnections();
      });
      const button = await screen.findByRole("button", { name: "Recarregar" }, { timeout: 3000 });
      await user.click(button);
      return button.textContent;
    };

    it.each<[string, (m: Mounted) => Promise<void>, (s: MockService) => void]>([
      ["a message", async ({ user }) => user.type(await field(), "Ainda não enviei"), () => {}],
      ["a message in another conversation", async ({ user }) => {
        await user.type(await field(), "Ainda não enviei");
        await user.click(screen.getByRole("button", { name: "Voltar ao início" }));
      }, () => {}],
      ["a note", async ({ user }) => {
        await user.click(await within(letter()).findByRole("button", { name: "Negar com um recado" }));
        await user.type(within(letter()).getByRole("textbox"), "Espere o CI");
      }, () => {}],
      ["a message the service refused", async ({ user }) => {
        await user.type(await field(), "Texto recusado{Enter}");
        await screen.findByText(/^Não enviada/);
      }, (s) => s.refuseNext("invalid", "postMessage")],
    ])("asks before it throws away %s that was not sent", async (_, write, before) => {
      const mounted = await mount("away", { at: channelOf(BENTO), before });
      await write(mounted);
      expect(await pressReload(mounted)).toBe("Recarregar?");
      expect(reload).not.toHaveBeenCalled();
    });

    it("comes at one press when there is nothing to lose, also after something was written and erased", async () => {
      const mounted = await mount("away", { at: channelOf(BENTO) });
      await mounted.user.type(await field(), "Oi");
      await mounted.user.clear(await field());
      await pressReload(mounted);
      expect(reload).toHaveBeenCalledTimes(1);
    });
  });

  it("says why the service turns the page away", async () => {
    const reason = "tooManyConnections";
    setWidth(390);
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
    // In the line under the name, where it moves nothing.
    expect(screen.getByText("Sem conexão. Tentando de novo…").closest(".conversation")).not.toBeNull();
    expect(screen.getByText(/Os 212 testes passaram/)).toBeTruthy();
    await vi.waitFor(() => expect(screen.queryByText("Sem conexão. Tentando de novo…")).toBeNull(), { timeout: 3000 });
    expect(screen.getByText(/Os 212 testes passaram/)).toBeTruthy();
  });
});

describe("bot faces", () => {
  const faceIn = (element: HTMLElement) => element.querySelector("svg[data-state]");

  it("draws each bot in the state of its activity, hidden beside its name", async () => {
    await mount("away");
    expect(faceIn(row(/^Bento/))?.getAttribute("data-state")).toBe("awaitingApproval");
    expect(faceIn(row(/^Coral/))?.getAttribute("data-state")).toBe("working");
    expect(faceIn(row(/^Pipa/))?.getAttribute("data-state")).toBe("error");
    for (const face of document.querySelectorAll(".home svg[data-state]")) expect(face.getAttribute("aria-hidden")).toBe("true");
    expect(screen.queryAllByRole("img")).toEqual([]);
  });

  it("names an activity it does not know as an activity, never as idle", async () => {
    await mount("ordinary", { at: channelOf(CORAL), seed: (s) => ({ ...s, bots: s.bots.map((b) => ({ ...b, activity: { raw: "dancing" } })) }) });
    expect(document.querySelector(".conversation-header .situation")?.textContent).toBe("Em atividade");
    expect(faceIn(document.querySelector<HTMLElement>(".conversation-header") ?? document.body)?.getAttribute("data-state")).toBe("working");
  });

  it("shows each bot's face once in the list, in its own row", async () => {
    await mount("away");
    const faces = [...document.querySelectorAll("[data-rows] svg[data-state]")];
    expect(faces).toHaveLength(3);
    expect(new Set(faces.map((face) => face.closest("li"))).size).toBe(3);
  });

  it("opens the profile over the conversation below 1200 px, keeps the conversation inert, and closes back to identity", async () => {
    const { user } = await mount("away", { at: channelOf(BENTO) });
    await screen.findByText(/Os 212 testes passaram/);
    const identity = screen.getByRole("button", { name: /^Sobre Bento/ });
    await user.click(identity);
    expect(document.querySelector(".profile-over")).not.toBeNull();
    expect(document.querySelector(".conversation-body")?.hasAttribute("inert")).toBe(true);
    await user.click(screen.getByRole("button", { name: "Fechar perfil" }));
    expect(document.querySelector(".profile-over")).toBeNull();
    expect(document.querySelector(".conversation-body")?.hasAttribute("inert")).toBe(false);
  });

  it("shows a bot at the top only of its own conversation, and beside each of its lines in a channel, small", async () => {
    await mount("away", { at: channelOf(BENTO) });
    await screen.findByText(/Os 212 testes passaram/);
    expect(document.querySelectorAll(".conversation svg[data-state]")).toHaveLength(1);
    cleanup();
    await mount("requests", { at: TEAM });
    const line = (await screen.findByText("Vou combinar com a Pipa.")).closest<HTMLElement>(".message");
    expect(line?.querySelector("svg[data-state]")?.getAttribute("width")).toBe("36");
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
    await screen.findByRole("region", { name: "Precisam de você" });
    expect(held).toHaveBeenLastCalledWith(BENTO, "typing", false);
  });

  it("reacts to a message from the bot and to an answer the service accepted", async () => {
    const { service, played } = await mount("away", { wide: true, at: channelOf(BENTO) });
    act(() => void service.post(channelOf(CORAL), { kind: "bot", botId: CORAL }, "Pronto."));
    await vi.waitFor(() => expect(played).toHaveBeenCalledWith(CORAL, "hasNews"));
    await approveIn(letter());
    await vi.waitFor(() => expect(played).toHaveBeenCalledWith(BENTO, "approved"));
    expect(played.mock.calls.filter(([, reaction]) => reaction === "approved")).toHaveLength(1);
  });
});

describe("text a bot chooses", () => {
  it("shows in the list as its words on one line, without marks and with no link, and the owner's as typed", async () => {
    const { service } = await mount("ordinary");
    const [at, bot] = [channelOf(BENTO), { kind: "bot", botId: BENTO } as const];
    const hint = () => row(/Bento/).querySelector(".row-hint");
    act(() => void service.post(at, bot, "**Pronto**, veja [o PR](https://a.example/1):\n- `um`\n- dois\u2069\u202E"));
    await vi.waitFor(() => expect(hint()?.textContent).toBe("Pronto, veja o PR: um dois\u202E"));
    expect(hint()?.getAttribute("dir")).toBe("auto");
    expect(hint()?.querySelector("*")).toBeNull();
    act(() => void service.post(at, bot, `${"palavra ".repeat(24)}**impor${"tante".repeat(9)}**`));
    await vi.waitFor(() => expect(hint()?.textContent).toMatch(/^palavra .* impor(?:tante)*t?a?n?t?e?$/));
    act(() => void service.post(at, { kind: "person", personId: OWNER }, "**dono** `x`"));
    await vi.waitFor(() => expect(hint()?.textContent).toBe("Você: **dono** `x`"));
  });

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
    expect(screen.getByRole("region", { name: /^Pedido de Bot sem nome/ })).toBeTruthy();
  });

  it("shows what a bot does before its name, as the text it is, and the name alone without it", async () => {
    const doing = (job: string) => (s: MockSeed) => ({ ...s, bots: s.bots.map((b) => (b.botId === BENTO ? { ...b, job } : b)) });
    const { service } = await mount("away", { at: channelOf(BENTO), wide: true, seed: doing("<b>Convites</b>\u202E") });
    const log = screen.getByRole("log");
    await within(log).findByText(/Os 212 testes passaram/);
    const names = () => [...log.querySelectorAll(".message header")].map((head) => head.firstElementChild?.textContent);
    expect(screen.getByRole("heading", { level: 1, name: /Bento/ }).textContent).toBe("<b>Convites</b> Bento");
    expect(new Set(names())).toEqual(new Set(["<b>Convites</b> Bento"]));
    expect(screen.getByRole("complementary", { name: "Sobre <b>Convites</b>, Bento" })).toBeTruthy();
    expect(document.querySelector(".letter-from")?.textContent).toBe("Pedido de <b>Convites</b> Bento");
    expect(row(/Bento/).querySelector(".row-name")?.textContent).toBe("<b>Convites</b> Bento");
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
    await mount("away", { wide: true, at: channelOf(BENTO), seed: (s) => ({ ...s, requests: [request("request-big", BENTO, Timestamp("2026-12-21T10:00:00Z"), { kind: "changeFiles", files })] }) });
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
