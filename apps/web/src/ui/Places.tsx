// The places of the app: in the left slide-in drawer, with favorite shortcuts below, and the actions menu near the thumb.
import type { Bot, ChannelId } from "@foldbots/client-contract";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Icon, type IconName } from "./Icon.tsx";
import { Menu, MenuRow } from "./Menu.tsx";
import { Said, calledBy } from "./text.tsx";
import { useToast } from "./toast.ts";

type PlaceName = "bots" | "tasks" | "routines" | "library" | "settings";
/** The places that exist. */
export type OpenPlace = Extract<PlaceName, "bots" | "settings">;

/** How long the notice that a place does not exist stays, in ms. */
const NOTICE_MS = 5000;

const places: readonly { readonly name: PlaceName; readonly icon: IconName }[] = [
  { name: "bots", icon: "bots" },
  { name: "tasks", icon: "tasks" },
  { name: "routines", icon: "routines" },
  { name: "library", icon: "library" },
  { name: "settings", icon: "settings" },
];

const isOpen = (name: PlaceName): name is OpenPlace => name === "bots" || name === "settings";

/** Says that something does not exist in this version. */
export function useMissing(): (place: string) => void {
  const say = useToast();
  return (place) => say(t.places.notYet(place), NOTICE_MS);
}

/** The mark of the app: the bots' own. */
export const Mark = ({ size }: { size: number }) => (
  <svg data-place="bots" className="icon" width={size} height={size} viewBox="0 0 32 32" aria-hidden="true" focusable="false">
    <path className="paper" d="M7 3H25Q29 3 29 7V20L20 29H7Q3 29 3 25V7Q3 3 7 3Z" />
    <path className="paper-light" d="M29 20H23Q20 20 20 23V29Z" />
    <path className="ink-fill" d="M8.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0zM17.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0z" />
    <path className="ink" strokeWidth="2" d="M12.5 20Q15 22.4 17.5 20" />
  </svg>
);

export function DrawerButton({ onOpen }: { onOpen: (from: HTMLElement) => void }) {
  return (
    <button
      type="button"
      className="round glass"
      aria-label={t.places.label}
      aria-haspopup="dialog"
      onClick={(e) => onOpen(e.currentTarget)}
    >
      <Icon name="drawer" size={21} stroke={1.75} />
    </button>
  );
}

export function PlacesDrawer({
  from,
  spaceName,
  here,
  waiting,
  favorites,
  onGo,
  onOpenBot,
  onClose,
}: {
  from: HTMLElement;
  spaceName: string;
  here: OpenPlace;
  waiting: number;
  favorites: readonly { readonly bot: Bot; readonly channelId: ChannelId }[];
  onGo: (place: OpenPlace) => void;
  onOpenBot: (channelId: ChannelId) => void;
  onClose: () => void;
}) {
  const missing = useMissing();
  return (
    <Menu opener={() => from} drawer label={t.places.label} onClose={onClose}>
      {(close) => (
        <nav className="drawer-nav" aria-label={t.places.label}>
          <b className="drawer-title ellipsis">{spaceName}</b>
          <ul>
            {places.map(({ name, icon }) => {
              const word = t.places[name];
              const waits = name === "bots" && waiting > 0;
              return (
                <li key={name}>
                  <button
                    type="button"
                    className="drawer-item"
                    data-place={name}
                    aria-current={name === here ? "page" : undefined}
                    aria-disabled={isOpen(name) ? undefined : true}
                    onClick={() => {
                      if (isOpen(name)) {
                        onClose();
                        onGo(name);
                      } else {
                        close();
                        missing(word);
                      }
                    }}
                  >
                    <Icon name={icon} size={20} stroke={1.75} />
                    <span className="drawer-item-label fb-text-strong">{word}</span>
                    {waits && (
                      <span className="count fb-text-note" aria-hidden="true">
                        {waiting > 99 ? "99+" : waiting}
                      </span>
                    )}
                    {waits && <span className="visually-hidden">, {t.places.waiting(waiting)}</span>}
                  </button>
                </li>
              );
            })}
          </ul>
          {favorites.length > 0 && (
            <>
              <div className="drawer-cap fb-text-group">{t.places.favorites}</div>
              <ul className="drawer-favorites">
                {favorites.map(({ bot, channelId }) => (
                  <li key={bot.botId}>
                    <button
                      type="button"
                      className="drawer-item drawer-fav"
                      onClick={() => {
                        onClose();
                        onOpenBot(channelId);
                      }}
                    >
                      <Avatar bot={bot} size={31} />
                      <Said className="fb-text-strong ellipsis">{calledBy(bot)}</Said>
                      {bot.job !== undefined && <Said className="beside fb-text-aside ellipsis">{bot.name}</Said>}
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
          <button type="button" className="drawer-item drawer-close" onClick={close}>
            <Icon name="close" size={20} stroke={1.75} />
            <span>{t.create.close}</span>
          </button>
        </nav>
      )}
    </Menu>
  );
}

export function ActionsButton({ onOpen }: { onOpen: (from: HTMLElement) => void }) {
  return (
    <button
      type="button"
      className="round glass"
      aria-label={t.places.actions}
      aria-haspopup="dialog"
      onClick={(e) => onOpen(e.currentTarget)}
    >
      <Icon name="actions" size={20} stroke={1.75} />
    </button>
  );
}

export function ActionsMenu({
  from,
  onClose,
  onBot,
  onChannel,
  onSearch,
  onLook,
}: {
  from: HTMLElement;
  onClose: () => void;
  onBot: (() => void) | null;
  onChannel: (() => void) | null;
  onSearch: () => void;
  onLook: () => void;
}) {
  const missing = useMissing();
  return (
    <Menu opener={() => from} over label={t.places.actions} onClose={onClose}>
      {(close) => {
        const later = (name: string) => () => {
          close();
          missing(name);
        };
        return (
          <>
            <div className="menu-title fb-text-strong">{t.places.actions}</div>
            <MenuRow icon="plus" name={t.create.bot.name} off={onBot === null} onPress={onBot ?? later(t.create.bot.name)} />
            <MenuRow icon="talk" name={t.create.channel.name} off={onChannel === null} onPress={onChannel ?? later(t.create.channel.name)} />
            <MenuRow
              icon="search"
              name={t.home.openSearch}
              onPress={() => {
                onClose();
                requestAnimationFrame(onSearch);
              }}
            />
            <MenuRow
              icon="settings"
              name={t.settings.look}
              onPress={() => {
                onClose();
                onLook();
              }}
            />
          </>
        );
      }}
    </Menu>
  );
}

export function NewRequest() {
  const missing = useMissing();
  return (
    <button type="button" className="round glass new-request" aria-label={t.places.newRequest} aria-disabled onClick={() => missing(t.places.newRequest)}>
      <Icon name="plus" size={21} stroke={1.9} />
    </button>
  );
}
