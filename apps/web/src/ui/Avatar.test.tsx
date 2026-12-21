// The face moves only as the package moves it: still under reduced motion, no frame while the tab
// is hidden. The package's own loop runs here on a hand-driven animation frame.
import { BotId } from "@foldbots/client-contract";
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { BotActivity } from "../core/gaps.ts";
import css from "../theme/app.css?raw";
import { Avatar } from "./Avatar.tsx";
import { BotReactionsContext, botReactions } from "./reactions.ts";

const NILO = BotId("bot-nilo");
const LOLA = BotId("bot-lola");

let reduce = false;
let visibility: DocumentVisibilityState = "visible";
const frames = new Map<number, FrameRequestCallback>();
let nextFrame = 1;

beforeEach(() => {
  reduce = false;
  visibility = "visible";
  vi.stubGlobal("matchMedia", (query: string) => ({
    get matches() {
      return query.includes("reduce") && reduce;
    },
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    frames.set(nextFrame, callback);
    return nextFrame++;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => frames.delete(id));
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => visibility });
});
afterEach(() => {
  cleanup();
  frames.clear();
  vi.unstubAllGlobals();
});

/** Runs `count` animation frames 16 ms apart, as the browser would. */
function runFrames(count: number) {
  for (let i = 0; i < count; i++) {
    const due = [...frames.values()];
    frames.clear();
    act(() => {
      for (const callback of due) callback(performance.now() + i * 16);
    });
  }
}

function face(activity: BotActivity = "working", botId = NILO) {
  const reactions = botReactions();
  const { container } = render(
    <BotReactionsContext value={reactions}>
      <Avatar botId={botId} name="Nilo" color="peach" activity={activity} size={48} />
    </BotReactionsContext>,
  );
  const svg = container.querySelector("svg");
  if (svg === null) throw new Error("no face drawn");
  return { svg, reactions, painted: () => svg.innerHTML };
}

describe("a bot's face", () => {
  it("is the package's face in the state of the bot's activity, hidden beside the bot's name", () => {
    for (const activity of ["idle", "working", "awaitingApproval", "asking", "done", "paused", "error", "rateLimited"] satisfies BotActivity[]) {
      const { svg } = face(activity);
      expect(svg.getAttribute("data-state")).toBe(activity);
      expect(svg.getAttribute("width")).toBe("48");
      expect(svg.getAttribute("aria-hidden")).toBe("true");
      cleanup();
    }
  });

  it("keeps the page scrollable under a finger", () => {
    expect(face().svg.style.touchAction).not.toBe("none");
  });

  it("moves when motion is allowed", () => {
    const { painted } = face();
    const before = painted();
    runFrames(120);
    expect(painted()).not.toBe(before);
  });

  it("holds still under reduced motion, with nothing of the app's own animating it", () => {
    reduce = true;
    const { svg, painted } = face();
    const before = painted();
    runFrames(120);
    expect(painted()).toBe(before);
    // The face is the package's element itself, and the app's stylesheet animates no face.
    expect(svg.parentElement?.tagName).toBe("DIV");
    const faceRules = [...css.matchAll(/([^{}]*(?:avatar|activity-strip)[^{}]*)\{([^}]*)\}/g)];
    expect(faceRules.length).toBeGreaterThan(0);
    for (const [, selector, body] of faceRules) expect(body, selector).not.toMatch(/animation|transition/);
  });

  it("asks for no frame while the tab is hidden, and moves again when it shows", () => {
    visibility = "hidden";
    document.dispatchEvent(new Event("visibilitychange"));
    const { svg, reactions } = face();
    act(() => reactions.play(NILO, "approved"));
    svg.dispatchEvent(new PointerEvent("pointerenter"));
    expect(frames.size).toBe(0);
    visibility = "visible";
    act(() => void document.dispatchEvent(new Event("visibilitychange")));
    expect(frames.size).toBe(1);
  });

  it("plays a reaction meant for its bot, and none meant for another", () => {
    reduce = true;
    const { reactions, painted } = face();
    const still = painted();
    act(() => reactions.play(LOLA, "approved"));
    runFrames(10);
    expect(painted()).toBe(still);
    act(() => reactions.play(NILO, "approved"));
    runFrames(10);
    expect(painted()).not.toBe(still);
  });
});
