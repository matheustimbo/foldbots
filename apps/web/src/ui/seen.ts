// Whether the owner had the whole of something on screen: every part of it, at some moment, inside
// the window and inside every box that scrolls around it.
import { useLayoutEffect, useRef, useState, type RefObject } from "react";

/** What of an element was on screen: stretches of its height, apart and in order. They hold while its size does. */
interface Shown {
  width: number;
  height: number;
  stretches: [from: number, to: number][];
}

/** Positions are fractions of a pixel: this much missing is nothing missing, in px. */
const SLACK = 1;

/** An element that draws something itself: it holds text, or nothing at all. */
const draws = (el: Element) => el.childElementCount === 0 || [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && n.nodeValue?.trim() !== "");

/** The boxes around `el`, and itself, up to the page. */
function around(el: Element): Element[] {
  const boxes = [el];
  for (let at = el; at.parentElement !== null && at.parentElement !== document.body; boxes.push(at)) at = at.parentElement;
  return boxes;
}

/** The part of the window, top to bottom, where `box` can show: a keyboard, a floating header/footer, notices, an inert overlay, and a pinch make it smaller. */
function windowOnto(box: Element): [top: number, bottom: number] {
  if (box.closest("[inert]") !== null) return [0, 0];
  const view = window.visualViewport;
  let top = view?.offsetTop ?? 0;
  let bottom = top + (view?.height ?? window.innerHeight);
  for (const el of around(box)) {
    if (getComputedStyle(el).overflowY === "visible") continue;
    const start = el.getBoundingClientRect().top + el.clientTop;
    top = Math.max(top, start);
    bottom = Math.min(bottom, start + el.clientHeight);
  }
  const talk = box.closest(".conversation");
  const header = talk?.querySelector<HTMLElement>(".conversation-header");
  if (header != null) {
    const controls = [...header.querySelectorAll<HTMLElement>(".identity, .round")];
    const covered = controls.reduce((max, el) => {
      const r = el.getBoundingClientRect();
      return r.height > 0 ? Math.max(max, r.bottom) : max;
    }, 0);
    if (covered > top) top = covered;
  }
  const notices = talk?.querySelector<HTMLElement>(".conversation-notices");
  if (notices != null) {
    const r = notices.getBoundingClientRect();
    if (r.height > 0 && r.bottom > top) top = r.bottom;
  }
  const writing = talk?.querySelector<HTMLElement>(".writing");
  if (writing != null) {
    const parts = [...writing.children].filter(
      (el): el is HTMLElement => el instanceof HTMLElement && !el.classList.contains("visually-hidden") && !el.classList.contains("to-end"),
    );
    const covered = parts.reduce((min, el) => {
      const r = el.getBoundingClientRect();
      return r.height > 0 ? Math.min(min, r.top) : min;
    }, bottom);
    if (covered < bottom) bottom = covered;
  }
  return [top, bottom];
}

function add(stretches: Shown["stretches"], from: number, to: number): Shown["stretches"] {
  const out: Shown["stretches"] = [];
  for (const [a, b] of [...stretches, [from, to] as const].sort((x, y) => x[0] - y[0])) {
    const last = out.at(-1);
    if (last !== undefined && a <= last[1]) last[1] = Math.max(last[1], b);
    else out.push([a, b]);
  }
  return out;
}

/** Adds to `shown` what of `box` is on screen now. Returns whether all of it was, now or before. */
function look(box: Element, shown: Map<Element, Shown>): boolean {
  const [top, bottom] = windowOnto(box);
  let whole = true;
  for (const el of box.querySelectorAll("*")) {
    if (!draws(el)) continue;
    const { top: start, width, height } = el.getBoundingClientRect();
    let known = shown.get(el);
    // Laid out anew, its lines are elsewhere in it: what was seen of it says nothing now.
    if (known?.width !== width || known.height !== height) shown.set(el, (known = { width, height, stretches: [] }));
    const from = Math.max(0, top - start);
    const to = Math.min(height, bottom - start);
    if (to > from) known.stretches = add(known.stretches, from, to);
    const [first] = known.stretches;
    whole &&= height <= SLACK || (known.stretches.length === 1 && first !== undefined && first[0] <= SLACK && first[1] >= height - SLACK);
  }
  return whole;
}

/**
 * True once all of `region` was on screen since `subject` came to be what it shows. Another
 * `subject` starts over. It looks again when anything that could bring a part on screen happens:
 * a scroll of any box, a change of size of the window, the region or a box around it, the end of
 * an animation, the page coming back, and each render.
 */
export function useSeenWhole(region: RefObject<HTMLElement | null>, subject: object | undefined): boolean {
  const [seen, setSeen] = useState<object | null>(null);
  const lookAgain = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    const box = region.current;
    if (box === null || subject === undefined) return;
    const shown = new Map<Element, Shown>();
    let frame: number | null = null;
    const stopping = new AbortController();
    const { signal } = stopping;
    // Measured just before a frame is drawn, when every effect of the render has moved what it moves.
    const soon = () => {
      if (signal.aborted) return;
      frame ??= requestAnimationFrame(() => {
        frame = null;
        if (document.visibilityState !== "visible" || !look(box, shown)) return;
        stop();
        setSeen(subject);
      });
    };
    const sizes = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(soon);
    const talk = box.closest(".conversation");
    const chrome = [
      talk?.querySelector(".conversation-header"),
      talk?.querySelector(".conversation-notices"),
      talk?.querySelector(".writing"),
    ].filter((el): el is Element => el != null);
    for (const el of [...around(box), ...box.children, ...chrome]) sizes?.observe(el);
    const stop = () => {
      stopping.abort();
      sizes?.disconnect();
      if (frame !== null) cancelAnimationFrame(frame);
      lookAgain.current = null;
    };
    document.addEventListener("scroll", soon, { capture: true, passive: true, signal });
    document.addEventListener("animationend", soon, { signal });
    document.addEventListener("visibilitychange", soon, { signal });
    window.addEventListener("resize", soon, { signal });
    window.visualViewport?.addEventListener("resize", soon, { signal });
    window.visualViewport?.addEventListener("scroll", soon, { signal });
    lookAgain.current = soon;
    soon();
    return stop;
  }, [region, subject]);
  useLayoutEffect(() => lookAgain.current?.());
  return subject !== undefined && seen === subject;
}
