import { afterEach, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import tokens from "../../../../design/tokens.json";
import { TOP, chooseDark, darkChoice, followDevice } from "./theme.ts";

let light = false;
let changed: () => void = () => {};
const stops: (() => void)[] = [];

beforeEach(() => {
  light = false;
  document.head.innerHTML = page.slice(page.indexOf("<head>") + 6, page.indexOf("</head>"));
  vi.stubGlobal("matchMedia", (query: string) => ({
    get matches() {
      return query === "(prefers-color-scheme: light)" && light;
    },
    addEventListener: (_: string, notify: () => void) => (changed = notify),
    removeEventListener: () => {},
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  for (const stop of stops.splice(0)) stop();
  localStorage.clear();
  delete document.documentElement.dataset.dark;
  document.head.innerHTML = "";
});

const said = () => ["color-scheme", "theme-color"].map((name) => document.querySelector<HTMLMetaElement>(`meta[name="${name}"]`)?.content);
const start = () => void stops.push(followDevice());

it("tells the browser the scheme of the device, and tells it again when it changes", () => {
  start();
  expect(said()).toEqual(["only dark", "#F3EFE6"]);
  light = true;
  changed();
  expect(said()).toEqual(["only light", "#EAEBEE"]);
  light = false;
  changed();
  expect(said()).toEqual(["only dark", "#F3EFE6"]);
});

it("remembers which dark the owner chose, also through a light day", () => {
  start();
  expect([darkChoice(), document.documentElement.dataset.dark]).toEqual(["dark", "dark"]);
  chooseDark("blue");
  expect([darkChoice(), document.documentElement.dataset.dark, ...said()]).toEqual(["blue", "blue", "only dark", "#161D2B"]);
  stops.pop()?.();
  delete document.documentElement.dataset.dark;
  light = true;
  start();
  expect([darkChoice(), ...said()]).toEqual(["blue", "only light", "#EAEBEE"]);
  light = false;
  changed();
  expect([document.documentElement.dataset.dark, ...said()]).toEqual(["blue", "only dark", "#161D2B"]);
});

it("works in a browser that keeps nothing, and takes no value it does not know", () => {
  localStorage.setItem("foldbots.dark", "purple");
  start();
  expect(darkChoice()).toBe("dark");
  vi.stubGlobal("localStorage", { getItem: () => { throw new Error("denied"); }, setItem: () => { throw new Error("denied"); } });
  chooseDark("blue");
  expect(darkChoice()).toBe("blue");
});

it("colours the bar above the page as the top of each theme", () => {
  const { dark, blue, light: day } = tokens.themes;
  expect(TOP).toEqual({ dark: dark.color.top, blue: blue.color.top, light: day.color.top });
});
