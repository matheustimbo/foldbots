/**
 * mulberry32: a 32-bit seeded generator, uniform in [0, 1). Integer steps only (Math.imul, shifts),
 * so every language with 32-bit integer arithmetic draws the same sequence from the same seed.
 */
export function seeded(seed: number): () => number {
  let a = seed | 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** A 32-bit FNV-style hash for seeding: per code point, its first UTF-16 unit is xored in, then multiplied by 16777619. */
export const hash = (s: string): number => [...s].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 16777619), 2166136261);
