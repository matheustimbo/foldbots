import { describe, expect, it } from 'vitest';
import table from '../data/look-v1.json';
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
  upgradeLook,
  type FoldieLook,
} from '../src/index.ts';

const bento: FoldieLook = { version: 2, shape: 'ears', paint: 'peach', eyes: 'round', mouth: 'smile', cheek: 'spot', temperament: 'calm' };

describe('the look', () => {
  it('has the approved closed sets: 17,280 appearances times four temperaments', () => {
    expect(Object.fromEntries(Object.entries(lookParts).map(([k, v]) => [k, v.length]))).toEqual({
      shape: 8,
      paint: 10,
      eyes: 6,
      mouth: 6,
      cheek: 6,
      temperament: 4,
    });
    expect(lookCount).toBe(69_120);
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
    expect(parseLook({ ...bento, version: 3 }).ok).toBe(false);
    expect(parseLook(null).ok).toBe(false);
    expect(parseLook([bento]).ok).toBe(false);
    expect(parseLook('ears').ok).toBe(false);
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
    const shuffled = JSON.parse('{"temperament":"calm","cheek":"spot","mouth":"smile","eyes":"round","paint":"peach","shape":"ears","version":2}');
    const parsed = parseLook(shuffled);
    expect(parsed.ok && lookToJson(parsed.look)).toBe(lookToJson(bento));
  });
});

describe('reading a look once', () => {
  it('returns what it checked, even from a getter that changes its answer', () => {
    let reads = 0;
    const tricky = { ...bento, get shape() { return reads++ === 0 ? 'ears' : 'glitter'; } };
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

describe('a version 1 look', () => {
  const old = { version: 1, shape: 'cat', paint: 'grape', eyes: 'star', mouth: 'double', cheek: 'freckles', temperament: 'shy' };
  const now: FoldieLook = { version: 2, shape: 'ears', paint: 'grape', eyes: 'round', mouth: 'smile', cheek: 'spot', temperament: 'shy' };

  it('reads as the look it draws as now, and is stored as version 2 from then on', () => {
    expect(parseLook(old)).toEqual({ ok: true, look: now });
    expect(lookFromJson(JSON.stringify(old))).toEqual({ ok: true, look: now });
    expect(lookFromJson(lookToJson(now))).toEqual({ ok: true, look: now });
  });

  it('becomes the design’s suggested shapes, and keeps its colour and temperament', () => {
    const shapes = { sprout: 'drop', cat: 'ears', wave: 'arch', flame: 'kite', clover: 'pebble', bolt: 'tent', curl: 'sheet' };
    for (const [from, to] of Object.entries(shapes)) expect(parseLook({ ...old, shape: from })).toEqual({ ok: true, look: { ...now, shape: to } });
    for (const paint of lookParts.paint) expect(parseLook({ ...old, paint })).toEqual({ ok: true, look: { ...now, paint } });
    for (const temperament of lookParts.temperament) expect(parseLook({ ...old, temperament })).toEqual({ ok: true, look: { ...now, temperament } });
  });

  it('never fails, whatever version 1 allowed: every value of every part follows data/look-v1.json', () => {
    const counts = Object.values(table.parts).map(map => Object.keys(map).length);
    expect(counts).toEqual([7, 10, 4, 4, 5, 4]);
    for (const [part, map] of Object.entries(table.parts)) {
      for (const [from, to] of Object.entries(map)) expect(parseLook({ ...old, [part]: from }), `${part} ${from}`).toEqual({ ok: true, look: { ...now, [part]: to } });
    }
  });

  it('is held to version 1’s own sets, and a version 2 look to its own', () => {
    expect(parseLook({ ...old, shape: 'loaf' }).ok).toBe(false);
    expect(parseLook({ ...old, eyes: 'glitter' }).ok).toBe(false);
    expect(parseLook({ ...old, shape: 'toString' }).ok).toBe(false);
    expect(parseLook({ ...now, shape: 'cat' }).ok).toBe(false);
    expect(parseLook({ ...old, version: '1' }).ok).toBe(false);
  });

  it('upgrades part by part where no version is known: old values change, current ones stay', () => {
    expect(upgradeLook({ shape: 'sprout', paint: 'sky', eyes: 'wide', mouth: 'double', cheek: 'glasses', temperament: 'calm' })).toEqual({
      version: 2, shape: 'drop', paint: 'sky', eyes: 'wide', mouth: 'smile', cheek: 'glasses', temperament: 'calm',
    });
    for (const [part, values] of Object.entries(lookParts)) for (const value of values) expect(upgradeLook({ ...bento, [part]: value })).toEqual({ ...bento, [part]: value });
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
