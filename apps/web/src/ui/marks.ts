// What a bot writes, read as Markdown. A bot is a confined program that chooses this text, so the
// reading gives data and never markup: there is no block or piece for HTML, an image of the web is a link, one of the
// computer is its words (the service takes out those that can be shown before the text comes here), a link holds
// only an `http:` or `https:` address as the browser would go to it, and what is not a mark stays as its
// characters. The time it takes follows the length of the text: no search goes over the same characters
// more than a fixed number of times.
import { INVISIBLE } from "./invisible.ts";

/** Text drawn in one way. */
export interface Run {
  readonly text: string;
  readonly code?: boolean;
  readonly bold?: boolean;
  readonly italic?: boolean;
  readonly struck?: boolean;
}
/** `to` is the whole address, in the ASCII of the URL standard. */
export interface Link {
  readonly to: string;
  readonly words: readonly Run[];
}
/** A picture that is not on the web, and that the service did not take out of the text: nobody can show it. `lost` stands for it, and is never empty. */
export interface Lost {
  readonly lost: readonly Run[];
}
export type Piece = Run | Link | Lost;

export interface Item {
  /** As the bot wrote it, or null in a list with no numbers. */
  readonly number: number | null;
  readonly blocks: readonly Block[];
}
export type Align = "start" | "center" | "end" | null;
export type Block =
  | { readonly kind: "paragraph" | "heading"; readonly pieces: readonly Piece[] }
  | { readonly kind: "code"; readonly text: string }
  | { readonly kind: "quote"; readonly blocks: readonly Block[] }
  | { readonly kind: "list"; readonly items: readonly Item[] }
  /** A row has the cells it was written with, more or fewer than the head. */
  | { readonly kind: "table"; readonly align: readonly Align[]; readonly head: readonly (readonly Piece[])[]; readonly rows: readonly (readonly (readonly Piece[])[])[] }
  | { readonly kind: "rule" };

/** Quotes and lists inside one another. Deeper marks are characters. */
const DEPTH_MAX = 4;
/** The longest address that is a link. */
const ADDRESS_MAX = 2048;
/** The most of a link's words that stays on screen with its address after it, in a cell or a deep list of a small window too. A wide letter counts as two. */
const WORDS_MAX = 60;

/** What ends a paragraph for the order of text (class B of the bidirectional algorithm), and with it every isolate. The app's isolates start again only after a "\n". */
const PARAGRAPH_END = "\\r\\n?|[\\x1C-\\x1E\\x85\\u2029]";
const PARAGRAPH_ENDS = new RegExp(PARAGRAPH_END, "g");
const UNSEEN = new RegExp(`[\\s${INVISIBLE}]+`, "gv");
const NOTHING_SEEN = new RegExp(`^[\\s${INVISIBLE}]*$`, "v");

/**
 * The blocks of a text, or null when nothing in it is a mark. `writing`: more of it is on its way, so
 * what is open at its end is taken as something that will close. Give it `settled` text then.
 */
export function readMarks(text: string, writing: boolean): readonly Block[] | null {
  const said = text.replace(PARAGRAPH_ENDS, "\n");
  const blocks = readBlocks(said.split("\n").map(tidy), 0, writing);
  const plain = blocks.map((b) => (b.kind === "paragraph" && b.pieces.length === 1 && b.pieces[0] !== undefined && isBare(b.pieces[0]) ? b.pieces[0].text : null));
  return plain.includes(null) || bare(plain.join("")) !== bare(said) ? blocks : null;
}

const isBare = (piece: Piece): piece is Run => !("to" in piece) && !("lost" in piece) && !piece.code && !piece.bold && !piece.italic && !piece.struck;
const bare = (text: string) => text.replace(/\s+/gu, "");

/**
 * A text still being written, without the marks at its very end: the next piece says what they are.
 * So an asterisk does not show and go, and a line of marks alone, or of a number that may count an item,
 * does not take a shape it then leaves.
 */
export function settled(text: string): string {
  let end = text.length;
  while (end > 0 && "*_~`".includes(text.charAt(end - 1))) end--;
  const line = text.lastIndexOf("\n", end - 1) + 1;
  return text.slice(0, end > 0 && /^(?:[-+#*_~`>|: \t]+|\d{1,3})$/.test(text.slice(line, end)) ? line : end);
}

/** The words of a text, for a reader who hears it: no marks, and the address of each link. */
export function spokenWords(text: string): string {
  const blocks = readMarks(text, false);
  if (blocks === null) return text;
  return wordsOf(blocks, (link) => {
    const { words, address } = linkShown(link);
    return words === null ? address : `${runs(words)} (${address})`;
  });
}

/** The words of a text on one line, for a list. `cut`: it is only the start of the text, so its end may be half a mark. A link is its words. */
export function shortWords(text: string, cut: boolean): string {
  const start = cut ? settled(text).replace(/!?\[([^[\]]*)(?:\](?:\([^\s()]*)?)?$/, "$1") : text;
  const blocks = readMarks(start, cut);
  const words = blocks === null ? start : wordsOf(blocks, (link) => runs(linkShown(link).words ?? [{ text: linkShown(link).address }]));
  // A text that is only marks, as a rule is, shows as they are.
  return closed((words.trim() === "" ? start : words).replace(PARAGRAPH_ENDS, " ").replace(/\s+/g, " ").trim());
}

const runs = (of: readonly Run[]) => of.map(({ text }) => text).join("");
function wordsOf(blocks: readonly Block[], link: (it: Link) => string): string {
  const pieces = (of: readonly Piece[]) => of.map((piece) => ("to" in piece ? link(piece) : "lost" in piece ? runs(piece.lost) : piece.text)).join("");
  const words = (block: Block): string => {
    switch (block.kind) {
      case "paragraph":
      case "heading":
        return pieces(block.pieces);
      case "code":
        return block.text;
      case "quote":
        return block.blocks.map(words).join("\n");
      case "list":
        return block.items.map(({ number, blocks }) => `${number === null ? "" : `${number}. `}${blocks.map(words).join("\n")}`).join("\n");
      case "table":
        return [block.head, ...block.rows].map((row) => row.map(pieces).join(", ")).join("\n");
      case "rule":
        return "";
    }
  };
  return blocks.map(words).join("\n");
}

/**
 * A text without the U+2069 that ends no isolate of its own. A browser takes it as the end of the isolate
 * around the text, which is the app's, and what comes after could then be reordered. A new line ends every isolate.
 */
export function closed(text: string): string {
  let open = 0;
  return text.replace(/[\u2066-\u2069\n]/g, (c) => {
    if (c === "\u2069") return open > 0 && open-- ? c : "";
    open = c === "\n" ? 0 : open + 1;
    return c;
  });
}

/**
 * What is shown of a link. Its address always is. Its words are beside it, and are left out when they
 * are the address, or hold another one that could be taken for it. `far`: they are so long that they could
 * be on screen without the address, so they are no part of what the owner follows.
 */
export function linkShown({ to, words }: Link): { words: readonly Run[] | null; address: string; far: boolean } {
  const said = runs(words).trim();
  if (isAddress(said, to)) return { words: null, address: said, far: false };
  return { words: NOTHING_SEEN.test(said) || readsAsAddress(said) ? null : words, address: to, far: widthOf(runs(words)) > WORDS_MAX };
}

/** Whether a reader could take these words for an address: with a scheme, with `www`, or a host and a path. The name of a file, or of a host alone, is none. */
function readsAsAddress(said: string): boolean {
  const seen = said.normalize("NFKC").replace(UNSEEN, "");
  return /:\/\/|https?[^\p{L}\p{N}]{2}|www[^\p{L}\p{N}]|(?<=[\p{L}\p{N}])\.\p{L}{2,}[/\u2044\u2215\u29F8]/iu.test(seen);
}

/** Letters some fonts draw wider than a small window: ligatures of whole sentences, cuneiform, long dashes. */
const WIDEST = /[\u2E3A\u2E3B\uFDF0-\uFDFD\u{12000}-\u{1254F}]/u;
const widthOf = (said: string) => (WIDEST.test(said) ? Infinity : Array.from(said).reduce((sum, c) => sum + (c < "\u2000" ? 1 : 2), 0));

/** The same characters, but for the slash the browser adds after a host. */
const isAddress = (said: string, to: string) => said === to || `${said}/` === to;

// Blocks

/** A line with spaces for the tabs before its text. */
const tidy = (line: string) => line.replace(/^[ \t]+/, (blank) => blank.replaceAll("\t", "    "));
/** Whether a line holds nothing a reader sees. */
const isBlank = (line: string) => NOTHING_SEEN.test(line);
const isSpace = (text: string) => text.trim() === "";
const indentOf = (line: string) => line.length - line.trimStart().length;
const outdent = (line: string, by: number) => line.slice(Math.min(by, indentOf(line)));

const isRule = (line: string) => /^(?:\*{3,}|-{3,}|_{3,})$/.test(line.replace(/ +/g, ""));
const headingOf = (line: string) => /^ {0,3}#{1,6} +([^ ].*)$/s.exec(line)?.[1];
const isQuote = (line: string) => /^ {0,3}>/.test(line);

interface Fence {
  readonly mark: string;
  readonly indent: number;
  /** What follows the mark, when it is more than the name of a language. */
  readonly said: string;
}
function fenceOf(line: string): Fence | null {
  const [, blank = "", mark, rest = ""] = /^( {0,3})(`{3,}|~{3,})(.*)$/s.exec(line) ?? [];
  if (mark === undefined || (mark.startsWith("`") && rest.includes("`"))) return null;
  const said = rest.trim();
  return { mark, indent: blank.length, said: /^[\w+#.-]{0,20}$/.test(said) ? "" : said };
}
const closes = (line: string, { mark }: Fence) => {
  const end = line.trim();
  return end.length >= mark.length && indentOf(line) < 4 && end === mark.charAt(0).repeat(end.length);
};

interface Marker {
  readonly indent: number;
  readonly number: number | null;
  readonly rest: string;
}
function markerOf(line: string): Marker | null {
  const found = /^( *)(?:[-*+]|(\d{1,3})[.)])(?: (.*))?$/s.exec(line);
  if (found === null || isRule(line)) return null;
  const [, blank = "", number, rest = ""] = found;
  return { indent: blank.length, number: number === undefined ? null : Number(number), rest: rest.trimStart() };
}

/** `open`: a text still being written ends with the last of these lines. */
function readBlocks(lines: readonly string[], depth: number, open: boolean): Block[] {
  const blocks: Block[] = [];
  for (let at = 0; at < lines.length; ) {
    const next = isBlank(lines[at] ?? "") ? at + 1 : (readFence(lines, at, blocks) ?? readLine(lines, at, open, blocks) ?? readInside(lines, at, depth, open, blocks) ?? readTable(lines, at, open, blocks) ?? readIndented(lines, at, blocks));
    at = next ?? readParagraph(lines, at, depth, open, blocks);
  }
  return blocks;
}

// Each of these adds the block that starts at a line and gives the line after it, or null when it is not there.

function readFence(lines: readonly string[], at: number, blocks: Block[]): number | null {
  const fence = fenceOf(lines[at] ?? "");
  if (fence === null) return null;
  let end = at + 1;
  while (end < lines.length && !closes(lines[end] ?? "", fence)) end++;
  const inside = lines.slice(at + 1, end).map((line) => outdent(line, fence.indent));
  blocks.push({ kind: "code", text: (fence.said === "" ? inside : [fence.said, ...inside]).join("\n") });
  return end + 1;
}

function readLine(lines: readonly string[], at: number, open: boolean, blocks: Block[]): number | null {
  const line = lines[at] ?? "";
  const heading = headingOf(line);
  if (heading !== undefined) blocks.push({ kind: "heading", pieces: readPieces(withoutClosing(heading.trimEnd()), open && at === lines.length - 1) });
  else if (isRule(line) && indentOf(line) < 4) blocks.push({ kind: "rule" });
  else return null;
  return at + 1;
}
/** `## Title ##` closes with as many as it likes. */
function withoutClosing(heading: string): string {
  let end = heading.length;
  while (heading.charAt(end - 1) === "#") end--;
  return heading.charAt(end - 1) === " " ? heading.slice(0, end).trimEnd() : heading;
}

function readInside(lines: readonly string[], at: number, depth: number, open: boolean, blocks: Block[]): number | null {
  if (depth === DEPTH_MAX) return null;
  if (isQuote(lines[at] ?? "")) {
    let end = at;
    while (end < lines.length && isQuote(lines[end] ?? "")) end++;
    const inside = lines.slice(at, end).map((line) => tidy(line.replace(/^ {0,3}> ?/, "")));
    blocks.push({ kind: "quote", blocks: readBlocks(inside, depth + 1, open && end === lines.length) });
    return end;
  }
  const first = markerOf(lines[at] ?? "");
  if (first === null) return null;
  const items: Item[] = [];
  let next = at;
  for (let marker: Marker | null = first; marker !== null && marker.indent < first.indent + 2 && (marker.number === null) === (first.number === null); marker = markerOf(lines[next] ?? "")) {
    const { inside, end } = insideItem(lines, next, marker);
    items.push({ number: marker.number, blocks: readBlocks(inside, depth + 1, open && end === lines.length) });
    next = end;
  }
  blocks.push({ kind: "list", items });
  return next;
}

/** The lines of an item: those set in from its marker, by as little as two spaces, and all of a code it opens. */
function insideItem(lines: readonly string[], at: number, { indent, rest }: Marker): { inside: string[]; end: number } {
  let fence = fenceOf(rest);
  let end = at + 1;
  let strip = Infinity;
  for (let next = end; next < lines.length; next++) {
    const line = lines[next] ?? "";
    if (fence !== null) {
      if (closes(outdent(line, strip), fence)) fence = null;
    } else if (isBlank(line)) continue;
    else if (indentOf(line) < indent + 2) break;
    else {
      strip = Math.min(strip, indentOf(line));
      fence = fenceOf(outdent(line, strip));
    }
    end = next + 1;
  }
  // Blank lines go with the item, and the next one may follow them.
  while (end < lines.length && isBlank(lines[end] ?? "")) end++;
  return { inside: [rest, ...lines.slice(at + 1, end).map((line) => outdent(line, strip))], end };
}

function readIndented(lines: readonly string[], at: number, blocks: Block[]): number | null {
  if (indentOf(lines[at] ?? "") < 4) return null;
  let end = at;
  for (let next = at; next < lines.length && (isBlank(lines[next] ?? "") || indentOf(lines[next] ?? "") >= 4); next++) if (!isBlank(lines[next] ?? "")) end = next + 1;
  blocks.push({ kind: "code", text: lines.slice(at, end).map((line) => outdent(line, 4)).join("\n") });
  return end;
}

/** The cells of a line, split at each `|` that has no backslash before it. */
function cellsOf(line: string): string[] {
  const cells = line.trim().split(/(?<!\\)\|/).map((cell) => cell.replaceAll("\\|", "|").trim());
  if (cells[0] === "") cells.shift();
  if (cells.at(-1) === "") cells.pop();
  return cells;
}

function readTable(lines: readonly string[], at: number, open: boolean, blocks: Block[]): number | null {
  const line = lines[at] ?? "";
  const under = lines[at + 1] ?? "";
  if (!line.includes("|")) return null;
  // While it is written, a line that starts with "|" is the head of a table before the line under it comes.
  const coming = open && line.trimStart().startsWith("|") && at + 2 >= lines.length && under === "";
  if (!coming && !(under.includes("|") && /^[ |:-]+$/.test(under))) return null;
  const head = cellsOf(line);
  const marks = coming ? [] : cellsOf(under);
  if (!coming && (marks.length !== head.length || !marks.every((cell) => /^:?-+:?$/.test(cell)))) return null;
  let end = Math.min(at + 2, lines.length);
  while (end < lines.length && (lines[end] ?? "").includes("|") && !startsBlock(lines[end] ?? "")) end++;
  const row = (text: string, last: boolean) => cellsOf(text).map((cell, i, all) => readPieces(cell, last && i === all.length - 1));
  blocks.push({
    kind: "table",
    align: marks.map((cell): Align => (cell.endsWith(":") ? (cell.startsWith(":") ? "center" : "end") : cell.startsWith(":") ? "start" : null)),
    head: row(line, coming),
    rows: lines.slice(at + 2, end).map((text, i, all) => row(text, open && end === lines.length && i === all.length - 1)),
  });
  return end;
}

/** Whether a line starts a block of its own right after a paragraph. A number does only when it is the first of a list. */
function startsBlock(line: string, open = false): boolean {
  if (fenceOf(line) !== null || headingOf(line) !== undefined || isRule(line) || isQuote(line)) return true;
  const marker = markerOf(line);
  return marker !== null && (marker.number ?? 1) === 1 && (open || !isBlank(marker.rest));
}

function readParagraph(lines: readonly string[], at: number, depth: number, open: boolean, blocks: Block[]): number {
  let end = at + 1;
  const isLast = () => open && end === lines.length - 1;
  while (end < lines.length && !isBlank(lines[end] ?? "") && (depth === DEPTH_MAX || (!startsBlock(lines[end] ?? "", isLast()) && readTable(lines, end, open, []) === null))) end++;
  blocks.push({ kind: "paragraph", pieces: readPieces(lines.slice(at, end).join("\n"), open && end === lines.length) });
  return end;
}

// Pieces of a line

type Style = "bold" | "italic" | "struck";
/** A run of one mark: one, two or three of `*` or `_`, or two of `~`. */
interface Mark {
  readonly mark: string;
  readonly count: number;
  readonly opens: boolean;
  readonly closes: boolean;
}
type Token = Piece | Mark;

const SPECIAL = /[\\`*_~\]<]|!?\[|https?:\/\//gi;
const ESCAPED = "*_~`[]#>|!";
const isWord = (c: string) => /^[\p{L}\p{N}]/u.test(c);

/** The run of one character that starts at `from`. */
function runAt(text: string, from: number): string {
  let end = from + 1;
  while (text.charAt(end) === text.charAt(from)) end++;
  return text.slice(from, end);
}

/** `open`: a text still being written ends here. */
function readPieces(text: string, open: boolean): Piece[] {
  const tokens: Token[] = [];
  /** Where each "[" that has no "]" yet is in `tokens`. */
  const brackets: number[] = [];
  const closing = closingTicks(text);
  let at = 0;
  const say = (said: string) => tokens.push({ text: said });
  const linked = (raw: string, end: number, words?: readonly Run[]) => {
    const to = webAddress(raw);
    if (to === null) return false;
    tokens.push({ to, words: words ?? [{ text: isAddress(raw, to) ? raw : to }] });
    at = end;
    return true;
  };
  while (at < text.length) {
    SPECIAL.lastIndex = at;
    const found = SPECIAL.exec(text);
    const from = found?.index ?? text.length;
    if (from > at) say(text.slice(at, from));
    if (found === null) break;
    const [sign] = found;
    at = from + sign.length;
    switch (sign) {
      case "\\": {
        const next = text.charAt(at);
        if (next !== "" && ESCAPED.includes(next)) say(text.charAt(at++));
        else if (next !== "\n") say(sign);
        break;
      }
      case "`": {
        const ticks = runAt(text, from);
        const start = from + ticks.length;
        const end = closing.get(from) ?? (open ? text.length : null);
        at = start;
        if (end === null) say(ticks);
        else {
          tokens.push({ text: unpadded(text.slice(start, end)), code: true });
          at = Math.min(end + ticks.length, text.length);
        }
        break;
      }
      case "*":
      case "_":
      case "~": {
        const run = runAt(text, from);
        at = from + run.length;
        tokens.push((sign === "~" ? run.length === 2 : run.length <= 3) ? markOf(text, sign, from, run.length) : { text: run });
        break;
      }
      case "[":
      case "![":
        brackets.push(tokens.length);
        say(sign);
        break;
      case "]": {
        const start = brackets.pop();
        const raw = start === undefined || text.charAt(at) !== "(" ? null : destination(text, at + 1);
        const first = start === undefined ? undefined : tokens[start];
        const isPicture = first !== undefined && "text" in first && first.text === "![";
        if (start === undefined || raw === null || (!isPicture && webAddress(raw) === null)) say(sign);
        else {
          // What is between the brackets is of the link, which is on one line and holds no other.
          const words = dress(tokens.splice(start).slice(1), false).flatMap((piece) => ("to" in piece ? piece.words : "lost" in piece ? piece.lost : [{ ...piece, text: piece.text.replaceAll("\n", " ") }]));
          brackets.length = 0;
          if (!linked(raw, at + raw.length + 2, words)) {
            tokens.push({ lost: NOTHING_SEEN.test(runs(words)) ? [{ text: fileOf(raw) }] : words });
            at += raw.length + 2;
          }
        }
        break;
      }
      case "<": {
        const raw = written(text, at);
        if (!/^https?:\/\//i.test(raw) || text.charAt(at + raw.length) !== ">" || !linked(raw, at + raw.length + 1)) say(sign);
        break;
      }
      default: {
        const raw = written(text, from);
        const address = withoutPoint(raw);
        // Its end is not known while the text ends with it.
        const whole = !(open && from + raw.length === text.length) && !isWord(text.charAt(from - 1));
        if (!whole || !linked(address, from + address.length)) {
          say(raw);
          at = from + raw.length;
        }
      }
    }
  }
  return dress(tokens, open);
}

/** The name of the file at a path, for a picture with no words. The bytes themselves have none. */
function fileOf(path: string): string {
  const name = /^data:/i.test(path) ? "" : (path.split("/").at(-1) ?? "");
  return NOTHING_SEEN.test(name) ? "image" : name;
}

/** For each run of backticks that opens a code, where the next one of the same length is. */
function closingTicks(text: string): ReadonlyMap<number, number> {
  const closing = new Map<number, number>();
  const next = new Map<number, number>();
  for (const { index, 0: { length } } of [...text.matchAll(/`+/g)].reverse()) {
    const after = next.get(length);
    if (after !== undefined) closing.set(index, after);
    next.set(length, index);
  }
  return closing;
}
/** One space on each side lets a code start or end with a backtick. */
const unpadded = (code: string) => (code.startsWith(" ") && code.endsWith(" ") && !isSpace(code) ? code.slice(1, -1) : code);

function markOf(text: string, mark: string, from: number, count: number): Mark {
  const before = text.charAt(from - 1);
  const after = text.charAt(from + count);
  // One asterisk or any underscore between letters is part of a word or a sum: 2*3*4, a_long_name.
  const loose = mark !== "_" && count > 1;
  return { mark, count, opens: !isSpace(after) && (loose || !isWord(before)), closes: !isSpace(before) && (loose || !isWord(after)) };
}

/** The characters of an address from `from` on: up to a blank or a mark that is never in one. */
function written(text: string, from: number): string {
  let end = from;
  while (end < text.length && !/[\s<>[\]"`]/.test(text.charAt(end))) end++;
  return text.slice(from, end);
}
/** An address in a sentence, without the point or the bracket that ends the sentence. */
function withoutPoint(raw: string): string {
  let extra = raw.split(")").length - raw.split("(").length;
  let end = raw.length;
  for (; end > 0; end--) {
    const last = raw.charAt(end - 1);
    if (last === ")" && extra > 0) extra--;
    else if (!".,;:!?'*_~\u2019\u201D\u00BB\u2026".includes(last)) break;
  }
  return raw.slice(0, end);
}
/** What is inside `(…)` after the words of a link, whose own round brackets come in pairs. */
function destination(text: string, from: number): string | null {
  const raw = written(text, from);
  for (let end = 0, depth = 0; end < raw.length; end++) {
    if (raw.charAt(end) === "(") depth++;
    else if (raw.charAt(end) === ")" && depth-- === 0) return raw.slice(0, end);
  }
  return null;
}

/**
 * The address a browser goes to for what was written, or null when that is no page of the web. One
 * with a name before the host, as in `https://bank.example@other.example`, is there to be misread.
 */
function webAddress(raw: string): string | null {
  if (raw.length > ADDRESS_MAX || !/^https?:\/\//i.test(raw) || !URL.canParse(raw)) return null;
  const { href, username, password } = new URL(raw);
  return username === "" && password === "" ? href : null;
}

/** Pairs the marks, and gives the text of each piece its styles. A mark with no pair is its characters. */
function dress(tokens: readonly Token[], open: boolean): Piece[] {
  /** The marks that wait for their pair: a place in `tokens` for each, by the mark and its length. */
  const waiting = new Map<string, number[]>();
  const left = tokens.map((token) => ("mark" in token ? token.count : 0));
  const steps: Record<Style, number>[] = Array.from({ length: tokens.length + 1 }, () => ({ bold: 0, italic: 0, struck: 0 }));
  const step = (style: Style, at: number, by: number) => {
    const here = steps[at];
    if (here !== undefined) here[style] += by;
  };
  const pair = (mark: string, size: number, from: number, to: number) => {
    const style = mark === "~" ? "struck" : size === 2 ? "bold" : "italic";
    step(style, from, 1);
    step(style, to, -1);
    left[from] = (left[from] ?? 0) - size;
    if (to < tokens.length) left[to] = (left[to] ?? 0) - size;
  };
  tokens.forEach((token, at) => {
    if (!("mark" in token)) return;
    for (const size of token.count === 3 ? [1, 2] : [token.count]) {
      const kind = token.mark.repeat(size);
      const opened = waiting.get(kind) ?? [];
      waiting.set(kind, opened);
      const from = token.closes ? opened.pop() : undefined;
      if (from !== undefined) pair(token.mark, size, from, at);
      else if (token.opens) opened.push(at);
    }
  });
  if (open) for (const [kind, opened] of waiting) for (const from of opened) pair(kind.charAt(0), kind.length, from, tokens.length);

  const pieces: Piece[] = [];
  const depth = { bold: 0, italic: 0, struck: 0 };
  tokens.forEach((token, at) => {
    for (const style of ["bold", "italic", "struck"] as const) depth[style] += steps[at]?.[style] ?? 0;
    const styles = { ...(depth.bold > 0 && { bold: true }), ...(depth.italic > 0 && { italic: true }), ...(depth.struck > 0 && { struck: true }) };
    if ("to" in token) pieces.push({ to: token.to, words: token.words.map((run) => ({ ...run, ...styles })) });
    else if ("lost" in token) pieces.push({ lost: token.lost.map((run) => ({ ...run, ...styles })) });
    else {
      const run: Run = "mark" in token ? { text: token.mark.repeat(left[at] ?? 0), ...styles } : { ...token, ...styles };
      const last = pieces.at(-1);
      if (last !== undefined && !("to" in last) && !("lost" in last) && sameStyle(last, run)) pieces[pieces.length - 1] = { ...last, text: last.text + run.text };
      else if (run.text !== "") pieces.push(run);
    }
  });
  return pieces;
}
/** Two codes side by side stay two. */
const sameStyle = (a: Run, b: Run) => !a.code && !b.code && a.bold === b.bold && a.italic === b.italic && a.struck === b.struck;
