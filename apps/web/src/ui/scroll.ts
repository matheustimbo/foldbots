// Who scrolled the log: the owner, or the app. The browser tells of a scroll late, and not whose it was.

/** Where a box was scrolled to when it was last asked, how much there was to scroll then, and how much of it all was the owner's. */
interface Scrolled {
  readonly top: number;
  readonly content: number;
  readonly view: number;
  readonly byOwner: number;
  /** What may have been theirs, and may have been the browser's. */
  readonly unsure: number;
}
const scrolls = new WeakMap<Element, Scrolled>();

const keepScroll = (box: Element, byOwner: number, unsure: number): Scrolled => {
  const { scrollHeight: content, clientHeight: view } = box;
  const now = { top: Math.min(box.scrollTop, Math.max(0, content - view)), content, view, byOwner, unsure };
  scrolls.set(box, now);
  return now;
};
const scrolledSince = (box: Element): Scrolled => {
  const was = scrolls.get(box);
  const now = keepScroll(box, was?.byOwner ?? 0, was?.unsure ?? 0);
  const by = was === undefined ? 0 : now.top - was.top;
  if (was === undefined || by === 0) return now;
  const changed = now.content !== was.content || now.view !== was.view;
  if (by > 0 || !changed) return keepScroll(box, was.byOwner + by, was.unsure);
  // From the end there is now, at least: what lies past it the browser took back.
  return keepScroll(box, was.byOwner, was.unsure + now.top - Math.min(was.top, Math.max(0, now.content - now.view)));
};

/**
 * How far the owner scrolled a box since it was first asked, in px. What the app does with `scrollTo` is not theirs.
 * Nor is what the browser takes back when there is less to scroll. It says nothing of that, and there may be more
 * again by now, so going back while what is in the box changed is not put down to the owner.
 */
export const scrolledByOwner = (box: Element): number => scrolledSince(box).byOwner;

/** The same, with what may have been theirs: for what follows the owner, and is not to pull them back. */
export function scrolledPerhapsByOwner(box: Element): number {
  const { byOwner, unsure } = scrolledSince(box);
  return byOwner + unsure;
}

/** The app scrolls it. */
export function scrollTo(box: Element, top: number) {
  const { byOwner, unsure } = scrolledSince(box);
  box.scrollTop = top;
  keepScroll(box, byOwner, unsure);
}
