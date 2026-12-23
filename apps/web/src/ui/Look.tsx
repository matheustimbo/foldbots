// "Aparência": the theme of the app in this browser. It follows the device, with the dark the owner prefers at night,
// or stays in the one the owner fixes. Each press is seen at once: there is nothing to save.
import { useId, useSyncExternalStore, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { DARKS, THEMES, chooseDark, chooseTheme, darkChoice, subscribeTheme, themeChoice, type Theme } from "../theme/theme.ts";
import { Icon } from "./Icon.tsx";
import { Page } from "./Page.tsx";

export function Look({ onBack, notice }: { /** Null: the settings are beside it. */ onBack: (() => void) | null; notice: ReactNode }) {
  const choice = useSyncExternalStore(subscribeTheme, themeChoice);
  const dark = useSyncExternalStore(subscribeTheme, darkChoice);
  const id = useId();
  const option = (value: Theme | "device") => <input type="radio" name={`${id}-theme`} value={value} checked={choice === value} onChange={() => chooseTheme(value)} />;
  return (
    <Page title={t.settings.look} back={t.devices.back} onBack={onBack} notice={notice}>
      <div className="page-column" role="radiogroup" aria-label={t.theme.label}>
        <div className="follow">
          <label className="pick">
            {option("device")}
            <span className="pick-mark" />
            <span>
              <b className="fb-text-strong">{t.theme.follow}</b>
              <span className="pick-says fb-text-hint">{t.theme.followSays}</span>
            </span>
          </label>
          {choice === "device" && (
            <div className="night">
              <p id={`${id}-night`} className="fb-text-hint">
                {t.theme.night}
              </p>
              <div className="night-darks" role="radiogroup" aria-labelledby={`${id}-night`}>
                {DARKS.map((each) => (
                  <label key={each} className="night-dark fb-text-choice">
                    <input type="radio" name={`${id}-dark`} value={each} checked={dark === each} onChange={() => chooseDark(each)} />
                    {t.theme[each]}
                  </label>
                ))}
              </div>
            </div>
          )}
        </div>
        <div className="themes">
          {THEMES.map((theme) => (
            <label key={theme} className="theme-card fb-text-strong">
              {option(theme)}
              <Preview theme={theme} />
              {t.theme[theme]}
              <span className="theme-tick">
                <Icon name="check" size={14} stroke={3} />
              </span>
            </label>
          ))}
        </div>
        <p className="only-here fb-text-hint">{t.theme.onlyHere}</p>
      </div>
    </Page>
  );
}

/** Each row of the little home: where it is, whose colour it has and how long its name is. */
const ROWS = [
  { y: 32, bot: "sky", name: 28 },
  { y: 52, bot: "peach", name: 22 },
  { y: 72, bot: "iris", name: 32 },
  { y: 92, bot: "leaf", name: 24 },
] as const;
const PLACES = ["peach", "sun", "iris", "mint"] as const;

/** The home in that theme, whatever theme the page is in: `data-theme` brings its colours. */
const Preview = ({ theme }: { theme: Theme }) => (
  <svg className="theme-preview" data-theme={theme} viewBox="0 0 100 132" aria-hidden="true">
    <rect width="100" height="132" fill="var(--fb-color-list-background)" />
    <rect width="100" height="17" fill="var(--fb-color-top)" />
    <rect x="7" y="6" width="26" height="6" rx="3" fill="var(--fb-color-top-text)" />
    <rect x="5" y="24" width="90" height="84" rx="6" fill="var(--fb-color-sheet)" />
    {ROWS.map(({ y, bot, name }) => (
      <g key={y}>
        <path d={`M9 ${y - 2}h9a2 2 0 0 1 2 2v7l-4 4h-7a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2z`} fill={`var(--fb-bot-${bot})`} />
        <rect x="21" y={y} width={name} height="4" rx="2" fill="var(--fb-color-text)" />
        <rect x="21" y={y + 7} width={name + 14} height="3" rx="1.5" fill="var(--fb-color-faint)" />
      </g>
    ))}
    <rect y="115" width="100" height="17" fill="var(--fb-color-menu-bottom)" />
    {PLACES.map((bot, i) => (
      <circle key={bot} cx={14 + 18 * i} cy="123.5" r="3.2" fill={`var(--fb-bot-${bot})`} />
    ))}
    <rect x="80" y="118.5" width="14" height="10" rx="3" fill="var(--fb-color-new-background)" />
  </svg>
);
