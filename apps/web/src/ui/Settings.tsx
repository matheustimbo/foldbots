// The owner's settings, in the place of the home: each is a row. What a row opens stands over it on a phone, and beside
// it with more room.
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { DARKS, chooseDark, darkChoice, isLight, subscribeDark } from "../theme/theme.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { NewRequest } from "./Places.tsx";

export interface SettingsProps {
  /** How many devices may open the app. Null: the service does not say. */
  devices: number | null;
  /** The new request is at the top, not at the foot. */
  side: boolean;
  /** The devices are open beside the list. */
  open: boolean;
  /** The owner comes back from the devices. */
  back: boolean;
  onDevices: () => void;
  notice: ReactNode;
}

export function Settings({ devices, side, open, back, onDevices, notice }: SettingsProps) {
  const row = useRef<HTMLButtonElement>(null);
  const [look, setLook] = useState(false);
  const dark = useSyncExternalStore(subscribeDark, darkChoice);
  const light = useSyncExternalStore(subscribeDark, isLight);
  const [arrivedBack] = useState(back);
  useEffect(() => {
    // It was in what went away, and not on the place that was pressed.
    if (arrivedBack && document.activeElement === document.body) row.current?.focus({ preventScroll: true });
  }, [arrivedBack]);
  return (
    <>
      <header className="top">
        <h1 className="top-name fb-text-space ellipsis">{t.settings.title}</h1>
        {side && <NewRequest />}
      </header>
      <div className="list settings">
        {notice}
        <ul className="rows">
          {devices !== null && (
            <li>
              <button type="button" ref={row} className="row setting" data-bot="channel" aria-current={open ? "true" : undefined} onClick={onDevices}>
                <Inside icon="phone" name={t.settings.devices} says={t.settings.canOpen(devices)} />
              </button>
            </li>
          )}
          <li>
            <button type="button" className="row setting" aria-expanded={look} onClick={() => setLook(!look)}>
              <Inside icon="theme" name={t.settings.look} says={light ? t.settings.light : t.theme[dark]} arrow={look ? "chevronDown" : "chevronRight"} />
            </button>
            {look && <ThemeChoice />}
          </li>
        </ul>
      </div>
    </>
  );
}

const Inside = ({ icon, name, says, arrow = "chevronRight" }: { icon: IconName; name: string; says: string; arrow?: IconName }) => (
  <>
    <span className="row-face">
      <Plate icon={icon} />
    </span>
    <span className="row-text">
      <span className="fb-text-strong wraps">{name}</span>
      <span className="row-hint fb-text-hint wraps">{says}</span>
    </span>
    <Icon name={arrow} size={18} stroke={2.2} className="setting-arrow" />
  </>
);

/** What is no bot has a neutral plate: the colour stays with them. */
export const Plate = ({ icon }: { icon: IconName }) => (
  <span className="plate">
    <Icon name={icon} size={21} stroke={1.8} />
  </span>
);

/** Which dark the page uses when the device is dark. */
function ThemeChoice() {
  const dark = useSyncExternalStore(subscribeDark, darkChoice);
  return (
    <fieldset className="theme-choice" aria-describedby="theme-hint">
      <legend className="fb-text-group">{t.theme.label}</legend>
      <div className="theme-options">
        {DARKS.map((choice) => (
          <label key={choice} className="theme-option fb-text-group">
            <input type="radio" name="theme" checked={dark === choice} onChange={() => chooseDark(choice)} />
            {t.theme[choice]}
          </label>
        ))}
      </div>
      <p id="theme-hint" className="fb-text-situation">
        {t.theme.follows}
      </p>
    </fieldset>
  );
}
