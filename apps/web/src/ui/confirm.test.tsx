import { act, cleanup, createEvent, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ANSWER_GUARD_MS } from "../core/client.ts";
import { Confirm } from "./Confirm.tsx";
import { ASKS_MS } from "./confirming.ts";
import { GuardContext } from "./lock.ts";

afterEach(() => {
  cleanup();
  fireEvent.blur(window); // a key that is held does not go on into the next test
  // Nor does a finger that is down: one from a test whose clock was ahead would lend its time to the next one's press.
  for (const pointerId of [0, 1, 2, 3]) window.dispatchEvent(new PointerEvent("pointercancel", { pointerId }));
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** The least time between the two presses, in these tests. */
const LEAST = 150;
const wait = (ms: number) => act(() => new Promise((done) => setTimeout(done, ms)));
/** Until a press counts: how long the screen takes to draw is the machine's to say. A test has five seconds: the first wait of one ends before that, and says what did not come. */
const later = () => waitFor(() => { expect(button().dataset.asking).toBe("ready"); }, { timeout: 4000 });

const done = vi.fn();
const place = { low: 0 };
beforeEach(() => {
  done.mockReset();
  place.low = 0;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(() => new DOMRect(10, 100 + place.low, 200, 46));
});

const tree = (of: string, { ms = LEAST, key = "", outer = () => {} } = {}) => (
  <GuardContext value={ms}>
    <div tabIndex={-1} data-testid="around" onKeyDown={outer}>
      <Confirm key={key} className="answer" of={of} says="Negar" does="O bot segue sem isso." onConfirm={done} />
      <button type="button">Outro</button>
      <textarea />
    </div>
  </GuardContext>
);
const mount = (how?: Parameters<typeof tree>[1]) => ({ user: userEvent.setup(), ...render(tree("a request", how)) });
/** On a clock that only the test moves: what is about presses too close to each other cannot have a machine that comes between them. */
const still = () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame", "performance"] });
  const advanceTimers = (ms: number) => void vi.advanceTimersByTime(ms);
  vi.stubGlobal("jest", { advanceTimersByTime: advanceTimers }); // Testing Library waits on a fake clock only when it finds this
  vi.spyOn(Event.prototype, "timeStamp", "get").mockImplementation(() => performance.now());
  mount();
  return { user: userEvent.setup({ advanceTimers }), pass: (ms: number) => act(() => { advanceTimers(ms); }) };
};
/** As WebKit does: a button that is pressed gets no focus, and what is around it does, or nothing. */
const safari = (e: MouseEvent) => {
  const pressed = e.target instanceof Element && e.target.closest("button");
  if (pressed === false || pressed === null || e.defaultPrevented) return;
  e.preventDefault();
  screen.getByTestId("around").focus();
};
const button = () => screen.getByRole("button", { name: /^Negar/ });
const asks = () => button().textContent === "Negar?";

const ways = [
  ["a pointer", (user: ReturnType<typeof userEvent.setup>) => user.click(button())],
  ["Enter", (user: ReturnType<typeof userEvent.setup>) => (button().focus(), user.keyboard("{Enter}"))],
  ["Space", (user: ReturnType<typeof userEvent.setup>) => (button().focus(), user.keyboard(" "))],
] as const;

describe.each(ways)("what cannot be taken back, by %s", (_, press) => {
  it("only asks at the first press, in the same control, and says so aloud", async () => {
    const { user } = mount();
    const was = button();
    await press(user);
    expect(done).not.toHaveBeenCalled();
    expect(asks()).toBe(true);
    expect(button()).toBe(was);
    expect(screen.getByRole("status").textContent).toBe("Confirma mais uma vez. O bot segue sem isso.");
  });

  it("is done at the second, a moment later, once", async () => {
    const { user } = mount();
    await press(user);
    await later();
    await press(user);
    expect(done).toHaveBeenCalledTimes(1);
    expect(asks()).toBe(false);
    await wait(LEAST + 40);
    await press(user);
    expect(done).toHaveBeenCalledTimes(1);
  });

  it("is not done by presses that come one right after another, however many", async () => {
    const { user, pass } = still();
    for (let i = 0; i < 6; i++) {
      await press(user);
      pass(LEAST / 3);
    }
    expect(done).not.toHaveBeenCalled();
    expect(asks()).toBe(true);
    pass(LEAST);
    await press(user);
    expect(done).toHaveBeenCalledTimes(1);
  });

  it("is not done once the control moved, whether or not a frame was drawn since", async () => {
    const { user } = mount();
    await press(user);
    await later();
    place.low = 40;
    await press(user);
    expect(done).not.toHaveBeenCalled();
    // That was a first press, at the new place.
    await later();
    await press(user);
    expect(done).toHaveBeenCalledTimes(1);
  });

  it("is not done once it is about something else", async () => {
    const { user, rerender } = mount();
    await press(user);
    await later();
    rerender(tree("another request"));
    expect(asks()).toBe(false);
    rerender(tree("a request")); // and it does not come back with the first
    expect(asks()).toBe(false);
    await press(user);
    expect(done).not.toHaveBeenCalled();
  });

  it("is not done by another control that came in its place", async () => {
    const { user, rerender } = mount();
    await press(user);
    await later();
    rerender(tree("a request", { key: "another" }));
    await press(user);
    expect(done).not.toHaveBeenCalled();
  });
});

describe("a press that is not a new one", () => {
  it("a held Enter never confirms", async () => {
    const { user } = mount();
    button().focus();
    // As a browser does: each keydown clicks, unless it is prevented.
    const down = (repeat: boolean) => fireEvent.keyDown(button(), { key: "Enter", repeat }) && fireEvent.click(button());
    down(false);
    expect(asks()).toBe(true);
    for (let i = 0; i < 3; i++) {
      await later();
      down(true);
    }
    expect(done).not.toHaveBeenCalled();
    await user.keyboard("{Enter}");
    expect(done).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["a finger", (user: ReturnType<typeof userEvent.setup>) => user.pointer({ keys: "[MouseLeft>]", target: button() }), (user: ReturnType<typeof userEvent.setup>) => user.pointer({ keys: "[/MouseLeft]", target: button() })],
    ["Space", (user: ReturnType<typeof userEvent.setup>) => user.keyboard("[Space>]"), (user: ReturnType<typeof userEvent.setup>) => user.keyboard("[/Space]")],
  ])("%s that went down too soon and came up later does not confirm", async (_, down, up) => {
    const { user, pass } = still();
    await user.click(button());
    await down(user);
    pass(LEAST * 2);
    expect(button().dataset.asking).toBe("ready");
    await up(user);
    expect(done).not.toHaveBeenCalled();
  });

  it("the second half of a double click does not, though a busy page heard it late", async () => {
    mount();
    const click = (timeStamp: number) => {
      const event = new MouseEvent("click", { bubbles: true, cancelable: true });
      Object.defineProperty(event, "timeStamp", { value: timeStamp });
      fireEvent(button(), event);
    };
    const first = performance.now();
    click(first);
    await later();
    click(first + LEAST / 2);
    expect(done).not.toHaveBeenCalled();
  });

  it.each(["pointerDown", "keyDown"] as const)("one made less than that after the question was shown does not, however late it was shown: %s", (down) => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame", "performance"] });
    let frames: (() => void)[] = [];
    vi.stubGlobal("requestAnimationFrame", (run: () => void) => frames.push(run));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    const draw = () => act(() => frames.splice(0).forEach((run) => run()));
    const press = () => {
      const event = createEvent[down](button(), { key: "Enter" });
      Object.defineProperty(event, "timeStamp", { value: performance.now() });
      fireEvent(button(), event);
      fireEvent.click(button());
    };
    try {
      frames = [];
      mount();
      press();
      act(() => void vi.advanceTimersByTime(LEAST * 5)); // the page is too busy to draw
      draw();
      draw();
      act(() => void vi.advanceTimersByTime(LEAST - 1));
      press();
      expect(done).not.toHaveBeenCalled();
      draw();
      draw();
      act(() => void vi.advanceTimersByTime(LEAST));
      press();
      expect(done).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("on a page that is late", () => {
  const how = { bubbles: true, cancelable: true };
  const hear = (event: Event, at: number) => {
    Object.defineProperty(event, "timeStamp", { value: at });
    fireEvent(button(), event);
  };
  const down = (pointerId: number, at: number) => hear(new PointerEvent("pointerdown", { ...how, pointerId }), at);
  const click = (pointerId: number, at: number) => hear(new PointerEvent("click", { ...how, detail: 1, pointerId }), at);
  /** It asks, and has been ready for a while. Returns when it was asked, and when that was shown. */
  const asked = (unseen: number) => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame", "performance"] });
    vi.advanceTimersByTime(5000);
    const frames: (() => void)[] = [];
    vi.stubGlobal("requestAnimationFrame", (run: () => void) => frames.push(run));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    mount();
    fireEvent.click(button());
    const at = performance.now();
    act(() => void vi.advanceTimersByTime(unseen));
    for (let i = 0; i < 2; i++) act(() => { frames.splice(0).forEach((run) => { run(); }); });
    const shown = performance.now();
    act(() => void vi.advanceTimersByTime(LEAST * 3));
    expect(button().dataset.asking).toBe("ready");
    return { at, shown };
  };
  afterEach(() => void vi.unstubAllGlobals());

  it("a tap made too soon does not confirm, though heard later", () => {
    const { shown } = asked(0);
    down(2, shown + LEAST / 2);
    click(2, shown + LEAST / 2 + 40);
    expect(done).not.toHaveBeenCalled();
  });

  it("nor does it when a drag began on the same button before it was heard", () => {
    const { shown } = asked(0);
    down(2, shown + LEAST / 2);
    down(3, shown + LEAST * 2);
    click(2, shown + LEAST / 2 + 40);
    expect(done).not.toHaveBeenCalled();
  });

  it("nor one made long after it was asked, and too soon after that was shown", () => {
    const { at, shown } = asked(LEAST * 4);
    expect(shown - at).toBeGreaterThan(LEAST * 3);
    down(2, shown + LEAST / 2);
    click(2, shown + LEAST / 2 + 40);
    expect(done).not.toHaveBeenCalled();
  });

  it("one made in time does", () => {
    const { shown } = asked(0);
    down(2, shown + LEAST);
    click(2, shown + LEAST + 40);
    expect(done).toHaveBeenCalledTimes(1);
  });
});

describe("where the browser puts the focus", () => {
  afterEach(() => window.removeEventListener("mousedown", safari));

  it("does not matter to a pointer: Safari takes it from the button at each press", async () => {
    window.addEventListener("mousedown", safari);
    const { user } = mount();
    await user.click(button());
    expect(asks()).toBe(true);
    await later();
    await user.click(button());
    expect(done).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["nowhere", () => button().blur()],
    ["to what is around it", () => screen.getByTestId("around").focus()],
    ["to another control", () => screen.getByRole("button", { name: "Outro" }).focus()],
  ])("does not matter when it goes %s with no key or press of the owner's", async (_, go) => {
    const { user } = mount();
    await user.click(button());
    await later();
    act(go);
    expect(asks()).toBe(true);
    fireEvent.pointerDown(button());
    act(go);
    fireEvent.click(button());
    expect(done).toHaveBeenCalledTimes(1);
  });
});

describe("the question goes away by itself", () => {
  it("after a few seconds, and a press is again a first one", () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame", "performance"] });
    mount({ ms: ANSWER_GUARD_MS });
    fireEvent.click(button());
    for (let i = 0; i < 2; i++) act(() => void vi.advanceTimersToNextFrame()); // it is on screen
    expect(button().dataset.asking).toBe("early");
    act(() => void vi.advanceTimersByTime(ANSWER_GUARD_MS - 1));
    expect(button().dataset.asking).toBe("early");
    act(() => void vi.advanceTimersByTime(1));
    expect(button().dataset.asking).toBe("ready");
    act(() => void vi.advanceTimersByTime(ASKS_MS - ANSWER_GUARD_MS)); // counted from the press, a moment before it was on screen
    expect(asks()).toBe(false);
    // It is said, for a while: who does not see the button would press it as if it still asked.
    expect(screen.getByRole("status").textContent).toBe("Sem a confirmação, nada foi feito.");
    act(() => void vi.advanceTimersByTime(ASKS_MS));
    expect(screen.getByRole("status").textContent).toBe("");
    fireEvent.click(button());
    expect(done).not.toHaveBeenCalled();
  });

  it("when the control moves", async () => {
    const { user } = mount();
    await user.click(button());
    expect(asks()).toBe(true);
    place.low = 2;
    await vi.waitFor(() => expect(asks()).toBe(false));
    expect(screen.getByRole("status").textContent).toBe("Sem a confirmação, nada foi feito.");
  });

  it.each([
    ["a phone's keyboard opens", { offsetTop: 60, scale: 1 }],
    ["the page is zoomed", { offsetTop: 0, scale: 1.5 }],
  ])("when the control moves on the screen, though not in the page: %s", async (_, to) => {
    const view = { offsetLeft: 0, offsetTop: 0, scale: 1 };
    vi.stubGlobal("visualViewport", view);
    try {
      const { user } = mount();
      await user.click(button());
      await later();
      expect(asks()).toBe(true);
      Object.assign(view, to);
      await user.click(button());
      expect(done).not.toHaveBeenCalled();
      expect(asks()).toBe(true); // that was a first press
      Object.assign(view, { offsetTop: 0, scale: 1 });
      await vi.waitFor(() => expect(asks()).toBe(false));
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it.each([
    ["Tab", "{Tab}"],
    ["Shift and Tab", "{Shift>}{Tab}{/Shift}"],
  ])("when the owner goes on with %s, and does not come back with the focus", async (_, keys) => {
    const { user } = mount();
    await user.click(button());
    await later();
    await user.keyboard(keys);
    expect(asks()).toBe(false);
    button().focus();
    await user.keyboard("{Enter}");
    expect(done).not.toHaveBeenCalled();
  });

  it("when the owner presses something else, or writes", async () => {
    const { user } = mount();
    const words = screen.getByRole("textbox");
    words.focus();
    await user.click(button());
    expect(asks()).toBe(true);
    expect(document.activeElement).toBe(words); // on a phone, a keyboard that closes would move everything
    await user.keyboard("a");
    expect(asks()).toBe(false);
    await user.click(button());
    expect(asks()).toBe(true);
    fireEvent.pointerDown(document.body);
    expect(asks()).toBe(false);
  });

  it("with Escape, which does nothing else", async () => {
    const outer = vi.fn();
    const { user } = mount({ outer });
    await user.click(button());
    await user.keyboard("{Escape}");
    expect(asks()).toBe(false);
    expect(outer).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(outer).toHaveBeenCalledTimes(1);
  });
});
