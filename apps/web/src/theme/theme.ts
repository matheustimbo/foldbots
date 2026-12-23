// The page follows the device between light and dark, by the media query in tokens.css. The owner
// chooses which dark, and this browser remembers it. The browser is told the scheme with `only`:
// without it, it may repaint the text of a page it takes for the other scheme.

export type Dark = "dark" | "blue";
export const DARKS: readonly Dark[] = ["dark", "blue"];

const KEY = "foldbots.dark";
/** The colour above the page, on a phone: `themes.*.color.top` in design/tokens.json. */
export const TOP = { dark: "#F3EFE6", blue: "#161D2B", light: "#EAEBEE" } as const;

let chosen: Dark | null = null;
const listeners = new Set<() => void>();
const light = () => window.matchMedia("(prefers-color-scheme: light)");

/** What the owner chose, in this visit or before it. A browser that keeps nothing starts at the first. */
export function darkChoice(): Dark {
  if (chosen !== null) return chosen;
  try {
    return localStorage.getItem(KEY) === "blue" ? "blue" : "dark";
  } catch {
    return "dark";
  }
}

/** The device is light now. */
export const isLight = (): boolean => light().matches;

export function chooseDark(dark: Dark): void {
  chosen = dark;
  try {
    localStorage.setItem(KEY, dark);
  } catch {
    // Kept for this visit only.
  }
  show();
  for (const notify of listeners) notify();
}

/** Tells of a choice of the owner, and of the device turning light or dark. */
export function subscribeDark(notify: () => void): () => void {
  const device = light();
  listeners.add(notify);
  device.addEventListener("change", notify);
  return () => {
    listeners.delete(notify);
    device.removeEventListener("change", notify);
  };
}

function show(): void {
  const dark = darkChoice();
  document.documentElement.dataset.dark = dark;
  say("color-scheme", isLight() ? "only light" : "only dark");
  say("theme-color", TOP[isLight() ? "light" : dark]);
}

function say(name: string, content: string): void {
  document.querySelector(`meta[name="${name}"]`)?.setAttribute("content", content);
}

/** Applies the owner's choice now, and the device's each time it changes. Returns what stops it. */
export function followDevice(): () => void {
  const device = light();
  show();
  device.addEventListener("change", show);
  return () => {
    device.removeEventListener("change", show);
    chosen = null;
  };
}
