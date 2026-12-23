// When the owner pressed, and when they could see what they pressed. A page that is busy hears of a press late, and
// shows what it placed late: neither time is that of the code that runs.
//
// `event.timeStamp` is on the clock of `performance.now()`, in every browser that runs this app. What it says:
// - A pointer or a key: when the input came to the browser, however long the page took to hear of it. The click that
//   follows says when the button or the key came up, so what counts is the `pointerdown` or `keydown` before it.
// - `click()`, an event made by a script, and what a screen reader activates with no pointer or key: when the event
//   was made, which on a busy page is late. Nothing went down before it, and that is how it is known.
//
// By touch, a busy page hears of every finger that went down before it hears of the first one's click. So each keeps its
// own time, and a click takes that of its own pointer. In a browser whose click does not say whose it is, it takes the
// oldest that still waits for its click: that may refuse a press made in time, and never takes one made too soon.

/** When the event was made. With no time of this clock, it is when the page heard of it. */
export const madeAt = ({ timeStamp }: Pick<Event, "timeStamp">): number => (timeStamp > 0 && timeStamp <= performance.now() ? timeStamp : performance.now());

/** When each pointer went down whose click may still come, the oldest first. */
const pointers = new Map<number, number>();
/** The key that is down, of those that press a button. */
let key: { readonly name: string; readonly at: number } | null = null;
/** The click that is being handled. */
let click: { readonly at: number | null } | null = null;

/** The time of the press that a click is of. */
const pressOf = (e: MouseEvent): number | null => {
  if (e.detail === 0) return key?.at ?? null; // no pointer made it
  const own = "pointerId" in e ? pointers.get(e.pointerId as number) : undefined;
  return own ?? pointers.values().next().value ?? null;
};

// Before every handler of the app.
window.addEventListener("pointerdown", (e) => {
  pointers.delete(e.pointerId); // a mouse is always the same one: this is a newer press
  pointers.set(e.pointerId, madeAt(e));
}, true);
// It became a scroll: no click comes of it.
window.addEventListener("pointercancel", (e) => pointers.delete(e.pointerId), true);
window.addEventListener("keydown", (e) => {
  click = null;
  // A held key was pressed once.
  if (!e.repeat && (e.key === "Enter" || e.key === " ")) key = { name: e.key, at: madeAt(e) };
}, true);
window.addEventListener("keyup", (e) => {
  // While Command is down, macOS does not say that another key came up.
  if (e.key !== key?.name && e.key !== "Meta") return;
  const over = key;
  setTimeout(() => { // the click of Space comes in the same task
    if (key === over) key = null;
  });
}, true);
// It comes up in another window, and this one does not hear of it.
window.addEventListener("blur", () => {
  key = null;
});
window.addEventListener("click", (e) => {
  const now = { at: pressOf(e) };
  click = now;
  // Clicks come in the order of their presses: what went down before this one came up has no other.
  const until = madeAt(e);
  setTimeout(() => { // a press on a label clicks twice, in one task
    if (click === now) click = null;
    if (e.detail > 0) for (const [id, at] of pointers) if (at <= until) pointers.delete(id);
  });
}, true);

/** When the press that is being handled was made, on the clock of `performance.now()`. Null when nothing says it. */
export const pressedAt = (): number | null => (click === null ? (key?.at ?? null) : click.at);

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
