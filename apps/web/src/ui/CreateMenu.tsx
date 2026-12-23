// The plus button and what it opens: at the foot of a phone, beside the button with more room.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { t } from "../i18n/index.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { useMissing } from "./Places.tsx";
import { Plate } from "./Settings.tsx";

/** With no bot there is one thing to make. `menu`: the button opens it. */
export function CreateButton({ menu, onOpen }: { menu: boolean; onOpen: (from: HTMLElement) => void }) {
  return (
    <button type="button" className="new-request" aria-label={menu ? t.create.open : t.create.bot.name} aria-haspopup={menu ? "dialog" : undefined} onClick={(e) => onOpen(e.currentTarget)}>
      <Icon name="plus" size={22} stroke={2.1} />
    </button>
  );
}

/** Between the menu and the button, and the edge of the page, in px. */
const GAP = 8;
const EDGE = 12;

export function CreateMenu({ from, beside, up, onClose, onBot, onChannel }: { /** What opened it takes the focus back. */ from: HTMLElement; beside: boolean; /** The button is at the foot. */ up: boolean; onClose: () => void; /** Null: the service makes none. */ onBot: (() => void) | null; onChannel: (() => void) | null }) {
  const missing = useMissing();
  const sheet = useRef<HTMLDivElement>(null);
  const layer = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ readonly left: number; readonly top: number } | null>(null);
  useLayoutEffect(() => {
    const box = sheet.current;
    if (!beside || box === null) {
      setPlace(null);
      return;
    }
    const [button, page] = [from.getBoundingClientRect(), (layer.current ?? box).getBoundingClientRect()];
    const { offsetWidth: width, offsetHeight: height } = box;
    const under = button.bottom - page.top + GAP;
    setPlace({
      left: Math.max(EDGE, Math.min(button.left - page.left, page.width - width - EDGE)),
      top: up || under + height > page.height - EDGE ? Math.max(EDGE, button.top - page.top - height - GAP) : under,
    });
  }, [from, beside, up]);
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
    requestAnimationFrame(() => from.focus({ preventScroll: true }));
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
  const row = (icon: IconName, { name, says }: { name: string; says: string }, onPress: (() => void) | null) => (
    <button
      type="button"
      className="row fold"
      aria-disabled={onPress === null || undefined}
      onClick={() => {
        if (onPress !== null) { onPress(); return; }
        close();
        missing(name);
      }}
    >
      <span className="row-face">
        <Plate icon={icon} />
      </span>
      <span className="row-text">
        <span className="fb-text-strong">{name}</span>
        <span className="row-hint fb-text-hint wraps">{says}</span>
      </span>
    </button>
  );
  return (
    <div ref={layer} className="menu-layer" onKeyDown={onKeyDown}>
      <button type="button" className="menu-veil" tabIndex={-1} aria-label={t.create.close} onClick={close} />
      <div ref={sheet} className="menu" role="dialog" aria-modal="true" aria-label={t.create.label} tabIndex={-1} style={place ?? undefined} data-beside={beside ? "" : undefined}>
        {row("letter", t.create.request, null)}
        {row("bot", t.create.bot, onBot)}
        {row("talk", t.create.channel, onChannel)}
      </div>
    </div>
  );
}
