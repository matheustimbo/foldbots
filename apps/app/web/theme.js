// Shows the owner's theme before the first paint. The page loads it as a plain script of its own, which stops the parser:
// the app starts only after the page was painted, and a service that allows no inline script serves this one.
// It says once what lib/platform/device_web.dart goes on saying, and test/web_shell_test.dart holds the two to the same.
{
  const read = (key) => {
    try {
      return localStorage.getItem(key);
    } catch {
      return null; // a browser that keeps nothing follows the device
    }
  };
  const TOP = { dark: "#F3EFE6", blue: "#161D2B", light: "#EAEBEE" };
  const chosen = read("foldbots.theme");
  const dark = read("foldbots.dark") === "blue" ? "blue" : "dark";
  const theme = Object.keys(TOP).find((name) => name === chosen) ?? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : dark);
  const say = (name, content) => document.querySelector(`meta[name="${name}"]`)?.setAttribute("content", content);
  document.documentElement.dataset.theme = theme;
  say("color-scheme", theme === "light" ? "only light" : "only dark");
  say("theme-color", TOP[theme]);
}
