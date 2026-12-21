// What a long conversation costs, counted rather than timed: the live faces' engines, their entries
// in the animation loop, their visibility observers and their reaction listeners stay as many
// whatever the length of the log, and a streamed delta renders the last message again, no other.
import { BotId, ChannelId, MessageId, PersonId, Timestamp } from "@foldbots/client-contract";
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
// The package does not export its engine; its prototype is where every face's frame is computed.
import { FoldieEngine } from "../../../../packages/foldies/src/engine.ts";
import { FoldClient } from "../core/client.ts";
import type { TimedMessage } from "../core/gaps.ts";
import { initialState, type ClientState } from "../core/state.ts";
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
  return { observed, said: [] as string[] };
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
  };
});

const NILO = BotId("bot-nilo");
const DM = ChannelId("nilo-dm");

function withMessages(n: number): ClientState {
  const messages = Array.from({ length: n }, (_, i): TimedMessage => ({
    seq: BigInt(i + 1),
    at: Timestamp("2026-12-21T10:00:00Z"),
    message: { type: "messageAdded", messageId: MessageId(`m-${i}`), channelId: DM, author: { kind: "bot", botId: NILO }, text: `linha ${i}`, attachments: [], editedAt: null, reactions: {} },
  }));
  return {
    ...initialState,
    status: "live",
    space: { name: "Lume" },
    owner: PersonId("person-me"),
    seq: BigInt(n),
    bots: [{ botId: NILO, name: "Nilo", role: "", color: "peach", activity: "working", pinned: false }],
    channels: [{ channelId: DM, botId: NILO, unread: 0 }],
    messages: new Map([[DM, messages]]),
  };
}

/** The same state after one streamed delta to its last message. */
function withDelta(state: ClientState, delta: string): ClientState {
  const list = [...(state.messages.get(DM) ?? [])];
  const last = list.at(-1);
  if (last === undefined) throw new Error("no message to stream into");
  list[list.length - 1] = { ...last, message: { ...last.message, text: last.message.text + delta } };
  return { ...state, seq: state.seq + 1n, messages: new Map([[DM, list]]) };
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

function show(state: ClientState) {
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
        <Conversation state={s} channelId={DM} wide={false} onBack={() => {}} />
      </BotReactionsContext>
    </ClientContext>
  );
  const { container, rerender } = render(view(state));
  return { container, listening: () => listening, update: (s: ClientState) => act(() => rerender(view(s))) };
}

function cost(n: number) {
  ticks.mockClear();
  const { container, listening } = show(withMessages(n));
  const counted = { frames: ticks.mock.calls.length, observed: page.observed.size, listening: listening() };
  const faces = container.querySelectorAll("[role=log] svg[data-state]").length;
  cleanup();
  return { counted, faces };
}

describe("a long conversation", () => {
  it("runs as many engines, loop entries, observers and listeners with 400 bot messages as with 10", () => {
    // A state's still frame is computed once, ever: the first show pays it.
    cost(10);
    const few = cost(10);
    const many = cost(400);
    expect(few.faces).toBe(10);
    expect(many.faces).toBe(400);
    expect(many.counted).toEqual(few.counted);
  });

  it("renders only the last message again when a delta streams into it", () => {
    const state = withMessages(60);
    const { update } = show(state);
    page.said.length = 0;
    update(withDelta(state, " e mais"));
    expect(page.said.filter((text) => text.startsWith("linha "))).toEqual(["linha 59 e mais"]);
  });
});
