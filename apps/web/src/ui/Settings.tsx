// The owner's settings, in the place of the home: each is a row. What a row opens stands over it on a phone, and beside
// it with more room.
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { DARKS, chooseDark, darkChoice, isLight, subscribeDark } from "../theme/theme.ts";
import { Icon, type IconName } from "./Icon.tsx";

export interface SettingsProps {
  /** How many devices may open the app. Null: the service does not say. */
  devices: number | null;
  /** The plus button, when it is at the top. */
  plus: ReactNode;
  /** What the row of updates says under its name, and whether a newer version is known. Null: the service does not update from here. */
  update: { readonly says: string; readonly fresh: boolean } | null;
  /** What is open beside the list. */
  open: "devices" | "update" | null;
  /** The row whose page the owner comes back from. */
  back: "devices" | "update" | null;
  onDevices: () => void;
  onUpdate: () => void;
  notice: ReactNode;
}

export function Settings({ devices, update, plus, open, back, onDevices, onUpdate, notice }: SettingsProps) {
  const devicesRow = useRef<HTMLButtonElement>(null);
  const updateRow = useRef<HTMLButtonElement>(null);
  const [look, setLook] = useState(false);
  const dark = useSyncExternalStore(subscribeDark, darkChoice);
  const light = useSyncExternalStore(subscribeDark, isLight);
  const [arrivedBack] = useState(back);
  useEffect(() => {
    // It was in what went away, and not on the place that was pressed.
    if (arrivedBack === null || document.activeElement !== document.body) return;
    (arrivedBack === "devices" ? devicesRow : updateRow).current?.focus({ preventScroll: true });
  }, [arrivedBack]);
  return (
    <>
      <header className="top">
        <h1 className="top-name fb-text-space ellipsis">{t.settings.title}</h1>
        {plus}
      </header>
      <div className="list settings">
        {notice}
        <ul className="rows">
          {devices !== null && (
            <li>
              <button type="button" ref={devicesRow} className="row setting" data-bot="channel" aria-current={open === "devices" ? "true" : undefined} onClick={onDevices}>
                <Inside icon="phone" name={t.settings.devices} says={t.settings.canOpen(devices)} />
              </button>
            </li>
          )}
          {update !== null && (
            <li>
              <button type="button" ref={updateRow} className="row setting" data-bot="channel" aria-current={open === "update" ? "true" : undefined} onClick={onUpdate}>
                <Inside icon="update" name={t.update.title} says={update.says} aside={update.fresh && t.update.row.fresh} />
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

const Inside = ({ icon, name, says, aside, arrow = "chevronRight" }: { icon: IconName; name: string; says: string; aside?: ReactNode; arrow?: IconName }) => (
  <>
    <span className="row-face">
      <Plate icon={icon} />
    </span>
    <span className="row-text">
      <span className="fb-text-strong wraps">{name}</span>
      <span className="row-hint fb-text-hint wraps">{says}</span>
    </span>
    {aside !== undefined && aside !== false && <span className="setting-aside fb-text-hint-strong">{aside}</span>}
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
