// The plus button in the floating header and its frosted popover menu.
import { t } from "../i18n/index.ts";
import { Icon } from "./Icon.tsx";
import { Menu, MenuRow } from "./Menu.tsx";
import { useMissing } from "./Places.tsx";

/** With no bot there is one thing to make. `menu`: the button opens it. */
export function CreateButton({ menu, onOpen }: { menu: boolean; onOpen: (from: HTMLElement) => void }) {
  return (
    <button
      type="button"
      className="round glass new-request"
      aria-label={menu ? t.create.open : t.create.bot.name}
      aria-haspopup={menu ? "dialog" : undefined}
      onClick={(e) => onOpen(e.currentTarget)}
    >
      <Icon name="plus" size={21} stroke={1.9} />
    </button>
  );
}

export function CreateMenu({
  from,
  onClose,
  onBot,
  onChannel,
}: {
  /** What opened it. */
  from: HTMLElement;
  onClose: () => void;
  /** Null: the service makes none. */
  onBot: (() => void) | null;
  onChannel: (() => void) | null;
}) {
  const missing = useMissing();
  return (
    <Menu opener={() => from} label={t.create.label} onClose={onClose}>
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
