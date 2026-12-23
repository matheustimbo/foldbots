// A QR code of a short text, for a camera to read off the screen: bytes, error correction M, versions 1 to 9
// (ISO/IEC 18004). A link's address fits with room to spare.

interface Version {
  /** Codewords of data, in all the blocks together. */
  readonly data: number;
  readonly blocks: number;
  /** Codewords of error correction in each block. */
  readonly correction: number;
  /** The centres of the alignment squares, on both axes. */
  readonly aligned: readonly number[];
}
const VERSIONS: readonly Version[] = [
  { data: 16, blocks: 1, correction: 10, aligned: [] },
  { data: 28, blocks: 1, correction: 16, aligned: [6, 18] },
  { data: 44, blocks: 1, correction: 26, aligned: [6, 22] },
  { data: 64, blocks: 2, correction: 18, aligned: [6, 26] },
  { data: 86, blocks: 2, correction: 24, aligned: [6, 30] },
  { data: 108, blocks: 4, correction: 16, aligned: [6, 34] },
  { data: 124, blocks: 4, correction: 18, aligned: [6, 22, 38] },
  { data: 154, blocks: 4, correction: 22, aligned: [6, 24, 42] },
  { data: 182, blocks: 5, correction: 22, aligned: [6, 26, 46] },
];

// The field the correction is computed in: 256 elements, modulo x^8 + x^4 + x^3 + x^2 + 1.
const EXP: number[] = [];
const LOG: number[] = [];
for (let i = 0, x = 1; i < 255; i++) {
  EXP[i] = x;
  LOG[x] = i;
  x = x & 0x80 ? (x << 1) ^ 0x11d : x << 1;
}
const at = (list: readonly number[], i: number): number => list[i] ?? 0;
const times = (a: number, b: number): number => (a === 0 || b === 0 ? 0 : at(EXP, (at(LOG, a) + at(LOG, b)) % 255));

function correctionOf(data: readonly number[], length: number): number[] {
  let divisor = [1];
  for (let i = 0; i < length; i++) divisor = [...divisor, 0].map((c, j) => c ^ times(at(divisor, j - 1), at(EXP, i)));
  const rest = [...data, ...Array<number>(length).fill(0)];
  for (let i = 0; i < data.length; i++) {
    const factor = at(rest, i);
    divisor.forEach((c, j) => (rest[i + j] = at(rest, i + j) ^ times(c, factor)));
  }
  return rest.slice(data.length);
}

/** The codewords in the order they are drawn: a codeword of each block in turn, and then the correction likewise. */
function codewords(bytes: Uint8Array, { data, blocks, correction }: Version): number[] {
  const bits = `0100${bytes.length.toString(2).padStart(8, "0")}${Array.from(bytes, (b) => b.toString(2).padStart(8, "0")).join("")}0000`;
  const filled = (bits.match(/.{1,8}/g) ?? []).map((b) => parseInt(b.padEnd(8, "0"), 2)).slice(0, data);
  for (let i = 0; filled.length < data; i++) filled.push(i % 2 === 0 ? 0xec : 0x11);
  const short = Math.floor(data / blocks);
  const long = data % blocks; // the last ones hold one more
  const parts: number[][] = [];
  for (let i = 0, from = 0; i < blocks; i++) {
    const size = short + (i >= blocks - long ? 1 : 0);
    parts.push(filled.slice(from, (from += size)));
  }
  const inTurn = (lists: readonly number[][], longest: number) => Array.from({ length: longest }, (_, i) => lists.flatMap((l) => l[i] ?? [])).flat();
  return [...inTurn(parts, short + 1), ...inTurn(parts.map((p) => correctionOf(p, correction)), correction)];
}

/** `value` with the remainder of its division by `divisor` after it. */
function withRemainder(value: number, divisor: number, length: number): number {
  let rest = value << length;
  for (let bit = 31 - Math.clz32(rest); bit >= length; bit = rest === 0 ? -1 : 31 - Math.clz32(rest)) rest ^= divisor << (bit - length);
  return (value << length) | rest;
}

const MASKS: readonly ((x: number, y: number) => boolean)[] = [
  (x, y) => (x + y) % 2 === 0,
  (_, y) => y % 2 === 0,
  (x) => x % 3 === 0,
  (x, y) => (x + y) % 3 === 0,
  (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0,
  (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
  (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

/** How hard a square is for a camera to read: the least is chosen among the masks. */
function penalty(square: readonly (readonly boolean[])[]): number {
  const size = square.length;
  const columns = square.map((_, x) => square.map((row) => row[x] === true));
  let points = 0;
  let dark = 0;
  for (const line of [...square, ...columns]) {
    const text = line.map(Number).join("");
    for (const [run] of text.matchAll(/0{5,}|1{5,}/g)) points += run.length - 2;
    points += 40 * [...text.matchAll(/(?=10111010000|00001011101)/g)].length;
  }
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const here = square[y]?.[x];
      if (here === true) dark++;
      if (y + 1 < size && x + 1 < size && here === square[y]?.[x + 1] && here === square[y + 1]?.[x] && here === square[y + 1]?.[x + 1]) points += 3;
    }
  }
  return points + 10 * Math.floor(Math.abs((dark * 100) / (size * size) - 50) / 5);
}

/**
 * The rows of the code, true for dark. Null when the text is longer than the largest version drawn takes. Any of the
 * eight masks makes a code of the same text: without `only`, it is the one easiest to read.
 */
export function qrSquare(text: string, only?: number): readonly (readonly boolean[])[] | null {
  const bytes = new TextEncoder().encode(text);
  const index = VERSIONS.findIndex(({ data }) => bytes.length <= data - 2);
  const version = VERSIONS[index];
  if (version === undefined) return null;
  const size = 21 + 4 * index;
  // Null where the data goes.
  const fixed: (boolean | null)[][] = Array.from({ length: size }, () => Array<null>(size).fill(null));
  const set = (x: number, y: number, dark: boolean) => {
    const row = fixed[y];
    if (row !== undefined && x >= 0 && x < size) row[x] = dark;
  };
  for (let i = 8; i < size - 8; i++) {
    set(i, 6, i % 2 === 0);
    set(6, i, i % 2 === 0);
  }
  for (const [cx, cy] of [[3, 3], [size - 4, 3], [3, size - 4]] as const) {
    for (let y = -4; y <= 4; y++) for (let x = -4; x <= 4; x++) set(cx + x, cy + y, ![2, 4].includes(Math.max(Math.abs(x), Math.abs(y))));
  }
  const last = size - 7;
  for (const cy of version.aligned) {
    for (const cx of version.aligned) {
      if ((cx === 6 && cy === 6) || (cx === 6 && cy === last) || (cx === last && cy === 6)) continue; // the corners are taken
      for (let y = -2; y <= 2; y++) for (let x = -2; x <= 2; x++) set(cx + x, cy + y, Math.max(Math.abs(x), Math.abs(y)) !== 1);
    }
  }
  if (index >= 6) {
    const said = withRemainder(index + 1, 0x1f25, 12);
    for (let i = 0; i < 18; i++) {
      const dark = ((said >> i) & 1) === 1;
      set(size - 11 + (i % 3), Math.floor(i / 3), dark);
      set(Math.floor(i / 3), size - 11 + (i % 3), dark);
    }
  }
  const format = (mask: number) => {
    const said = withRemainder(mask, 0x537, 10) ^ 0x5412; // correction M is 00
    for (let i = 0; i < 15; i++) {
      const dark = ((said >> i) & 1) === 1;
      set(8, i < 6 ? i : i < 8 ? i + 1 : size - 15 + i, dark);
      set(i < 8 ? size - 1 - i : i === 8 ? 7 : 14 - i, 8, dark);
    }
    set(8, size - 8, true);
  };
  format(0); // its place is taken before the data is laid

  const stream = codewords(bytes, version).flatMap((c) => Array.from({ length: 8 }, (_, i) => ((c >> (7 - i)) & 1) === 1));
  const free: [x: number, y: number][] = [];
  for (let right = size - 1, up = true; right > 0; right -= 2, up = !up) {
    if (right === 6) right--; // the line of the timing marks
    for (let i = 0; i < size; i++) {
      const y = up ? size - 1 - i : i;
      for (const x of [right, right - 1]) if (fixed[y]?.[x] === null) free.push([x, y]);
    }
  }
  let best: boolean[][] = [];
  let least = Infinity;
  MASKS.forEach((masks, mask) => {
    if (only !== undefined && mask !== only) return;
    format(mask);
    const square = fixed.map((row) => row.map((dark) => dark === true));
    free.forEach(([x, y], i) => {
      const row = square[y];
      if (row !== undefined) row[x] = (stream[i] ?? false) !== masks(x, y);
    });
    const points = penalty(square);
    if (points < least) [best, least] = [square, points];
  });
  return best;
}

/** What a camera needs of white around the code, in squares. */
const MARGIN = 4;

/** The code as the path of an SVG `size` squares wide, its margin included. */
export function qrPath(text: string): { readonly size: number; readonly path: string } | null {
  const square = qrSquare(text);
  if (square === null) return null;
  const path = square.flatMap((row, y) =>
    Array.from(row.map(Number).join("").matchAll(/1+/g), ({ index, 0: { length } }) => `M${index + MARGIN} ${y + MARGIN}h${length}v1h-${length}z`),
  );
  return { size: square.length + 2 * MARGIN, path: path.join("") };
}
