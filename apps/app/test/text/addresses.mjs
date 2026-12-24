#!/usr/bin/env node
// Writes test/text/addresses.json: addresses as a person or a bot may write them, and where a browser goes for each, as
// the URL of this Node reads them. `lib/text/address.dart` is held to it. Usage: node test/text/addresses.mjs
import { writeFileSync } from "node:fs";

const hosts = ["a.example", "A.Example", "a.example.", "127.1", "0x7f.1", "0177.0.0.1", "2130706433", "127.0.0.1.", "1.2.3.4.5", "256.1.1.1", "1.2.3.256", "4294967296", "0x", "a.0x", "a.1", "1.a", "b\u0430nco.example", "M\u00FCnchen.example", "\u4F8B\u3048.\u30C6\u30B9\u30C8", "a\u3002example", "xn--bnco-53d.example", "a_b.example", "a-b.example", "-a.example", "a..example", ".a.example", "localhost", "foo.localhost", "a b.example", "a<b.example", "a|b.example", "a^b.example", "a%62.example", "me@a.example", "me:x@a.example", "@a.example", "[::1]", "", "a\u202Eb.example", "a\u200Bb.example", "08.1", "1..2", "."];
const ports = ["", ":", ":80", ":443", ":8443", ":0", ":65536", ":0080", ":a", ":99999999999999999999"];
const rests = ["", "/", "/a/b", "/a/../b", "/a/./b/", "/..", "/a/%2e%2E/b", "/a/..", "/a/.", "//b", "\\b\\c", "/a b", "/a\"<>`{}|^'", "?a=b&c", "?a b'\"<>`{}", "#x y", "#\"<>`{}'", "?a#b?c#d", "/\u00E9?\u00E9#\u00E9", "/%zz%41", "/a\u202Eb", "/a\\b?c\\d#e\\f", "/a;b=c:d@e", "/a\tb"];
const schemes = ["https://", "http://", "HTTPS://", "hTtP://", "https:/", "https:", "https:///", "ftp://", "javascript://", "//"];
const all = new Set();
for (const host of hosts) for (const port of ports) all.add(`https://${host}${port}/x`);
for (const host of hosts) all.add(`http://${host}`);
for (const rest of rests) for (const scheme of ["https://", "http://"]) all.add(`${scheme}a.example${rest}`);
for (const scheme of schemes) for (const host of ["a.example", "127.1"]) all.add(`${scheme}${host}/a`);
all.add(`https://a.example/${"a".repeat(2100)}`);
const read = (text) => {
  if (!URL.canParse(text)) return null;
  const { href, protocol, username, password } = new URL(text);
  return ["http:", "https:"].includes(protocol) && username === "" && password === "" ? href : null;
};
writeFileSync(new URL("addresses.json", import.meta.url), `${JSON.stringify([...all].map((text) => [text, read(text)]), null, 0).replaceAll("],[", "],\n[").replace(/[^\n -~]/gu, (c) => [...Array(c.length).keys()].map((i) => `\\u${c.charCodeAt(i).toString(16).padStart(4, "0")}`).join(""))}\n`);
console.log(all.size);
