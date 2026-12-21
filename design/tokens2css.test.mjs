import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { balloon, tokensToCss } from "./tokens2css.mjs";

const tokens = JSON.parse(readFileSync(new URL("./tokens.json", import.meta.url), "utf8"));

test("the balloon formula gives the approved balloon of every bot color", () => {
  // The table on the approved board (concept I, "Pedido em forma de balão").
  const approved = {
    iris: "#242130",
    peach: "#2D221D",
    mint: "#192928",
    sky: "#1C2730",
    leaf: "#1F2921",
    sun: "#2D291C",
    pitanga: "#2D1F25",
    sand: "#2C2B28",
    grape: "#282130",
    ice: "#222A2D",
  };
  for (const [name, hex] of Object.entries(tokens.bot.colors)) {
    assert.equal(balloon(hex, tokens.color.background, tokens.bot.balloonMix), approved[name], name);
  }
});

const luminance = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
};
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

test("every text color the web app uses meets WCAG AA (4.5:1) on every surface it sits on", () => {
  const c = tokens.color;
  const surfaces = [c.background, c.sidebar, c.surface, c.field];
  for (const text of [c.text, c.textSupport, c.textMuted, c.accent, c.danger, c.success]) {
    for (const surface of surfaces) {
      const ratio = contrast(text, surface);
      assert.ok(ratio >= 4.5, `${text} on ${surface}: ${ratio.toFixed(2)}`);
    }
  }
  assert.ok(contrast(c.onAccent, c.accent) >= 4.5, "text on the primary button");
  for (const [name, hex] of Object.entries(tokens.bot.colors)) {
    const behind = balloon(hex, c.background, tokens.bot.balloonMix);
    for (const text of [hex, c.text, c.textMuted]) {
      const ratio = contrast(text, behind);
      assert.ok(ratio >= 4.5, `${name}: ${text} on ${behind}: ${ratio.toFixed(2)}`);
    }
  }
});

test("no text style is below the minimum size, and titles from 20 take the tracking", () => {
  const css = tokensToCss(tokens);
  assert.match(css, /\.fb-text-section \{[^}]*letter-spacing: -0\.65px;/);
  assert.match(css, /\.fb-text-body \{[^}]*font-size: 1rem;[^}]*line-height: 1\.4375rem;/);
  assert.doesNotMatch(css, /font-size: [\d.]+px/, "text sizes follow the reader's font size");
  assert.match(css, /\.fb-text-preview \{[^}]*letter-spacing: 0;/);
  assert.throws(() => tokensToCss({ ...tokens, text: { tiny: { family: "sans", size: 12, weight: 400 } } }), /below the minimum/);
});
