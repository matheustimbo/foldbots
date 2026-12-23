// The plus button and what it opens: at the foot of a phone, beside the button with more room.
import { t } from "../i18n/index.ts";
import { Icon } from "./Icon.tsx";
import { Menu, MenuRow } from "./Menu.tsx";
import { useMissing } from "./Places.tsx";

/** With no bot there is one thing to make. `menu`: the button opens it. */
export function CreateButton({ menu, onOpen }: { menu: boolean; onOpen: (from: HTMLElement) => void }) {
  return (
    <button type="button" className="new-request" aria-label={menu ? t.create.open : t.create.bot.name} aria-haspopup={menu ? "dialog" : undefined} onClick={(e) => onOpen(e.currentTarget)}>
      <Icon name="plus" size={22} stroke={2.1} />
    </button>
  );
}

export function CreateMenu({ from, beside, up, onClose, onBot, onChannel }: { /** What opened it. */ from: HTMLElement; beside: boolean; /** The button is at the foot. */ up: boolean; onClose: () => void; /** Null: the service makes none. */ onBot: (() => void) | null; onChannel: (() => void) | null }) {
  const missing = useMissing();
  return (
    <Menu opener={() => from} beside={beside} over={up} label={t.create.label} onClose={onClose}>
      {(close) => {
        const later = (name: string) => () => {
          close();
          missing(name);
        };
        return (
          <>
            <MenuRow icon="letter" {...t.create.request} off onPress={later(t.create.request.name)} />
            <MenuRow icon="bot" {...t.create.bot} off={onBot === null} onPress={onBot ?? later(t.create.bot.name)} />
            <MenuRow icon="talk" {...t.create.channel} off={onChannel === null} onPress={onChannel ?? later(t.create.channel.name)} />
          </>
        );
      }}
    </Menu>
  );
}
