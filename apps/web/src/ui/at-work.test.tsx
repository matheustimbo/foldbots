// The line under the last message while the bot is at work and no answer of it is coming in yet.
import { BotId, ChannelId, MessageId, PersonId, Timestamp, type Bot, type Message } from "@foldbots/client-contract";
import { cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FoldClient } from "../core/client.ts";
import { initialState, type ClientState } from "../core/model.ts";
import { ClientContext } from "./client-context.ts";
import { Conversation } from "./Conversation.tsx";

vi.hoisted(() => {
  globalThis.IntersectionObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof IntersectionObserver;
});

const NILO = BotId("bot-nilo");
const DM = ChannelId("nilo-dm");

const message = (id: string, from: "owner" | "bot", at: string, over: Partial<Message> = {}): Message => ({
  messageId: MessageId(id),
  channelId: DM,
  author: from === "owner" ? { kind: "person", personId: PersonId("person-me") } : { kind: "bot", botId: NILO },
  sentAt: Timestamp(at),
  text: id,
  attachments: [],
  state: "complete",
  ...over,
});

const asked = message("pergunta", "owner", "2026-12-21T10:00:00Z");

function state(bot: Partial<Bot> = {}, messages: readonly Message[] = [asked], over: Partial<ClientState> = {}): ClientState {
  const look = { shape: "cat", color: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" } as const;
  return {
    ...initialState,
    status: "live",
    space: { name: "Lume" },
    owner: PersonId("person-me"),
    position: 1n,
    bots: [{ botId: NILO, name: "Nilo", role: "", look, activity: "working", pinned: false, ...bot }],
    channels: [{ channelId: DM, name: null, botIds: [NILO], unread: 0, readUpTo: null, lastMessage: null }],
    histories: new Map([[DM, { messages, hasOlder: false }]]),
    ...over,
  };
}

const idle = new FoldClient({ connect: () => new Promise(() => {}) });

/** What the line says, or null when there is none. */
function says(shown: ClientState): string | null {
  const { container } = render(
    <ClientContext value={idle}>
      <Conversation state={shown} channelId={DM} wide={false} onPreviewHome={() => {}} onBack={() => {}} />
    </ClientContext>,
  );
  const line = container.querySelector("[role=log] .bot-at-work");
  const text = line?.textContent ?? null;
  cleanup();
  return text;
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-21T10:02:05Z"));
  vi.stubGlobal("requestAnimationFrame", () => 1);
  vi.stubGlobal("cancelAnimationFrame", () => {});
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("a bot at work", () => {
  it("says what it does, and since how long the owner waits", () => {
    expect(says(state({ activity: "thinking" }))).toBe("Pensando· há 2 min");
    expect(says(state({ activity: "working" }))).toBe("Trabalhando· há 2 min");
    expect(says(state({ activity: "writing" }))).toBe("Escrevendo· há 2 min");
    expect(says(state({ activity: { raw: "dreaming" } }))).toBe("Em atividade· há 2 min");
  });

  it("says no time in the first minute, nor with no message to count from", () => {
    expect(says(state({}, [message("agora", "owner", "2026-12-21T10:02:00Z")]))).toBe("Trabalhando");
    expect(says(state({}, [message("oi", "bot", "2026-12-21T10:00:00Z")]))).toBe("Trabalhando");
  });

  it("counts from what the owner said, not from what the bot said since", () => {
    expect(says(state({}, [asked, message("um momento", "bot", "2026-12-21T10:01:50Z")]))).toBe("Trabalhando· há 2 min");
  });

  it("is not there when an answer is coming in, in its own balloon", () => {
    expect(says(state({ activity: "writing" }, [asked, message("resposta", "bot", "2026-12-21T10:02:00Z", { state: "writing" })]))).toBeNull();
  });

  it("is not there when the bot does nothing, or waits for the owner", () => {
    for (const activity of ["idle", "awaitingApproval", "asking", "done", "paused", "error", "rateLimited"] as const) {
      expect(says(state({ activity })), activity).toBeNull();
    }
    expect(says(state({ paused: true }))).toBeNull();
  });

  it("is not there when what is known of the bot may be old", () => {
    expect(says(state({}, [asked], { status: "connecting" }))).toBeNull();
    expect(says(state({}, [asked], { computerAway: true }))).toBeNull();
  });
});
