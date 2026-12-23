// A small menu over the page: at the foot of a phone, beside what opened it with more room. The page behind is out of
// reach until it closes, and what opened it takes the focus back.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import type { IconName } from "./Icon.tsx";
import { Plate } from "./Settings.tsx";

/** Between a menu over its opener and the opener, and between it and the edge of the page, in px. */
const GAP = 8;
const EDGE = 12;

export interface MenuProps {
  /** Looked for again as it closes: a row can have gone to another group meanwhile. */
  opener: () => HTMLElement | null;
  beside: boolean;
  /** How far from the left of its opener, and under it, in px. */
  right?: number;
  under?: number;
  /** Over its opener, which is at the foot of the page. */
  over?: boolean;
  label: string;
  onClose: () => void;
  /** `close`: the menu goes, and the focus goes back. */
  children: (close: () => void) => ReactNode;
}

export function Menu({ opener, beside, right = 0, under = GAP, over = false, label, onClose, children }: MenuProps) {
  const sheet = useRef<HTMLDivElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const [from] = useState(opener);
  const [place, setPlace] = useState<{ readonly left: number; readonly top: number } | null>(null);
  useLayoutEffect(() => {
    const box = sheet.current;
    if (!beside || box === null || from === null) {
      setPlace(null);
      return;
    }
    const [el, page] = [from.getBoundingClientRect(), (layer.current ?? box).getBoundingClientRect()];
    const { offsetWidth: width, offsetHeight: height } = box;
    const top = el.bottom - page.top + under;
    setPlace({
      left: Math.max(EDGE, Math.min(el.left - page.left + right, page.width - width - EDGE)),
      top: over || top + height > page.height - EDGE ? Math.max(EDGE, el.top - page.top - height - GAP) : top,
    });
  }, [from, beside, right, under, over]);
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
    <div ref={layer} className="menu-layer" onKeyDown={onKeyDown}>
      <button type="button" className="menu-veil" tabIndex={-1} aria-label={t.create.close} onClick={close} />
      <div ref={sheet} className="menu" role="dialog" aria-modal="true" aria-label={label} tabIndex={-1} style={place ?? undefined} data-beside={beside ? "" : undefined}>
        {children(close)}
      </div>
    </div>
  );
}

export function MenuRow({ icon, name, says = "", off = false, onPress }: { icon: IconName; name: string; says?: string; /** Not in this version. */ off?: boolean; onPress: () => void }) {
  return (
    <button type="button" className="row fold" aria-disabled={off || undefined} onClick={onPress}>
      <span className="row-face">
        <Plate icon={icon} />
      </span>
      <span className="row-text">
        <span className="fb-text-strong">{name}</span>
        {says !== "" && <span className="row-hint fb-text-hint wraps">{says}</span>}
      </span>
    </button>
  );
}
