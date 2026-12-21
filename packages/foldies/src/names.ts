/** Longest bot name, in characters as a reader sees them, that a label carries whole. */
export const nameLimit = 40;

let graphemes: Intl.Segmenter | null | undefined;
const characters = (text: string): string[] => {
  graphemes ??= typeof Intl.Segmenter === 'function' ? new Intl.Segmenter(undefined, { granularity: 'grapheme' }) : null;
  return graphemes ? Array.from(graphemes.segment(text), s => s.segment) : Array.from(text);
};

/** The name a label reads: trimmed, `unnamed` when empty, cut with an ellipsis past `limit` characters. */
export function boundedName(name: string, unnamed: string, limit = nameLimit): string {
  const clean = name.replace(/\s+/g, ' ').trim();
  if (!clean) return unnamed;
  const chars = characters(clean);
  return chars.length > limit ? chars.slice(0, limit - 1).join('').trimEnd() + '…' : clean;
}
