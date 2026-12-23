// What this device calls itself, for the owner to know it by in the list of devices.
import { t } from "../i18n/index.ts";

type Named = readonly (readonly [name: string, said: RegExp])[];

/** The first that fits: most browsers also say that they are Chrome or Safari. */
const BROWSERS: Named = [
  ["Edge", /\bEdg(?:e|A|iOS)?\//],
  ["Opera", /\bOPR\/|\bOPT\//],
  ["Samsung Internet", /\bSamsungBrowser\//],
  ["Firefox", /\bFirefox\/|\bFxiOS\//],
  ["Chrome", /Chrome\/|\bCriOS\//],
  ["Safari", /\bSafari\//],
];
const SYSTEMS: Named = [
  ["iPhone", /\biPhone\b/],
  ["iPad", /\biPad\b/],
  ["Android", /\bAndroid\b/],
  ["Chromebook", /\bCrOS\b/],
  ["Windows", /\bWindows\b/],
  ["Mac", /\bMacintosh\b/],
  ["Linux", /\bLinux\b/],
];

/** From what the browser says of itself. An iPad says that it is a Mac, and no Mac has a screen that takes touches. */
export function deviceName({ userAgent, maxTouchPoints }: Pick<Navigator, "userAgent" | "maxTouchPoints">): string {
  const first = (names: Named) => names.find(([, said]) => said.test(userAgent))?.[0];
  const browser = first(BROWSERS) ?? t.device.browser;
  const system = first(SYSTEMS);
  if (system === undefined) return browser;
  return t.device.named(browser, system === "Mac" && maxTouchPoints > 1 ? "iPad" : system);
}
