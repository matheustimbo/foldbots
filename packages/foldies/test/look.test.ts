import { describe, expect, it } from 'vitest';
import { lookCount, lookFromJson, lookParts, lookToJson, parseLook, type FoldieLook } from '../src/index.ts';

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
