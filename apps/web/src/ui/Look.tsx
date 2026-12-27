// "Aparência": the theme of the app in this browser. It follows the device, with the dark the owner prefers at night,
// or stays in the one the owner fixes. Each press applies immediately with a radial Motion+ reveal scoped to this pane.
import { FoldieStill } from "@foldbots/foldies";
import type { FoldieLook } from "@foldbots/foldies/description";
import { useEffect, useId, useRef, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { DARKS, THEMES, chooseDark, chooseTheme, darkChoice, subscribeTheme, themeChoice, type Theme } from "../theme/theme.ts";
import { lookOf } from "./face.ts";
import { Icon } from "./Icon.tsx";
import { motion, startThemeWave, stopThemeWave } from "./motion.ts";
import { Page } from "./Page.tsx";

const PREVIEW_LOOKS: Record<Theme, FoldieLook> = {
  dark: lookOf({ shape: "pebble", color: "leaf", eyes: "line", mouth: "none", cheek: "plain", temperament: "calm" }),
  blue: lookOf({ shape: "kite", color: "sky", eyes: "oval", mouth: "smile", cheek: "plain", temperament: "curious" }),
  light: lookOf({ shape: "ears", color: "peach", eyes: "round", mouth: "smile", cheek: "plain", temperament: "lively" }),
};

export function Look({
  back = t.devices.back,
  onBack,
  notice,
}: {
  /** Back button label matching the caller. */
  back?: string;
  /** Null: the settings are beside it. */
  onBack: (() => void) | null;
  notice: ReactNode;
}) {
  const choice = useSyncExternalStore(subscribeTheme, themeChoice);
  const dark = useSyncExternalStore(subscribeTheme, darkChoice);
  const pageRef = useRef<HTMLElement>(null);
  const id = useId();
  useEffect(() => () => stopThemeWave(), []);

  const pickTheme = (value: Theme | "device", source: HTMLElement | null) => {
    const rect = source?.getBoundingClientRect();
    const origin = rect && rect.width > 0 ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 } : null;
    startThemeWave(pageRef.current, origin, () => chooseTheme(value));
    const sample = source?.closest(".theme-card")?.querySelector(".theme-preview");
    if (sample) {
      motion(
        sample,
        [{ transform: "none" }, { offset: 0.45, transform: "scale(1.03) translateY(-2px)" }, { transform: "none" }],
        335,
      );
    }
  };

  const pickDark = (value: (typeof DARKS)[number], source: HTMLElement | null) => {
    const rect = source?.getBoundingClientRect();
    const origin = rect && rect.width > 0 ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 } : null;
    startThemeWave(pageRef.current, origin, () => chooseDark(value));
  };

  const option = (value: Theme | "device") => (
    <input
      type="radio"
      name={`${id}-theme`}
      value={value}
      checked={choice === value}
      onChange={(e) => pickTheme(value, e.currentTarget.closest("label"))}
    />
  );

  return (
    <Page pageRef={pageRef} title={t.settings.look} back={back} onBack={onBack} notice={notice} className="look-page">
      <div className="page-column" role="radiogroup" aria-label={t.theme.label}>
        <div className="follow box">
          <label className="pick follow-row">
            {option("device")}
            <span className="follow-text">
              <b className="fb-text-strong">{t.theme.follow}</b>
              <span className="pick-says fb-text-hint">{t.theme.followSays}</span>
            </span>
            <span className="follow-switch" aria-hidden="true" />
          </label>
          {choice === "device" && (
            <div className="night">
              <p id={`${id}-night`} className="fb-text-hint">
                {t.theme.night}
              </p>
              <div className="night-darks" role="radiogroup" aria-labelledby={`${id}-night`}>
                {DARKS.map((each) => (
                  <label key={each} className="night-dark pill fb-text-choice">
                    <input
                      type="radio"
                      name={`${id}-dark`}
                      value={each}
                      checked={dark === each}
                      onChange={(e) => pickDark(each, e.currentTarget.closest("label"))}
                    />
                    {t.theme[each]}
                  </label>
                ))}
              </div>
            </div>
          )}
        </div>
        <p className="look-cap fb-text-group" aria-hidden="true">
          {t.theme.label}
        </p>
        <div className="themes">
          {THEMES.map((theme) => (
            <label key={theme} className="theme-card fb-text-strong">
              {option(theme)}
              <Preview theme={theme} />
              <span className="theme-label">{t.theme[theme]}</span>
            </label>
          ))}
        </div>
        <p className="only-here fb-text-hint">{t.theme.onlyHere}</p>
      </div>
    </Page>
  );
}

/** Lume theme card preview with a real 47 px Foldie face in the target theme's palette. */
const Preview = ({ theme }: { theme: Theme }) => (
  <span className="theme-preview" data-theme={theme} aria-hidden="true">
    <span className="theme-tick">
      <Icon name="check" size={14} stroke={2.4} />
    </span>
    <span className="theme-face">
      <FoldieStill
        className="avatar"
        style={{ "--avatar-size": "47px" } as CSSProperties}
        look={PREVIEW_LOOKS[theme]}
        state="idle"
        name=""
        size={47}
        decorative
      />
    </span>
    <i />
    <i />
    <em />
  </span>
);
