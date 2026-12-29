#!/usr/bin/env node
// Writes test/text/marks.json: texts, and what the React app's reader (`apps/web/src/ui/marks.ts`) reads in each. The
// Dart one is held to it. The texts are those of the React app's own tests, and others put together from marks at random,
// always the same ones. What is not in a case is as the line under `cases` says. Usage: node test/text/marks.mjs
import { readFileSync, writeFileSync } from "node:fs";
import { closed, linkShown, readMarks, settled, shortWords, spokenWords } from "../../../web/src/ui/marks.ts";

const ui = new URL("../../../web/src/ui/", import.meta.url);
/** Each string and template of a test's source, as JavaScript reads it. Those with a value inside are left out. */
const strings = (file) =>
  [...readFileSync(new URL(file, ui), "utf8").matchAll(/"(?:[^"\\\n]|\\.)*"|`(?:[^`\\]|\\.)*`/g)]
    .filter(([source]) => !source.includes("${"))
    .map(([source]) => (0, eval)(source));
const sample = /EVERY_MARK = (`(?:[^`\\]|\\.)*`)/.exec(readFileSync(new URL("../../../web/mock/scenario.ts", import.meta.url), "utf8"));
const every = (0, eval)(sample[1]);

const pieces = ["a", "b", "9", " ", "\n", "\n\n", "**", "*", "_", "`", "```", "~~", "- ", "1. ", "> ", "# ", "|", "|-|\n", "[", "](", ")", "https://a.example/", "    ", "\\", "<b>", "!", "\u00E9", "\u{1F600}", "\u2069", "\u200B", "<https://b.example/>", "[x](https://c.example/)", "\t", "\r\n", ".", "---\n", "2) "];
let seed = 7;
const next = () => (seed = (seed * 48271) % 2147483647);
const random = Array.from({ length: 450 }, () => Array.from({ length: 6 + (next() % 20) }, () => pieces[next() % pieces.length]).join(""));
const looks = ["\uFF57\uFF57\uFF57.banco.example", "\u{1D421}\u{1D42D}\u{1D42D}\u{1D429}\uFF1A\uFF0F\uFF0Fbanco", "\u24D7ttps:\u2044\u2044banco", "banco.example\uFF0Fentrar", "www\uFF0Ebanco", "\u3392 e \u33C2", "banco\u2024example/x", "10\u2100", "caf\u00E9.ol\u00E1/x"].map((words) => `[${words}](https://a.example/x)`);

const styles = (it) => ["code", "bold", "italic", "struck"].filter((style) => it[style]).map((style) => style[0]).join("");
const piece = (it) => ("lost" in it ? { lost: it.lost.map(piece) } : "to" in it ? { to: it.to, words: it.words.map(piece), shown: shown(it) } : styles(it) === "" ? it.text : [it.text, styles(it)]);
const shown = (link) => {
  const { words, address, far } = linkShown(link);
  return [words !== null, address, far];
};
const block = (it) => {
  switch (it.kind) {
    case "paragraph": return { p: it.pieces.map(piece) };
    case "heading": return { h: it.pieces.map(piece) };
    case "code": return { code: it.text };
    case "quote": return { quote: it.blocks.map(block) };
    case "list": return { list: it.items.map(({ number, blocks }) => [number, blocks.map(block)]) };
    case "table": return { align: it.align, head: it.head.map((cell) => cell.map(piece)), rows: it.rows.map((row) => row.map((cell) => cell.map(piece))) };
    case "rule": return "rule";
  }
};
const read = (text, writing) => readMarks(text, writing)?.map(block) ?? null;
const texts = new Set([...strings("marks.test.ts"), ...strings("BotText.test.tsx"), every, ...looks, ...random]);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const cases = [...texts].map((text) => {
  const all = { read: read(text, false), settled: settled(text), writing: read(settled(text), true), spoken: spokenWords(text), short: shortWords(text, false), cut: shortWords(text, true), closed: closed(text) };
  // Left out when it is what most texts give: the text itself, or what is before it here.
  const usual = { read: null, settled: text, writing: all.read, spoken: text, short: text, cut: all.short, closed: text };
  return { text, ...Object.fromEntries(Object.entries(all).filter(([name, value]) => !same(value, usual[name]))) };
});
const ascii = (json) => json.replace(/[^\n -~]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
writeFileSync(new URL("marks.json", import.meta.url), ascii(`[\n${cases.map((it) => JSON.stringify(it)).join(",\n")}\n]\n`));
console.log(cases.length);
