import { describe, expect, it } from 'vitest';
import {
  fallbackState,
  isFoldieState,
  lookCount,
  lookFromJson,
  lookJsonMaxBytes,
  lookParts,
  lookToJson,
  parseLook,
  stateKeys,
  stateOrFallback,
  type FoldieLook,
} from '../src/index.ts';

const bento: FoldieLook = { version: 1, shape: 'cat', paint: 'peach', eyes: 'sparkle', mouth: 'double', cheek: 'freckles', temperament: 'calm' };

describe('the look', () => {
  it('has the approved closed sets: 5,600 appearances times four temperaments', () => {
    expect(Object.fromEntries(Object.entries(lookParts).map(([k, v]) => [k, v.length]))).toEqual({
      shape: 7,
      paint: 10,
      eyes: 4,
      mouth: 4,
      cheek: 5,
      temperament: 4,
    });
    expect(lookCount).toBe(22_400);
  });

  it('accepts a valid look', () => {
    expect(parseLook(bento)).toEqual({ ok: true, look: bento });
  });

  it.each(Object.keys(lookParts))('refuses a %s outside its set', part => {
    const result = parseLook({ ...bento, [part]: 'glitter' });
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toContain(part);
  });

  it.each(Object.keys(lookParts))('refuses a look without %s', part => {
    const partial: Record<string, unknown> = { ...bento };
    delete partial[part];
    expect(parseLook(partial).ok).toBe(false);
  });

  it('refuses unknown fields, other versions and non-objects', () => {
    expect(parseLook({ ...bento, hat: 'top' })).toEqual({ ok: false, error: 'unknown field "hat"' });
    expect(parseLook({ ...bento, version: 2 }).ok).toBe(false);
    expect(parseLook(null).ok).toBe(false);
    expect(parseLook([bento]).ok).toBe(false);
    expect(parseLook('cat').ok).toBe(false);
    expect(lookFromJson('{').ok).toBe(false);
  });

  it('refuses inherited values that are not own data', () => {
    expect(parseLook({ ...bento, shape: 'toString' }).ok).toBe(false);
    expect(parseLook({ ...bento, paint: ['peach'] }).ok).toBe(false);
  });

  it('round-trips every value of every part through JSON', () => {
    for (const [part, values] of Object.entries(lookParts)) {
      for (const value of values) {
        const look = { ...bento, [part]: value } as FoldieLook;
        const json = lookToJson(look);
        expect(lookFromJson(json)).toEqual({ ok: true, look });
        expect(lookToJson(JSON.parse(json) as FoldieLook)).toBe(json);
      }
    }
  });

  it('writes the same JSON whatever the key order of the input', () => {
    const shuffled = JSON.parse('{"temperament":"calm","cheek":"freckles","mouth":"double","eyes":"sparkle","paint":"peach","shape":"cat","version":1}');
    const parsed = parseLook(shuffled);
    expect(parsed.ok && lookToJson(parsed.look)).toBe(lookToJson(bento));
  });
});

describe('reading a look once', () => {
  it('returns what it checked, even from a getter that changes its answer', () => {
    let reads = 0;
    const tricky = { ...bento, get shape() { return reads++ === 0 ? 'cat' : 'glitter'; } };
    const result = parseLook(tricky);
    expect(result).toEqual({ ok: true, look: bento });
    expect(reads).toBe(1);
  });

  it('refuses stored input over the byte limit before parsing it', () => {
    const padded = lookToJson(bento).replace('{', '{' + ' '.repeat(lookJsonMaxBytes));
    expect(lookFromJson(padded)).toEqual({ ok: false, error: `a stored look is at most ${lookJsonMaxBytes} bytes` });
    const wide = lookToJson(bento).replace('{', '{' + 'é'.repeat(600));
    expect(wide.length).toBeLessThan(lookJsonMaxBytes);
    expect(lookFromJson(wide).ok).toBe(false);
    expect(lookFromJson(' '.repeat(lookJsonMaxBytes - lookToJson(bento).length) + lookToJson(bento))).toEqual({ ok: true, look: bento });
  });
});

describe('the state', () => {
  it('knows every state and falls back to idle for anything else', () => {
    for (const s of stateKeys) expect(stateOrFallback(s)).toBe(s);
    for (const junk of ['sleeping', '', 'toString', null, 3, { state: 'idle' }]) {
      expect(isFoldieState(junk)).toBe(false);
      expect(stateOrFallback(junk)).toBe(fallbackState);
    }
    expect(fallbackState).toBe('idle');
  });
});
