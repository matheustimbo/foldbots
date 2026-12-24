// The menu of a row of the home, and what opens it: holding the row, the right button, or the menu key.
import { useEffect, useRef, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from "react";
import type { IconName } from "./Icon.tsx";
import { Menu, MenuRow } from "./Menu.tsx";

export const HOLD_MS = 480;
/** The menu starts under the name of its row, and over the row's own foot, in px. */
const RIGHT = 70;
const UNDER = -8;

/** The finger that held the row leaves it now, and that is no press of what came under it. */
function swallowPress() {
  const swallow = (e: Event) => {
    e.preventDefault();
    e.stopPropagation();
  };
  const over = () => {
    window.removeEventListener("click", swallow, true);
    window.removeEventListener("pointerdown", over, true);
  };
  window.addEventListener("click", swallow, true);
  window.addEventListener("pointerdown", over, true);
}

/** What goes on a row that has a menu. Null: it has none, and the browser's own stays. */
export function useHold(onHold: (() => void) | null) {
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const leave = () => clearTimeout(timer.current);
  useEffect(() => leave, []);
  if (onHold === null) return {};
  return {
    onPointerDown: (e: PointerEvent) => {
      leave();
      if (e.pointerType === "mouse") return;
      timer.current = setTimeout(() => {
        swallowPress();
        onHold();
      }, HOLD_MS);
    },
    onPointerUp: leave,
    onPointerCancel: leave, // the list scrolls
    onContextMenu: (e: MouseEvent) => {
      e.preventDefault();
      leave();
      onHold();
    },
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key !== "ContextMenu" && !(e.key === "F10" && e.shiftKey)) return;
      e.preventDefault();
      onHold();
    },
  };
}

export interface RowAction {
  readonly icon: IconName;
  readonly name: string;
  readonly says?: string;
  readonly onPress: () => void;
  /** The home stays as it is, and the row takes the focus back. */
  readonly stays?: boolean;
}

export function RowMenu({ opener, beside, label, head, actions, onClose }: { opener: () => HTMLElement | null; beside: boolean; label: string; /** Whose row it is. */ head: ReactNode; actions: readonly RowAction[]; onClose: () => void }) {
  return (
    <Menu opener={opener} beside={beside} right={RIGHT} under={UNDER} label={label} onClose={onClose}>
      {(close) => (
        <>
          <div className="menu-head">{head}</div>
          {actions.map(({ stays = false, onPress, ...action }) => (
            <MenuRow
              key={action.icon}
              {...action}
              onPress={() => {
                if (stays) close();
                else onClose();
                onPress();
              }}
            />
          ))}
        </>
      )}
    </Menu>
  );
}
