// The second in which no letter answers, on a page that is late: it hears of a press after the second is over, or
// shows a letter long after it placed it. The clock and the frames move by hand here, so nothing depends on how fast
// this machine is. The same in a real browser is in scripts/moving.mjs.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useLayoutEffect, useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ANSWER_GUARD_MS } from "../core/client.ts";
import { useLock } from "./lock.ts";

const done = vi.fn<(id: string) => void>();
let frames = new Map<number, () => void>();
/** The browser draws a frame, and is ready for the next. */
const draw = () =>
  act(() => {
    const due = [...frames.values()];
    frames = new Map();
    for (const run of due) run();
  });
/** What is on the page now is on the owner's screen. */
const show = () => {
  draw();
  draw();
};
const pass = (ms: number) => act(() => void vi.advanceTimersByTime(ms));
const now = () => performance.now();

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
  let last = 0;
  frames = new Map();
  vi.stubGlobal("requestAnimationFrame", (run: () => void) => {
    frames.set(++last, run);
    return last;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => void frames.delete(id));
  done.mockReset();
  pass(5000); // the page has been open for a while
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function Log({ letters }: { letters: readonly string[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const { look, onClickCapture, refused } = useLock(ref);
  useLayoutEffect(look);
  return (
    <div onClickCapture={onClickCapture}>
      <div ref={ref} role="log">
        {letters.map((id) => (
          <section key={id} className="letter" data-asks={id}>
            <button type="button" onClick={() => { done(id); }}>
              {id}
            </button>
          </section>
        ))}
      </div>
      <button type="button" onClick={() => { done("elsewhere"); }}>
        elsewhere
      </button>
      <p role="status">{refused}</p>
    </div>
  );
}

const button = (name: string) => screen.getByRole("button", { name });
const told = () => screen.getByRole("status").textContent;
/** An event as the browser gives it: `at` is when the owner did it, and the page hears of it now. */
const hear = (el: Element, event: Event, at: number) => {
  Object.defineProperty(event, "timeStamp", { value: at });
  fireEvent(el, event);
};
const how = { bubbles: true, cancelable: true };
const ways = [
  [
    "a pointer",
    (el: Element, at: number, up = at) => {
      hear(el, new MouseEvent("pointerdown", how), at);
      hear(el, new MouseEvent("click", { ...how, detail: 1 }), up);
    },
  ],
  [
    "a key",
    (el: Element, at: number, up = at) => {
      hear(el, new KeyboardEvent("keydown", { ...how, key: " " }), at);
      hear(el, new KeyboardEvent("keyup", { ...how, key: " " }), up);
      hear(el, new MouseEvent("click", how), up);
    },
  ],
] as const;
/** A screen reader's, or a script's: nothing went down, and it says only when the page made it. */
const activate = (el: Element) => hear(el, new MouseEvent("click", how), now());

describe.each(ways)("a press on a letter, by %s", (_, press) => {
  it("made inside the second is refused, though the page hears of it after", () => {
    render(<Log letters={["a"]} />);
    show();
    const shown = now();
    pass(ANSWER_GUARD_MS + 30);
    press(button("a"), shown + ANSWER_GUARD_MS - 12);
    expect(done).not.toHaveBeenCalled();
    expect(told()).toBe("steadying");
  });

  it("that went down inside the second is refused, though it came up after", () => {
    render(<Log letters={["a"]} />);
    show();
    const shown = now();
    pass(ANSWER_GUARD_MS + 100);
    press(button("a"), shown + ANSWER_GUARD_MS - 50, now());
    expect(done).not.toHaveBeenCalled();
  });

  it("is refused for a second after the letter was shown, however late that was", () => {
    render(<Log letters={["a"]} />);
    pass(ANSWER_GUARD_MS + 1);
    press(button("a"), now());
    expect(done).not.toHaveBeenCalled(); // it is not on screen yet
    show();
    pass(ANSWER_GUARD_MS - 1);
    press(button("a"), now());
    expect(done).not.toHaveBeenCalled();
    expect(told()).toBe("steadying");
  });

  it("acts a second after the letter was shown", () => {
    render(<Log letters={["a"]} />);
    show();
    pass(ANSWER_GUARD_MS);
    press(button("a"), now());
    expect(done.mock.calls).toEqual([["a"]]);
    expect(told()).toBe("");
  });

  it("made a second after the letter was shown acts, though the page hears of it before its own timer", () => {
    render(<Log letters={["a"]} />);
    show();
    const from = now();
    const clock = vi.spyOn(performance, "now").mockReturnValue(from + ANSWER_GUARD_MS + 5);
    press(button("a"), from + ANSWER_GUARD_MS);
    expect(done.mock.calls).toEqual([["a"]]);
    clock.mockRestore();
  });

  it("on what is no letter is never refused", () => {
    render(<Log letters={["a"]} />);
    press(button("elsewhere"), now());
    show();
    press(button("elsewhere"), now());
    expect(done.mock.calls).toEqual([["elsewhere"], ["elsewhere"]]);
    expect(told()).toBe("");
  });
});

describe("a press that does not say when it was made", () => {
  it("is refused as long as the lock is there, and then acts, whatever was pressed before it", () => {
    const { rerender } = render(<Log letters={["a"]} />);
    show();
    pass(ANSWER_GUARD_MS);
    hear(button("a"), new MouseEvent("pointerdown", how), now()); // it goes up elsewhere: there is no click
    rerender(<Log letters={["a", "b"]} />);
    activate(button("a"));
    show();
    pass(ANSWER_GUARD_MS - 1);
    activate(button("a"));
    expect(done).not.toHaveBeenCalled();
    pass(1);
    activate(button("a"));
    expect(done.mock.calls).toEqual([["a"]]);
  });

  it("acts once the lock is over, though a key went down before it and came up in another window", () => {
    const { rerender } = render(<Log letters={["a"]} />);
    hear(button("a"), new KeyboardEvent("keydown", { ...how, key: "Enter" }), now());
    fireEvent.blur(window);
    rerender(<Log letters={["a", "b"]} />);
    show();
    pass(ANSWER_GUARD_MS);
    activate(button("a"));
    expect(done.mock.calls).toEqual([["a"]]);
  });

  it("is refused when the lock is there, though the second is over by its own time", () => {
    render(<Log letters={["a"]} />);
    show();
    const from = now();
    const clock = vi.spyOn(performance, "now").mockReturnValue(from + ANSWER_GUARD_MS + 5);
    activate(button("a"));
    expect(done).not.toHaveBeenCalled();
    clock.mockRestore();
  });
});

describe("a tab that draws nothing", () => {
  it("keeps the lock until it draws, and for a second after that, and no longer", () => {
    render(<Log letters={["a"]} />);
    pass(60 * 60_000);
    expect(button("a").getAttribute("aria-disabled")).toBe("true");
    draw(); // begun, and not on screen yet
    pass(ANSWER_GUARD_MS);
    expect(button("a").getAttribute("aria-disabled")).toBe("true");
    draw();
    pass(ANSWER_GUARD_MS - 1);
    expect(screen.getByRole("log").dataset.moved).toBe("");
    pass(1);
    expect(screen.getByRole("log").dataset.moved).toBeUndefined();
    expect(button("a").hasAttribute("aria-disabled")).toBe(false);
  });
});
