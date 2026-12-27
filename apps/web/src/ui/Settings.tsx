// The owner's settings, in the place of the home: each is a row inside a quiet wash group under a floating header.
// What a row opens stands over it on a phone, and beside it with more room.
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { subscribeTheme, themeChoice } from "../theme/theme.ts";
import { Icon, type IconName } from "./Icon.tsx";

/** What a row opens. */
type Setting = "devices" | "update" | "look";

export interface SettingsProps {
  /** How many devices may open the app. Null: the service does not say. */
  devices: number | null;
  /** What the row of updates says under its name, and whether a newer version is known. Null: the service does not update from here. */
  update: { readonly says: string; readonly fresh: boolean } | null;
  /** What is open beside the list. */
  open: Setting | null;
  /** What the owner comes back from. */
  back: Setting | null;
  onBack: () => void;
  onDevices: () => void;
  onUpdate: () => void;
  onLook: () => void;
  notice: ReactNode;
}

export function Settings({ devices, update, open, back, onBack, onDevices, onUpdate, onLook, notice }: SettingsProps) {
  const row = useRef<HTMLButtonElement>(null);
  const theme = useSyncExternalStore(subscribeTheme, themeChoice);
  const [arrivedBack] = useState(back);
  useEffect(() => {
    // It was in what went away, and not on the place that was pressed.
    if (arrivedBack !== null && document.activeElement === document.body) row.current?.focus({ preventScroll: true });
  }, [arrivedBack]);
  return (
    <>
      <header className="top settings-top">
        <button type="button" className="round glass" aria-label={t.conversation.back} onClick={onBack}>
          <Icon name="chevronLeft" size={22} stroke={1.9} />
        </button>
        <h1 className="top-name fb-text-space ellipsis" tabIndex={-1}>
          {t.settings.title}
        </h1>
        <span className="space" aria-hidden="true" />
      </header>
      <div className="list settings">
        {notice}
        <ul className="rows box">
          {devices !== null && (
            <li>
              <button type="button" ref={arrivedBack === "devices" ? row : undefined} className="row setting" data-bot="channel" aria-current={open === "devices" ? "true" : undefined} onClick={onDevices}>
                <Inside icon="phone" name={t.settings.devices} says={t.settings.canOpen(devices)} />
              </button>
            </li>
          )}
          {update !== null && (
            <li>
              <button type="button" ref={arrivedBack === "update" ? row : undefined} className="row setting" data-bot="channel" aria-current={open === "update" ? "true" : undefined} onClick={onUpdate}>
                <Inside icon="update" name={t.update.title} says={update.says} aside={update.fresh && t.update.row.fresh} />
              </button>
            </li>
          )}
          <li>
            <button type="button" ref={arrivedBack === "look" ? row : undefined} className="row setting" data-bot="channel" aria-current={open === "look" ? "true" : undefined} onClick={onLook}>
              <Inside icon="theme" name={t.settings.look} says={theme === "device" ? t.theme.asDevice : t.theme[theme]} />
            </button>
          </li>
        </ul>
      </div>
    </>
  );
}

const Inside = ({ icon, name, says, aside }: { icon: IconName; name: string; says: string; aside?: ReactNode }) => (
  <>
    <span className="row-face">
      <Plate icon={icon} />
    </span>
    <span className="row-text">
      <span className="fb-text-strong wraps">{name}</span>
      <span className="row-hint fb-text-hint wraps">{says}</span>
    </span>
    {aside !== undefined && aside !== false && <span className="setting-aside fb-text-hint-strong">{aside}</span>}
    <Icon name="chevronRight" size={18} stroke={2.1} className="setting-arrow" />
  </>
);

/** Neutral icon plate for non-bot rows. */
export const Plate = ({ icon }: { icon: IconName }) => (
  <span className="plate">
    <Icon name={icon} size={20} stroke={1.75} />
  </span>
);
