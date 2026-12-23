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
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

test("a bot has one colour, the one its face is painted with", () => {
  for (const [name, hex] of Object.entries(paints)) assert.ok(css.includes(`--fb-bot-${name}: ${hex};`), name);
  const own = JSON.stringify(tokens).toUpperCase();
  for (const [name, hex] of Object.entries(paints)) assert.ok(!own.includes(hex), `tokens.json has its own ${name}`);
});

test("a conversation takes its colours from its bot, less so from the two that turn brown in the dark", () => {
  // Worked out by hand from the design's table.
  assert.equal(themes.dark.talks.sky.balloon, "#2E3040");
  assert.equal(themes.dark.talks.peach.top, "#231C20");
  assert.equal(themes.dark.talks.sky.own, paints.sky);
  assert.equal(themes.light.talks.sky.own, "#C2DEF6");
  assert.equal(themes.blue.talks.sky.balloon, "#202B3E");
  assert.deepEqual(themes.blue.talks.peach, themes.blue.talks.sky);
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
  assert.deepEqual(low, []);
});

test("the line around a field and the one of a pressed choice are told from what they sit on (3:1), in the three themes", () => {
  for (const [theme, { color: c, talks }] of Object.entries(themes)) {
    for (const surface of [talks.channel.balloon, c.sheet]) assert.ok(contrast(c.line, surface) >= 3, `${theme} line on ${surface}: ${contrast(c.line, surface).toFixed(2)}`);
  }
});

test("each theme names its scheme with only, so no browser repaints it, and is chosen by the page's own mark", () => {
  const rule = (selector) => css.split(`\n${selector} {\n`)[1]?.split("}")[0] ?? "";
  assert.match(rule(':root,\n[data-theme="dark"]'), /color-scheme: only dark;[^]*--fb-color-list-background: #17151B;/);
  assert.match(rule('[data-theme="blue"]'), /color-scheme: only dark;[^]*--fb-color-list-background: #0F1521;/);
  assert.match(rule('[data-theme="light"]'), /color-scheme: only light;[^]*--fb-color-list-background: #EAEBEE;/);
  assert.doesNotMatch(css, /^\s*color-scheme: (?!only )/m);
});

test("the device's own scheme colours the page only until the page says its theme", () => {
  const medias = css.split("@media ").slice(1);
  assert.equal(medias.length, 1);
  assert.match(medias[0], /^\(prefers-color-scheme: light\) \{\n {2}:root:not\(\[data-theme\]\) \{[^}]*color-scheme: only light;[^}]*\}\n\}/);
});

test("no text style is below the minimum size, and every size follows the reader's font size", () => {
  assert.match(css, /\.fb-text-body \{[^}]*font-size: 1rem;[^}]*line-height: 1\.375rem;/);
  assert.match(css, /\.fb-text-question \{[^}]*font-family: var\(--fb-font-letter\);[^}]*font-weight: 800;[^}]*letter-spacing: -0\.03em;/);
  assert.doesNotMatch(css, /font-size: [\d.]+px/);
  assert.throws(() => tokensToCss({ ...tokens, text: { tiny: { family: "sans", size: 11, line: 16, weight: 400 } } }, paints), /below the minimum/);
});
