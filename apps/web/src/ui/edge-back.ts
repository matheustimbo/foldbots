import { useEffect, useEffectEvent, type RefObject } from "react";
import { buzz } from "./motion.ts";

/** Keep vertical scrolling and pinch zoom native. Claim a single horizontal drag only after it leaves the edge. */
export function useEdgeBack(
  root: RefObject<HTMLElement | null>,
  enabled: boolean,
  profile: boolean,
  preview: (visible: boolean) => void,
  back: () => void,
) {
  const commit = useEffectEvent(back);
  useEffect(() => {
    const talk = root.current;
    const app = talk?.closest<HTMLElement>(".app");
    if (!enabled || !talk || !app) return;
    const pane = profile ? talk.querySelector<HTMLElement>(".profile-over") : talk;
    if (!pane) return;
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    let start: Touch | undefined;
    let dragging = false;
    const reset = () => {
      start = undefined;
      if (!dragging) return;
      dragging = false;
      pane.style.removeProperty("transform");
      pane.style.removeProperty("border-radius");
      app.style.removeProperty("--back-progress");
      if (!profile) preview(false);
    };
    const down = (e: TouchEvent) => {
      reset();
      const finger = e.touches[0];
      if (e.touches.length !== 1 || !finger || finger.clientX > 62) return;
      for (const el of e.composedPath()) {
        if (el === talk) break;
        if (el instanceof HTMLElement && el.scrollLeft > 0 && ["auto", "scroll"].includes(getComputedStyle(el).overflowX)) return;
      }
      start = finger;
    };
    const width = () => talk.clientWidth || window.innerWidth;
    const move = (e: TouchEvent) => {
      if (!start) return;
      const finger = e.touches[0];
      if (!finger || finger.identifier !== start.identifier || !e.cancelable) { reset(); return; }
      const x = finger.clientX - start.clientX;
      const y = Math.abs(finger.clientY - start.clientY);
      if (!dragging) {
        if (Math.max(Math.abs(x), y) < 8) return;
        if (x <= y) { reset(); return; }
        dragging = true;
        if (!profile && !media.matches) preview(true);
      }
      e.preventDefault();
      if (media.matches) return;
      const distance = Math.max(0, Math.min(x, width()));
      const radius = Math.min(26, distance / 3);
      pane.style.transform = `translateX(${distance}px)`;
      pane.style.borderRadius = `${radius}px 0 0 ${radius}px`;
      if (!profile) app.style.setProperty("--back-progress", String(distance / width()));
    };
    const up = (e: TouchEvent) => {
      const end = e.changedTouches[0];
      const done = dragging && start && end && end.identifier === start.identifier && end.clientX - start.clientX > width() * 0.28;
      reset();
      if (done) {
        buzz();
        commit();
      }
    };
    talk.addEventListener("touchstart", down);
    talk.addEventListener("touchmove", move, { passive: false });
    talk.addEventListener("touchend", up);
    talk.addEventListener("touchcancel", reset);
    window.addEventListener("resize", reset);
    media.addEventListener("change", reset);
    return () => {
      reset();
      talk.removeEventListener("touchstart", down);
      talk.removeEventListener("touchmove", move);
      talk.removeEventListener("touchend", up);
      talk.removeEventListener("touchcancel", reset);
      window.removeEventListener("resize", reset);
      media.removeEventListener("change", reset);
    };
  }, [root, enabled, profile, preview]);
}
