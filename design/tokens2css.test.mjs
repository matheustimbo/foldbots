import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { coloursOf, tokensToCss } from "./tokens2css.mjs";

const read = (path) => JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8"));
const tokens = read("./tokens.json");
const { paints } = read("../packages/foldies/data/geometry.json");
const css = tokensToCss(tokens, paints);
const themes = Object.fromEntries(["dark", "blue", "light"].map((name) => [name, coloursOf(tokens, paints, name)]));

const luminance = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
};
/** `#RRGGBBAA` as it shows over an opaque ground. */
const over = (hex, ground) => {
  const at = (from, i) => parseInt(from.slice(i, i + 2), 16);
  const alpha = hex.length === 9 ? at(hex, 7) / 255 : 1;
  return `#${[1, 3, 5].map((i) => Math.round(at(ground, i) + (at(hex, i) - at(ground, i)) * alpha).toString(16).padStart(2, "0")).join("")}`;
};
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

test("a bot has one colour, the one its face is painted with", () => {
  for (const [name, hex] of Object.entries(paints)) assert.ok(css.includes(`--fb-bot-${name}: ${hex};`), name);
  const own = JSON.stringify(tokens).toUpperCase();
  for (const [name, hex] of Object.entries(paints)) assert.ok(!own.includes(hex), `tokens.json has its own ${name}`);
});

test("a bot's colour is on its face, its send button and its own actions, and on nothing else of its conversation", () => {
  for (const [theme, { rows, talks }] of Object.entries(themes)) {
    for (const [bot, hex] of Object.entries(paints)) {
      const { send, sendText, action, actionText, ...rest } = talks[bot];
      assert.deepEqual([send, sendText, action, actionText], [hex, "#131E29", hex, "#111C28"], `${theme} ${bot}`);
      assert.deepEqual(rest, (({ send: _, sendText: _s, action: _a, actionText: _t, ...others }) => others)(talks.channel), `${theme} ${bot}`);
      assert.deepEqual(rows[bot], rows.channel, `${theme} ${bot} row`);
    }
  }
});

test("the themes are the ones the owner approved", () => {
  const is = (theme) => {
    const { color: c, talks } = themes[theme];
    return [talks.channel.background, c.listBackground, c.text, c.hint, c.faint, c.wash, c.edge, c.glass, c.brand, talks.channel.own, c.finished, c.stopped];
  };
  assert.deepEqual(is("blue"), ["#101824", "#0E1621", "#F2F5FA", "#A4B0C2", "#8595AA", "#FFFFFF0B", "#D2E4FF1B", "#253143CC", "#ABCCFF", "#263C59", "#97DABF", "#FFB3B2"]);
  assert.deepEqual(is("dark"), ["#141416", "#101012", "#F2F5FA", "#AFAFB8", "#8595AA", "#FFFFFF0B", "#D2E4FF1B", "#2A2A2ACC", "#EEEEFA", "#353538", "#97DABF", "#FFB3B2"]);
  assert.deepEqual(is("light"), ["#F9FAFC", "#F0F3F7", "#172337", "#526177", "#526177", "#17253D0B", "#23374920", "#FFFFFFC9", "#224E90", "#E0EBFC", "#146149", "#A8283B"]);
});

test("every text meets WCAG AA (4.5:1) on every surface it sits on, in the three themes", () => {
  const low = [];
  const check = (where, text, surface) => {
    if (contrast(text, surface) < 4.5) low.push(`${where}: ${text} on ${surface}: ${contrast(text, surface).toFixed(2)}`);
  };
  for (const [theme, { color: c, rows, talks }] of Object.entries(themes)) {
    for (const text of ["text", "hintStrong", "hint", "faint", "question", "stopped", "finished", "working"]) {
      for (const surface of ["listBackground", "sheet", "hover", "emptySide"]) check(`${theme} ${text}/${surface}`, c[text], c[surface]);
    }
    for (const surface of ["top", "menuBottom", "menuSide", "placeMarkBottom", "placeMarkSide"]) check(`${theme} topText/${surface}`, c.topText, c[surface]);
    for (const surface of ["top", "menuBottom", "menuSide"]) check(`${theme} place/${surface}`, c.place, c[surface]);
    check(`${theme} count`, c.countText, c.countBackground);
    check(`${theme} toast`, c.toastText, c.toast);
    for (const surface of ["plate", "removeButton"]) check(`${theme} text/${surface}`, c.text, c[surface]);
    for (const [bot, row] of Object.entries(rows)) {
      for (const text of ["text", "hintStrong", "hint", "faintSelected", "question", "stoppedTalk", "finished", "working"]) check(`${theme} ${bot} row ${text}`, c[text], row.selected);
      if (bot !== "channel") check(`${theme} ${bot} speaker`, row.speaker, talks.channel.background);
    }
    for (const [bot, talk] of Object.entries(talks)) {
      for (const surface of ["top", "background", "balloon", "panel"]) {
        check(`${theme} ${bot} text/${surface}`, c.text, talk[surface]);
        check(`${theme} ${bot} support/${surface}`, talk.support, talk[surface]);
        check(`${theme} ${bot} stopped/${surface}`, c.stoppedTalk, talk[surface]);
      }
      check(`${theme} ${bot} dates`, talk.dates, talk.background);
      check(`${theme} ${bot} own`, talk.ownText, talk.own);
      check(`${theme} ${bot} answer`, talk.answerText, talk.answer);
      check(`${theme} ${bot} strong`, talk.strongText, talk.strong);
      check(`${theme} ${bot} letter title`, talk.letterTitle, talk.balloon);
    }
  }
  // What passes behind a glass control is a text of the page at worst, so its words are held to that too.
  for (const [theme, { color: c, talks }] of Object.entries(themes)) {
    const page = talks.channel.background;
    for (const behind of [page, c.listBackground, c.sheet]) {
      for (const text of ["text", "hint"]) check(`${theme} ${text}/glass`, c[text], over(c.glass, behind));
      for (const text of ["text", "hint", "brand"]) check(`${theme} ${text}/wash`, c[text], over(c.wash, behind));
    }
    check(`${theme} removed`, c.stopped, over(tokens.sign.removed, over(c.wash, page)));
    check(`${theme} added`, c.finished, over(tokens.sign.added, over(c.wash, page)));
    for (const [bot, talk] of Object.entries(talks)) {
      check(`${theme} ${bot} send`, talk.sendText, talk.send);
      check(`${theme} ${bot} action`, talk.actionText, talk.action);
    }
  }
  assert.deepEqual(low, []);
});

test("the line around a field and the one of a pressed choice are told from what they sit on (3:1), in the three themes", () => {
  for (const [theme, { color: c, talks }] of Object.entries(themes)) {
    for (const surface of [talks.channel.balloon, c.sheet]) assert.ok(contrast(c.line, surface) >= 3, `${theme} line on ${surface}: ${contrast(c.line, surface).toFixed(2)}`);
  }
});

test("each theme names its scheme with only, so no browser repaints it, and is chosen by the page's own mark", () => {
  const rule = (selector) => css.split(`\n${selector} {\n`)[1]?.split("}")[0] ?? "";
  assert.match(rule(':root,\n[data-theme="dark"]'), /color-scheme: only dark;[^]*--fb-color-list-background: #101012;/);
  assert.match(rule('[data-theme="blue"]'), /color-scheme: only dark;[^]*--fb-color-list-background: #0E1621;/);
  assert.match(rule('[data-theme="light"]'), /color-scheme: only light;[^]*--fb-color-list-background: #F0F3F7;/);
  assert.doesNotMatch(css, /^\s*color-scheme: (?!only )/m);
});

test("the device's own scheme colours the page only until the page says its theme", () => {
  const medias = css.split("@media ").slice(1);
  assert.equal(medias.length, 1);
  assert.match(medias[0], /^\(prefers-color-scheme: light\) \{\n {2}:root:not\(\[data-theme\]\) \{[^}]*color-scheme: only light;[^}]*\}\n\}/);
});

test("no text style is below the minimum size, and every size follows the reader's font size", () => {
  assert.match(css, /\.fb-text-field \{[^}]*font-size: 1rem;[^}]*line-height: 1\.375rem;/);
  assert.match(css, /\.fb-text-title \{[^}]*font-family: var\(--fb-font-sans\);[^}]*font-weight: 570;[^}]*letter-spacing: -0\.028em;/);
  assert.doesNotMatch(css, /font-size: [\d.]+px/);
  assert.throws(() => tokensToCss({ ...tokens, text: { tiny: { family: "sans", size: 10, line: 16, weight: 400 } } }, paints), /below the minimum/);
});
