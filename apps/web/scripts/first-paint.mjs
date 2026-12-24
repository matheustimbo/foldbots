// The first paint of a page, in the theme that the owner fixed against what the device says. The app's own code is held
// back meanwhile, as on a slow device: what the page shows then, it shows by itself.

/** Each theme that a device can be against, and that device. */
export const AGAINST = [["light", "dark"], ["dark", "light"], ["blue", "light"], ["blue", "dark"]];

const look = (page) =>
  page.evaluate(() => {
    const said = (name) => document.querySelector(`meta[name="${name}"]`).content;
    return [getComputedStyle(document.body).backgroundColor, getComputedStyle(document.documentElement).colorScheme, said("color-scheme"), said("theme-color")].join(", ");
  });

/** Loads the page again with `theme` fixed on a device that is `device`. Gives what it shows at its first paint, and what it shows with the app. */
export async function firstPaint(page, theme, device) {
  await page.emulateMedia({ colorScheme: device });
  await page.evaluate((chosen) => localStorage.setItem("foldbots.theme", chosen), theme);
  const isApp = /\/assets\/.*\.js$/;
  let held = 0;
  let letGo;
  const free = new Promise((resolve) => (letGo = resolve));
  await page.route(isApp, async (route) => {
    held++;
    await free;
    await route.continue();
  });
  await page.reload({ waitUntil: "commit" });
  await page.waitForFunction(() => document.body !== null && performance.getEntriesByName("first-paint").length > 0);
  const first = await look(page);
  const isAlone = held > 0 && (await page.evaluate(() => document.getElementById("root").childElementCount === 0));
  letGo();
  await page.locator("h1").first().waitFor();
  await page.unroute(isApp);
  return { isAlone, first, then: await look(page) };
}
