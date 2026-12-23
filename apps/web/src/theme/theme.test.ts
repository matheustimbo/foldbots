import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import early from "../../public/theme.js?raw";
import tokens from "../../../../design/tokens.json";
import { TOP, chooseDark, chooseTheme, darkChoice, followDevice, subscribeTheme, themeChoice, themeNow } from "./theme.ts";

const HEAD = page.slice(page.indexOf("<head>") + 6, page.indexOf("</head>"));
let light = false;
let watching: Set<() => void>;
const stops: (() => void)[] = [];
/** The device turns light or dark, with the page open. */
const turns = (to: "light" | "dark") => {
  light = to === "light";
  for (const notify of watching) notify();
};

beforeEach(() => {
  light = false;
  watching = new Set();
  document.head.innerHTML = HEAD;
  vi.stubGlobal("matchMedia", (query: string) => ({
    get matches() {
      return query === "(prefers-color-scheme: light)" && light;
    },
    addEventListener: (_: string, notify: () => void) => void watching.add(notify),
    removeEventListener: (_: string, notify: () => void) => void watching.delete(notify),
  }));
});
afterEach(() => {
  for (const stop of stops.splice(0)) stop();
  vi.unstubAllGlobals();
  localStorage.clear();
  delete document.documentElement.dataset.theme;
  document.head.innerHTML = "";
});

const said = () => ["color-scheme", "theme-color"].map((name) => document.querySelector<HTMLMetaElement>(`meta[name="${name}"]`)?.content);
/** The theme the stylesheet gives the page, and what the browser is told of it. */
const shown = () => [document.documentElement.dataset.theme, ...said()];
const start = () => void stops.push(followDevice());
/** The page loads again: only what the browser keeps is left. */
const reload = () => {
  for (const stop of stops.splice(0)) stop();
  delete document.documentElement.dataset.theme;
  start();
};
/** Another tab of this browser chose. */
const elsewhere = (key: string, value: string) => {
  localStorage.setItem(key, value);
  window.dispatchEvent(new StorageEvent("storage", { key }));
};
const DARK = ["dark", "only dark", "#F3EFE6"];
const BLUE = ["blue", "only dark", "#161D2B"];
const LIGHT = ["light", "only light", "#EAEBEE"];

it("follows the device from the first visit on, and changes with it while the page is open", () => {
  start();
  expect([themeChoice(), themeNow()]).toEqual(["device", "dark"]);
  expect(shown()).toEqual(DARK);
  turns("light");
  expect(shown()).toEqual(LIGHT);
  turns("dark");
  expect(shown()).toEqual(DARK);
});

it("remembers which dark the owner chose, also through a light day", () => {
  start();
  chooseDark("blue");
  expect([themeChoice(), darkChoice(), ...shown()]).toEqual(["device", "blue", ...BLUE]);
  light = true;
  reload();
  expect([darkChoice(), ...shown()]).toEqual(["blue", ...LIGHT]);
  turns("dark");
  expect(shown()).toEqual(BLUE);
});

it.each([["dark", DARK], ["blue", BLUE], ["light", LIGHT]] as const)("stays in the theme the owner fixed, %s, whatever the device does, and after a reload", (theme, is) => {
  start();
  chooseTheme(theme);
  expect([themeChoice(), ...shown()]).toEqual([theme, ...is]);
  turns("light");
  expect(shown()).toEqual(is);
  turns("dark");
  expect(shown()).toEqual(is);
  reload();
  expect([themeChoice(), ...shown()]).toEqual([theme, ...is]);
});

it("goes back to the device, with the dark that was fixed last", () => {
  start();
  chooseTheme("blue");
  chooseTheme("light");
  expect(darkChoice()).toBe("blue");
  chooseTheme("device");
  expect([themeChoice(), ...shown()]).toEqual(["device", ...BLUE]);
  turns("light");
  expect(shown()).toEqual(LIGHT);
});

it("follows what another tab of this browser chose, and tells who shows it", () => {
  start();
  const told = vi.fn();
  stops.push(subscribeTheme(told));
  elsewhere("foldbots.theme", "light");
  expect([themeChoice(), ...shown()]).toEqual(["light", ...LIGHT]);
  expect(told).toHaveBeenCalledTimes(1);
  elsewhere("foldbots.theme", "device");
  elsewhere("foldbots.dark", "blue");
  expect(shown()).toEqual(BLUE);
  told.mockClear();
  elsewhere("foldbots.deviceOrder", "author");
  expect(told).not.toHaveBeenCalled();
});

it("follows another tab that cleared all the browser kept", () => {
  start();
  chooseTheme("light");
  localStorage.clear();
  window.dispatchEvent(new StorageEvent("storage", { key: null }));
  expect([themeChoice(), ...shown()]).toEqual(["device", ...DARK]);
});

it("works for this visit in a browser that keeps nothing", () => {
  vi.stubGlobal("localStorage", { getItem: () => { throw new Error("denied"); }, setItem: () => { throw new Error("denied"); }, clear: () => {} });
  start();
  expect(shown()).toEqual(DARK);
  chooseTheme("light");
  expect([themeChoice(), ...shown()]).toEqual(["light", ...LIGHT]);
  chooseTheme("device");
  chooseDark("blue");
  expect([themeChoice(), darkChoice(), ...shown()]).toEqual(["device", "blue", ...BLUE]);
});

it("works for this visit in a browser that has no more room, over what it kept before", () => {
  localStorage.setItem("foldbots.theme", "light");
  start();
  const full = localStorage;
  vi.stubGlobal("localStorage", { getItem: (key: string) => full.getItem(key), setItem: () => { throw new Error("full"); }, clear: () => {} });
  chooseTheme("blue");
  expect([themeChoice(), ...shown()]).toEqual(["blue", ...BLUE]);
});

it("takes no value it does not know", () => {
  localStorage.setItem("foldbots.dark", "purple");
  localStorage.setItem("foldbots.theme", "sepia");
  start();
  expect([themeChoice(), darkChoice(), ...shown()]).toEqual(["device", "dark", ...DARK]);
});

it("colours the bar above the page as the top of each theme", () => {
  const { dark, blue, light: day } = tokens.themes;
  expect(TOP).toEqual({ dark: dark.color.top, blue: blue.color.top, light: day.color.top });
});

describe("before the app is there", () => {
  /** The page as it is served, and then the script in its head. */
  const paint = () => {
    delete document.documentElement.dataset.theme;
    document.head.innerHTML = HEAD;
    window.eval(early);
    return shown();
  };

  it.each(["light", "dark"] as const)("a device that is %s shows from the first paint what the app then shows, whatever was chosen", (device) => {
    light = device === "light";
    for (const theme of [null, "dark", "blue", "light", "device", "sepia"]) {
      for (const dark of [null, "dark", "blue", "light"]) {
        localStorage.clear();
        if (theme !== null) localStorage.setItem("foldbots.theme", theme);
        if (dark !== null) localStorage.setItem("foldbots.dark", dark);
        const first = paint();
        reload();
        expect(first, `${theme} and ${dark}`).toEqual(shown());
      }
    }
  });

  it("follows the device in a browser that keeps nothing", () => {
    light = true;
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new Error("denied");
      },
    });
    expect(paint()).toEqual(LIGHT);
    vi.unstubAllGlobals();
  });

  it("is a plain script in the head, over the app's own", () => {
    expect(HEAD).toContain('<script src="/theme.js"></script>');
  });
});
