// When the owner pressed, and when they could see what they pressed. A page that is busy hears of a press late, and
// shows what it placed late: neither time is that of the code that runs.
//
// `event.timeStamp` is on the clock of `performance.now()`, in every browser that runs this app. What it says:
// - A pointer or a key: when the input came to the browser, however long the page took to hear of it. The click that
//   follows says when the button or the key came up, so what counts is the `pointerdown` or `keydown` before it.
// - `click()`, an event made by a script, and what a screen reader activates with no pointer or key: when the event
//   was made, which on a busy page is late. Nothing went down before it, and that is how it is known.
type Down = { readonly at: number; readonly by: "pointer" | "key" };
let down: Down | null = null;

/** Whether an event's time is on this clock. One that is not says nothing of when it was made. */
const told = ({ timeStamp }: Pick<Event, "timeStamp">) => timeStamp > 0 && timeStamp <= performance.now();
/** When the event was made. With no time to trust, it is when the page heard of it. */
export const madeAt = (e: Pick<Event, "timeStamp">): number => (told(e) ? e.timeStamp : performance.now());

/** Once all that this press brings about has run, it is no longer the press being made. */
const forget = () => {
  const over = down;
  setTimeout(() => {
    if (down === over) down = null;
  });
};
const goesDown = (by: Down["by"], e: Event) => {
  down = told(e) ? { at: e.timeStamp, by } : null;
};
const nothing = () => {
  down = null;
};
// Before every handler of the app.
window.addEventListener("pointerdown", (e) => goesDown("pointer", e), true);
window.addEventListener("keydown", (e) => {
  // Only these press a button. A held one was pressed once.
  if (!e.repeat && (e.key === "Enter" || e.key === " ")) goesDown("key", e);
}, true);
window.addEventListener("keyup", forget, true); // the click of Space comes in the same task
// The rest of it goes elsewhere: it became a scroll, or another window has the keyboard now.
window.addEventListener("pointercancel", nothing, true);
window.addEventListener("blur", nothing);
window.addEventListener("click", (e) => {
  if (down?.by !== "pointer") return;
  if (e.detail === 0) nothing(); // no pointer made this click: that one went up elsewhere
  else forget();
}, true);

/** When the press that is being handled was made, on the clock of `performance.now()`. Null when nothing says it. */
export const pressedAt = (): number | null => down?.at ?? null;

/**
 * Calls `run` with the time, once what is on the page now was on screen. The browser runs the callbacks of a frame before
 * it draws it, so the first says only that one is about to be drawn, and the second that it was: within a frame of when
 * the screen has it. A hidden tab draws nothing and calls nothing until it is seen. Returns the cancel.
 */
export function onceShown(run: (at: number) => void): () => void {
  let frame = requestAnimationFrame(() => {
    frame = requestAnimationFrame(() => run(performance.now()));
  });
  return () => cancelAnimationFrame(frame);
}
