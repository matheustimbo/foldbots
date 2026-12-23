// The page's theme. It follows the device between light and dark until the owner fixes one of the three, and the owner
// chooses which dark it uses at night. Both choices stay in this browser, and its tabs share them. The stylesheet goes
// by `data-theme`, which this writes. The browser is told the scheme with `only`: without it, it may repaint the text
// of a page it takes for the other scheme. The first paint comes before this runs: public/theme.js shows the theme for it.

export const THEMES = ["dark", "blue", "light"] as const;
export type Theme = (typeof THEMES)[number];
export type Dark = Exclude<Theme, "light">;
export const DARKS: readonly Dark[] = ["dark", "blue"];
/** `device`: light or dark as the device is. */
export type ThemeChoice = Theme | "device";

const THEME_KEY = "foldbots.theme";
const DARK_KEY = "foldbots.dark";
/** The colour above the page, on a phone: `themes.*.color.top` in design/tokens.json. */
export const TOP: Readonly<Record<Theme, string>> = { dark: "#F3EFE6", blue: "#161D2B", light: "#EAEBEE" };

/** What the owner chose and the browser would not keep: it lasts for this visit. */
const unkept = new Map<string, string>();
const listeners = new Set<() => void>();
const light = () => window.matchMedia("(prefers-color-scheme: light)");

function read(key: string): string | null {
  const held = unkept.get(key);
  if (held !== undefined) return held;
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function keep(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
    unkept.delete(key);
  } catch {
    unkept.set(key, value);
  }
}

export const themeChoice = (): ThemeChoice => THEMES.find((theme) => theme === read(THEME_KEY)) ?? "device";

/** The dark the page uses while it follows the device. */
export const darkChoice = (): Dark => (read(DARK_KEY) === "blue" ? "blue" : "dark");

/** The theme on screen. */
export function themeNow(): Theme {
  const choice = themeChoice();
  if (choice !== "device") return choice;
  return light().matches ? "light" : darkChoice();
}

/** A dark that is fixed is also the one to come back to when the page follows the device again. */
export function chooseTheme(choice: ThemeChoice): void {
  keep(THEME_KEY, choice);
  if (choice === "dark" || choice === "blue") keep(DARK_KEY, choice);
  changed();
}

export function chooseDark(dark: Dark): void {
  keep(DARK_KEY, dark);
  changed();
}

function changed(): void {
  show();
  for (const notify of listeners) notify();
}

/** Tells of a choice of the owner, in this tab or another, and of the device turning light or dark. */
export function subscribeTheme(notify: () => void): () => void {
  const device = light();
  const elsewhere = ({ key }: StorageEvent) => {
    if (key === THEME_KEY || key === DARK_KEY || key === null) notify();
  };
  listeners.add(notify);
  device.addEventListener("change", notify);
  window.addEventListener("storage", elsewhere);
  return () => {
    listeners.delete(notify);
    device.removeEventListener("change", notify);
    window.removeEventListener("storage", elsewhere);
  };
}

function show(): void {
  const theme = themeNow();
  document.documentElement.dataset.theme = theme;
  say("color-scheme", theme === "light" ? "only light" : "only dark");
  say("theme-color", TOP[theme]);
}

function say(name: string, content: string): void {
  document.querySelector(`meta[name="${name}"]`)?.setAttribute("content", content);
}

/** Shows the theme now, and each time it changes. Returns what stops it. */
export function followDevice(): () => void {
  show();
  const stop = subscribeTheme(show);
  return () => {
    stop();
    unkept.clear();
  };
}
