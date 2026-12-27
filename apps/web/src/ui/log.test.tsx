// What a long conversation costs, counted rather than timed: the live faces' engines, their entries
// in the animation loop, their visibility observers and their reaction listeners stay as many
// whatever the length of the log, and a piece of a message renders the last message again, no other.
import { ApprovalToken, BotId, BotRequestId, ChannelId, ClaimedSummary, FilePath, MessageId, PersonId, Timestamp, type BotRequest, type Channel, type Message } from "@foldbots/client-contract";
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
// The package does not export its engine; its prototype is where every face's frame is computed.
import { FoldieEngine } from "../../../../packages/foldies/src/engine.ts";
import { FoldClient } from "../core/client.ts";
import { initialState, received, type ClientState } from "../core/model.ts";
import { ClientContext } from "./client-context.ts";
import { Conversation } from "./Conversation.tsx";
import { BotReactionsContext, botReactions } from "./reactions.ts";

const page = vi.hoisted(() => {
  const observed = new Set<Element>();
  // The package's loop watches each live face's visibility. jsdom has no IntersectionObserver.
  globalThis.IntersectionObserver = class {
    observe(el: Element) {
      observed.add(el);
    }
    unobserve(el: Element) {
      observed.delete(el);
    }
    disconnect() {}
  } as unknown as typeof IntersectionObserver;
  return { observed, said: [] as string[], exact: [] as string[] };
});

// Every text a message shows goes through Said: what it renders is what was rendered again.
vi.mock("./text.tsx", async (importOriginal) => {
  const real = await importOriginal<typeof import("./text.tsx")>();
  return {
    ...real,
    Said: (props: Parameters<typeof real.Said>[0]) => {
      if (typeof props.children === "string") page.said.push(props.children);
      return real.Said(props);
    },
    Exact: (props: Parameters<typeof real.Exact>[0]) => {
      page.exact.push(props.children);
      return real.Exact(props);
    },
  };
});

const NILO = BotId("bot-nilo");
const DM = ChannelId("nilo-dm");

/** A channel with the bot and another, where every line has its writer's face beside it. */
const CHANNEL = { name: "versão", botIds: [NILO, BotId("bot-lola")] };

function withMessages(n: number, over: Partial<Channel> = {}): ClientState {
  const messages = Array.from({ length: n }, (_, i): Message => ({
    messageId: MessageId(`m-${i}`),
    channelId: DM,
    author: { kind: "bot", botId: NILO },
    sentAt: Timestamp("2026-12-21T10:00:00Z"),
    text: `linha ${i}`,
    attachments: [],
    state: i === n - 1 ? "writing" : "complete",
  }));
  const look = { shape: "cat", color: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" } as const;
  return {
    ...initialState,
    status: "live",
    space: { name: "Lume" },
    owner: PersonId("person-me"),
    position: 1n,
    bots: [{ botId: NILO, name: "Nilo", role: "", look, activity: "working", pinned: false }],
    channels: [{ channelId: DM, name: null, botIds: [NILO], unread: 0, readUpTo: null, lastMessage: null, ...over }],
    histories: new Map([[DM, { messages, hasOlder: false }]]),
  };
}

/** The same state after one more piece of its last message. */
function withPiece(state: ClientState, text: string): ClientState {
  const last = state.histories.get(DM)?.messages.at(-1);
  if (last === undefined) throw new Error("no message to write into");
  const seq = (state.position ?? 0n) + 1n;
  return received(state, { seq, at: last.sentAt, event: { type: "messageAppended", messageId: last.messageId, channelId: DM, offset: last.text.length, text } });
}

let ticks: { mock: { calls: unknown[] }; mockClear(): void };
beforeEach(() => {
  // Frames never run here: every tick counted is a face computing its first frame.
  vi.stubGlobal("requestAnimationFrame", () => 1);
  vi.stubGlobal("cancelAnimationFrame", () => {});
  ticks = vi.spyOn(FoldieEngine.prototype, "tick");
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** A client never started: the log only reads the state it is given. */
const idle = new FoldClient({ connect: () => new Promise(() => {}) });

function show(state: ClientState, wide = false) {
  const reactions = botReactions();
  let listening = 0;
  const subscribe = reactions.subscribe.bind(reactions);
  reactions.subscribe = (botId, listener) => {
    listening++;
    const stop = subscribe(botId, listener);
    return () => {
      listening--;
      stop();
    };
  };
  const view = (s: ClientState) => (
    <ClientContext value={idle}>
      <BotReactionsContext value={reactions}>
        <Conversation state={s} channelId={DM} wide={wide} onPreviewHome={() => {}} onBack={() => {}} />
      </BotReactionsContext>
    </ClientContext>
  );
  const { container, rerender } = render(view(state));
  return { container, listening: () => listening, update: (s: ClientState) => act(() => rerender(view(s))) };
}

function cost(n: number, over: Partial<Channel> = {}) {
  ticks.mockClear();
  const { container, listening } = show(withMessages(n, over));
  const counted = { frames: ticks.mock.calls.length, observed: page.observed.size, listening: listening() };
  const faces = container.querySelectorAll("[role=log] svg[data-state]").length;
  cleanup();
  return { counted, faces };
}

describe("a long conversation", () => {
  it("runs as many engines, loop entries, observers and listeners with 400 bot messages as with 10", () => {
    // A state's still frame is computed once, ever: the first show pays it.
    cost(10, CHANNEL);
    const few = cost(10, CHANNEL);
    const many = cost(400, CHANNEL);
    expect(few.faces).toBe(10);
    expect(many.faces).toBe(400);
    expect(many.counted).toEqual(few.counted);
    // In the bot's own conversation its face is at the top alone.
    expect(cost(400)).toEqual({ counted: cost(10).counted, faces: 0 });
    // It renders over 800 messages and counts, not times: a busy machine takes more than the usual five seconds.
  }, 60_000);

  it("renders only the last message again when a piece of it arrives", () => {
    const state = withMessages(60);
    const { update } = show(state);
    page.said.length = 0;
    update(withPiece(state, " e mais"));
    expect(page.said.filter((text) => text.startsWith("linha "))).toEqual(["linha 59 e mais"]);
  });

  it("goes over a request's paths once per read, not once per piece of a message", () => {
    const paths = Array.from({ length: 80 }, (_, i) => FilePath(`${i}/${"p".repeat(4000)}`));
    const requestId = BotRequestId("request-1");
    const summary = { requestId, botId: NILO, channelId: DM, openedAt: Timestamp("2026-12-21T10:00:00Z"), title: "Posso ler?", summary: ClaimedSummary("Posso?") };
    const request: BotRequest = { ...summary, machine: "torre", reason: null, detail: { kind: "readFiles", paths }, approvals: ["approveOnce"], refusals: ["deny"] };
    const read = (state: ClientState, token: string): ClientState => ({ ...state, details: new Map([[requestId, { request: { ...request }, approvalToken: ApprovalToken(token) }]]) });
    let state = read({ ...withMessages(3), requests: [summary] }, "token-of-the-first-read-1");
    page.exact.length = 0;
    const { update } = show(state, true);
    expect(page.exact).toHaveLength(80);
    for (let i = 0; i < 20; i++) update((state = withPiece(state, " e mais")));
    expect(page.exact).toHaveLength(80);
    update(read(state, "token-of-the-second-read-2"));
    expect(page.exact).toHaveLength(160);
  });

  it("stays at its end when its text grows by itself, as when a font arrives", () => {
    const watched = new Map<Element, () => void>();
    vi.stubGlobal("ResizeObserver", class {
      readonly #changed: () => void;
      constructor(changed: () => void) {
        this.#changed = changed;
      }
      observe(el: Element) {
        watched.set(el, this.#changed);
      }
      disconnect() {}
    });
    const height = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(1000);
    const { container } = show(withMessages(3));
    const log = container.querySelector("[role=log]");
    const text = container.querySelector("[data-message]")?.parentElement;
    if (!log || !text) throw new Error("no log");
    height.mockReturnValue(1200);
    fireEvent.scroll(log); // the browser's word on the app's own scroll comes after the text grew
    watched.get(text)?.();
    expect(log.scrollTop).toBe(1200);
  });

  it("follows its end, and leaves the owner where they scrolled", () => {
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(1000);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(300);
    let state = withMessages(20);
    const { container, update } = show(state);
    const log = container.querySelector("[role=log]");
    if (log === null) throw new Error("no log");
    const more = () => {
      state = withPiece(state, " e mais");
      update(state);
    };
    more();
    expect(log.scrollTop).toBe(1000);
    log.scrollTop = 200;
    fireEvent.scroll(log);
    more();
    expect(log.scrollTop).toBe(200);
    more();
    expect(log.scrollTop).toBe(200);
  });

  describe("with a request that is still being read", () => {
    const requestId = BotRequestId("request-late");
    const summary = { requestId, botId: NILO, channelId: DM, openedAt: Timestamp("2026-12-21T10:01:00Z"), title: "Posso ler?", summary: ClaimedSummary("Posso?") };
    const request: BotRequest = { ...summary, machine: "torre", reason: null, detail: { kind: "readFiles", paths: [FilePath("a")] }, approvals: ["approveOnce"], refusals: ["deny"] };
    const asked: ClientState = { ...withMessages(4), requests: [summary] };
    const read: ClientState = { ...asked, details: new Map([[requestId, { request, approvalToken: ApprovalToken("token-of-the-first-read-1") }]]) };
    const opens = () => {
      const height = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(840);
      vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(179);
      const { container, update } = show(asked);
      const log = container.querySelector("[role=log]");
      if (log === null) throw new Error("no log");
      expect(log.scrollTop).toBe(840);
      return { height, log, update };
    };

    it("stays at its end when the browser takes some of it back as a font arrives, in the frame in which the request was read", () => {
      const { height, log, update } = opens();
      log.scrollTop = 639; // of 818 px, for a moment
      height.mockReturnValue(1358);
      update(read);
      expect(log.scrollTop).toBe(1358);
    });

    it("stays at its end also when the browser tells of that scroll before the letter is measured", () => {
      const { height, log, update } = opens();
      const letter = log.querySelector("[data-asks]");
      if (letter === null) throw new Error("no letter");
      log.scrollTop = 639;
      height.mockReturnValue(1358);
      // The letter grows by itself: its answers are there, and the log is not told yet.
      const answers = document.createElement("div");
      answers.className = "answers";
      letter.append(answers);
      const box = (top: number, bottom: number) => ({ top, bottom, left: 0, right: 0, width: 0, height: bottom - top, x: 0, y: top, toJSON: () => null });
      vi.spyOn(log, "getBoundingClientRect").mockReturnValue(box(0, 179));
      vi.spyOn(letter, "getBoundingClientRect").mockReturnValue(box(10, 863));
      fireEvent.scroll(log);
      answers.remove();
      update(read);
      expect(log.scrollTop).toBe(1358);
    });

    it("leaves the owner where they scrolled meanwhile", () => {
      const { height, log, update } = opens();
      log.scrollTop = 200;
      fireEvent.scroll(log);
      height.mockReturnValue(1358);
      update(read);
      expect(log.scrollTop).toBe(200);
    });
  });
});
