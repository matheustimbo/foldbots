// A frosted popover menu anchored near its opener, or the left slide-in navigation drawer.
// Keeps focus inside while open, disables the rest of the page, and animates out cleanly via closeSnapshot.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import type { IconName } from "./Icon.tsx";
import { MENU_CURVE, closeSnapshot, isReduced, motion } from "./motion.ts";
import { Plate } from "./Settings.tsx";

/** How far a popover stands from its button and from the edges of the page, in px. */
const GAP = 8;
const EDGE = 12;

export interface MenuProps {
  /** What opened it, and takes the focus back when it closes. */
  opener: () => HTMLElement | null;
  /** Render as the left slide-in drawer instead of an anchored frosted popover. */
  drawer?: boolean;
  /** How far right of the opener's own left edge the popover starts, in px. */
  right?: number;
  /** How far under the opener the popover starts, in px. */
  under?: number;
  /** Prefer opening above the opener. */
  over?: boolean;
  label: string;
  onClose: () => void;
  /** Receives `close`, which closes it and gives the focus back to the opener. */
  children: (close: () => void) => ReactNode;
}

export function Menu({ opener, drawer = false, right = 0, under = GAP, over = false, label, onClose, children }: MenuProps) {
  const sheet = useRef<HTMLDivElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const [from] = useState(opener);

  useLayoutEffect(() => {
    const box = sheet.current;
    const host = layer.current;
    if (box === null || host === null) return undefined;
    if (drawer) {
      box.style.left = "";
      box.style.top = "";
      box.style.transformOrigin = "";
      if (!isReduced()) {
        const rail = document.createElement("i");
        rail.className = "group-active";
        box.append(rail);
        let active: HTMLElement | null = null;
        const point = (btn: HTMLElement | null) => {
          if (btn === null || btn === active || !box.contains(btn)) return;
          const before = rail.getBoundingClientRect();
          Object.assign(rail.style, {
            left: `${btn.offsetLeft}px`,
            top: `${btn.offsetTop}px`,
            width: `${btn.offsetWidth}px`,
            height: `${btn.offsetHeight}px`,
          });
          if (active !== null) {
            const dy = before.top - rail.getBoundingClientRect().top;
            motion(
              rail,
              [{ transform: `translateY(${dy}px)` }, { offset: 0.5, transform: `translateY(${dy * 0.23}px) scaleY(1.18)` }, { transform: "none" }],
              325,
              0,
              "cubic-bezier(0.25, 0.78, 0.28, 1.12)",
            );
          }
          active = btn;
        };
        point(box.querySelector<HTMLElement>("[aria-current='page'], button"));
        const onHover = (e: Event) => point((e.target as Element | null)?.closest<HTMLElement>("button") ?? null);
        box.addEventListener("pointerover", onHover);
        box.addEventListener("focusin", onHover);
        box.querySelectorAll<HTMLElement>("button").forEach((b, i) =>
          motion(b, [{ opacity: 0, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }], 180, Math.min(7, i) * 18 + 25),
        );
        return () => {
          box.removeEventListener("pointerover", onHover);
          box.removeEventListener("focusin", onHover);
          rail.remove();
        };
      }
      return undefined;
    }

    const place = () => {
      const page = host.getBoundingClientRect();
      const { offsetWidth: width, offsetHeight: height } = box;
      if (from === null || page.width === 0 || width === 0) {
        box.style.left = "";
        box.style.top = "";
        box.style.transformOrigin = "";
        return;
      }
      const el = from.getBoundingClientRect();
      const below = el.bottom - page.top + under;
      const above = Math.max(EDGE, el.top - page.top - height - GAP);
      const maxLeft = Math.max(EDGE, page.width - width - EDGE);
      const left = Math.max(EDGE, Math.min(el.left - page.left + right, maxLeft));
      const maxTop = Math.max(EDGE, page.height - height - EDGE);
      const top = Math.max(EDGE, Math.min(over || below + height > page.height - EDGE ? above : below, maxTop));
      const originX = Math.max(15, Math.min(width - 15, el.left + el.width / 2 - (page.left + left)));
      const originY = Math.max(0, Math.min(height, el.top + el.height / 2 - (page.top + top)));
      box.style.left = `${left}px`;
      box.style.top = `${top}px`;
      box.style.transformOrigin = `${originX}px ${originY}px`;
    };
    place();
    motion(
      box,
      [
        { opacity: 0, transform: "scale(0.72, 0.56)" },
        { offset: 0.72, opacity: 1, transform: "scale(1.012, 1.017)" },
        { opacity: 1, transform: "none" },
      ],
      280,
      0,
      MENU_CURVE,
    );
    box.querySelectorAll<HTMLElement>("button").forEach((b, i) =>
      motion(b, [{ opacity: 0, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }], 180, Math.min(7, i) * 18 + 25),
    );
    if (typeof ResizeObserver === "undefined") return undefined;
    const sizes = new ResizeObserver(place);
    sizes.observe(host);
    sizes.observe(box);
    return () => sizes.disconnect();
  }, [from, drawer, right, under, over]);

  // After every render: a window that grows brings parts of the page that were not there.
  useEffect(() => {
    const rest = [...(layer.current?.parentElement?.children ?? [])].filter((el): el is HTMLElement => el instanceof HTMLElement && el !== layer.current);
    for (const el of rest) el.inert = true;
    return () => {
      for (const el of rest) el.inert = false;
    };
  });

  useEffect(() => sheet.current?.focus({ preventScroll: true }), []);

  const close = () => {
    const activeLayer = document.querySelector<HTMLElement>(".menu-layer:not(.leaving)");
    closeSnapshot(activeLayer?.parentElement ?? null, activeLayer, drawer);
    onClose();
    // It cannot take the focus while the page behind is out of reach.
    requestAnimationFrame(() => opener()?.focus({ preventScroll: true }));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const rows = [...(sheet.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    const step = { ArrowDown: 1, ArrowUp: -1, Tab: e.shiftKey ? -1 : 1 }[e.key];
    if (e.key === "Escape") close();
    else if (step !== undefined) rows[at === -1 && step === -1 ? rows.length - 1 : (at + step + rows.length) % rows.length]?.focus();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div ref={layer} className={`menu-layer${drawer ? " menu-layer-drawer" : ""}`} data-talk="channel">
      <button type="button" className="menu-veil" tabIndex={-1} aria-hidden={drawer || undefined} aria-label={t.create.close} onClick={close} />
      <div
        ref={sheet}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        tabIndex={-1}
        className={drawer ? "drawer" : "menu glass"}
        data-beside={drawer ? undefined : ""}
        onKeyDown={onKeyDown}
      >
        {children(close)}
      </div>
    </div>
  );
}

/** One row in a popover menu. */
export function MenuRow({
  icon,
  name,
  says = "",
  off = false,
  onPress,
}: {
  icon: IconName;
  name: string;
  says?: string;
  /** It does not exist in this version. */
  off?: boolean;
  onPress: () => void;
}) {
  return (
    <button type="button" className={off ? "row menu-row-off" : "row"} aria-disabled={off || undefined} onClick={onPress}>
      <span className="row-face">
        <Plate icon={icon} />
      </span>
      <span className="row-text">
        <span className="fb-text-strong wraps">{name}</span>
        {says !== "" && <span className="row-hint fb-text-hint wraps">{says}</span>}
      </span>
    </button>
  );
}
