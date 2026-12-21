import { describe, expect, it } from 'vitest';
import stored from '../data/fixtures.json?raw';
import { fixtureCases } from '../tools/fixtures/cases.ts';
import { firstMismatch, loadFrames, runCase, tolerance, type FixtureCase } from '../tools/fixtures/run.ts';
import { fixturesText } from '../tools/fixtures/text.ts';

const file = JSON.parse(stored) as { tolerance: number; cases: FixtureCase[] };

describe('engine fixtures', () => {
  it('are what the generator writes now, byte for byte, every time', () => {
    const text = fixturesText();
    expect(fixturesText()).toBe(text);
    expect(text === stored, 'data/fixtures.json is stale: run pnpm run fixtures').toBe(true);
  });

  it('state the tolerance a replay is held to', () => {
    expect(file.tolerance).toBe(tolerance);
  });

  it('cover every case the generator lists, each once', () => {
    const names = file.cases.map(c => c.name);
    expect(new Set(names).size).toBe(names.length);
    expect(names).toEqual(fixtureCases().map(c => c.name));
  });

  it('tell a drift past the tolerance from one inside it', () => {
    const c = file.cases.find(x => x.name === 'state/working')!;
    const expected = loadFrames(c.frames);
    const nudge = (by: number) => {
      const actual = loadFrames(c.frames);
      actual.channels.bodyY = actual.channels.bodyY.map((v, i) => (i === 3 ? v + by : v));
      return firstMismatch(expected, actual);
    };
    expect(nudge(tolerance / 2)).toBeNull();
    expect(nudge(tolerance * 2)).toMatch(/^bodyY at \d+ ms/);
  });

  describe('replayed from the file’s own scripts', () => {
    for (const c of file.cases) {
      it(c.name, () => {
        expect(firstMismatch(loadFrames(c.frames), runCase(c))).toBeNull();
      });
    }
  });
});
