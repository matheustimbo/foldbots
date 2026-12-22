// The face moves only as the package moves it: still under reduced motion, no frame while the tab
// is hidden. The package's own loop runs here on a hand-driven animation frame.
import { BotId, type Bot, type BotActivity, type ChannelId } from "@foldbots/client-contract";
import { act, cleanup, render, screen } from "@testing-library/react";
import { useEffect, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BENTO, RELEASE, channelOf, scenario } from "../../mock/scenario.ts";
import { MockService } from "../../mock/service.ts";
import { FoldClient } from "../core/client.ts";
import css from "../theme/app.css?raw";
import { App } from "./App.tsx";
import { Avatar } from "./Avatar.tsx";
import { ClientContext } from "./client-context.ts";
import { BotReactionsContext, botReactions } from "./reactions.ts";

const NILO = BotId("bot-nilo");
const LOLA = BotId("bot-lola");
const nilo: Bot = {
  botId: NILO,
  name: "Nilo",
  role: "",
  look: { shape: "cat", color: "peach", eyes: "sparkle", mouth: "double", cheek: "freckles", temperament: "calm" },
  pinned: false,
  activity: "working",
};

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

function face(activity: BotActivity = "working") {
  const reactions = botReactions();
  const { container } = render(
    <BotReactionsContext value={reactions}>
      <Avatar bot={{ ...nilo, activity }} size={48} />
    </BotReactionsContext>,
  );
  const svg = container.querySelector("svg");
  if (svg === null) throw new Error("no face drawn");
  return { svg, reactions, painted: () => svg.innerHTML };
}

describe("a bot's face", () => {
  it("is the package's face in the state of the bot's activity, hidden beside the bot's name", () => {
    for (const activity of ["idle", "thinking", "working", "writing", "awaitingApproval", "asking", "done", "paused", "error", "rateLimited"] satisfies BotActivity[]) {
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

  it("holds still under reduced motion", () => {
    reduce = true;
    const { painted } = face();
    const before = painted();
    runFrames(120);
    expect(painted()).toBe(before);
  });

  it("holds still under reduced motion while the app around it renders again on its own", () => {
    reduce = true;
    let renders = 0;
    // A wrapper that renders again on every frame, as a parent fed by a stream does.
    function Restless() {
      const [frame, setFrame] = useState(0);
      useEffect(() => {
        const id = requestAnimationFrame(() => setFrame(frame + 1));
        return () => cancelAnimationFrame(id);
      }, [frame]);
      renders++;
      return (
        <div data-frame={frame}>
          <Avatar bot={nilo} size={48} />
        </div>
      );
    }
    const { container } = render(<Restless />);
    const painted = () => container.querySelector("svg")?.innerHTML;
    const before = painted();
    runFrames(60);
    expect(renders).toBeGreaterThan(50);
    expect(painted()).toBe(before);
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

describe("the app around every face", () => {
  it("neither animates nor transitions under reduced motion, at any ancestor of any face", async () => {
    reduce = true;
    const style = document.createElement("style");
    style.textContent = css;
    document.head.append(style);
    try {
      // The list, a conversation, a channel, and the bots that stand beside the list.
      const screens: [width: number, at: ChannelId | null, faces: number][] = [
        [1440, channelOf(BENTO), 11],
        [1440, RELEASE, 20],
        [1024, null, 15],
        [390, RELEASE, 7],
        [390, null, 12],
      ];
      for (const [width, at, count] of screens) {
        await showApp(width, at);
        const faces = [...document.querySelectorAll("svg[data-state]")];
        expect(faces.length, `${width} ${at ?? "home"}`).toBeGreaterThan(count);
        const moving = faces.flatMap((svg) => ancestors(svg).flatMap((el) => motionUnderReducedMotion(el).map((d) => `${describe_(el)} ${d}`)));
        expect([...new Set(moving)], `${width} ${at ?? "home"}`).toEqual([]);
        cleanup();
      }
    } finally {
      style.remove();
    }
  }, 30_000); // five whole screens: 4 s alone, and more on a loaded machine

  it("sees an ancestor that moves", () => {
    const style = document.createElement("style");
    style.textContent = `${css}\n.moving { animation: drift 1s !important; } @media (prefers-reduced-motion: no-preference) { .calm { transition: opacity 1s; } }`;
    document.head.append(style);
    try {
      const { container } = render(
        <div className="dots">
          <i className="calm">
            <div className="moving" style={{ transition: "transform 1s" }}>
              <Avatar bot={nilo} size={48} />
            </div>
          </i>
        </div>,
      );
      const svg = container.querySelector("svg");
      if (svg === null) throw new Error("no face drawn");
      const moving = ancestors(svg).flatMap((el) => motionUnderReducedMotion(el).map((d) => `${describe_(el)} ${d}`));
      // The app's reduced-motion rule stops the dot and the inline transition; it cannot stop an !important animation.
      expect(moving).toEqual(["div.moving animation-name: drift !important"]);
    } finally {
      style.remove();
    }
  });
});

async function showApp(width: number, at: ChannelId | null) {
  window.location.hash = at === null ? "" : `#/c/${at}`;
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("min-width") ? width >= Number(/\d+/.exec(query)?.[0]) : query.includes("reduce") && reduce,
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
  const service = new MockService(scenario("busy"), { schedule: () => {} });
  const client = new FoldClient(service.transport);
  client.start();
  render(
    <ClientContext value={client}>
      <App />
    </ClientContext>,
  );
  await screen.findAllByRole("heading", { level: 1 });
  if (at !== null) await vi.waitFor(() => expect(document.querySelector("[data-message]")).not.toBeNull());
}

const ancestors = (el: Element): Element[] => (el.parentElement ? [el.parentElement, ...ancestors(el.parentElement)] : []);
const describe_ = (el: Element) => `${el.tagName.toLowerCase()}${[...el.classList].map((c) => `.${c}`).join("")}`;

interface Declaration {
  readonly group: "animation" | "transition";
  readonly text: string;
  readonly important: boolean;
  readonly none: boolean;
}

/** Whether a media query holds with reduced motion asked for, at any width. */
const holdsReduced = (media: string) => !/prefers-reduced-motion:\s*no-preference/.test(media);

/** Every style rule of the page with whether it applies under reduced motion. */
function styleRules(): { rule: CSSStyleRule; active: boolean }[] {
  const out: { rule: CSSStyleRule; active: boolean }[] = [];
  const walk = (rules: CSSRuleList, active: boolean) => {
    for (const rule of rules) {
      if (rule instanceof CSSStyleRule) out.push({ rule, active });
      else if (rule instanceof CSSMediaRule) walk(rule.cssRules, active && holdsReduced(rule.media.mediaText));
      else if ("cssRules" in rule) walk((rule as CSSGroupingRule).cssRules, active);
    }
  };
  for (const sheet of document.styleSheets) walk(sheet.cssRules, true);
  return out;
}

/** A selector list's parts, split at top-level commas. */
function selectorParts(list: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < list.length; i++) {
    if (list[i] === "(") depth++;
    else if (list[i] === ")") depth--;
    else if (list[i] === "," && depth === 0) {
      parts.push(list.slice(start, i).trim());
      start = i + 1;
    }
  }
  parts.push(list.slice(start).trim());
  return parts;
}

/** What decides whether an element moves: the animation's name, and the transition's duration or properties. */
const decisive: Record<string, Declaration["group"]> = {
  animation: "animation",
  "animation-name": "animation",
  transition: "transition",
  "transition-duration": "transition",
  "transition-property": "transition",
};

function declarations(style: CSSStyleDeclaration): Declaration[] {
  return [...style].flatMap((property) => {
    const group = decisive[property];
    if (group === undefined) return [];
    const value = style.getPropertyValue(property).trim();
    const important = style.getPropertyPriority(property) === "important";
    return [{ group, text: `${property}: ${value}${important ? " !important" : ""}`, important, none: /^(none|0m?s(\s*,\s*0m?s)*)$/.test(value) }];
  });
}

/**
 * The animations and transitions that still apply to an element with reduced motion asked for: its
 * own style and every rule of the page that matches it, where a "none" marked important stops the
 * rest of its kind unless another important one moves.
 */
function motionUnderReducedMotion(el: Element): string[] {
  const found = [...declarations((el as HTMLElement).style)];
  for (const { rule, active } of styleRules()) {
    if (!active) continue;
    const matches = selectorParts(rule.selectorText).some((part) => !part.includes("::") && el.matches(part));
    if (matches) found.push(...declarations(rule.style));
  }
  return (["animation", "transition"] as const).flatMap((group) => {
    const mine = found.filter((d) => d.group === group);
    const stopped = mine.some((d) => d.important && d.none);
    return mine.filter((d) => !d.none && (!stopped || d.important)).map((d) => d.text);
  });
}
