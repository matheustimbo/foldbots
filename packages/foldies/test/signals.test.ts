import { describe, expect, it } from 'vitest';
import { boredom, composerEdit, emptyComposer, isLongPaste, isShouting, isThanks, mentionedNames } from '../src/index.ts';

describe('composer signals', () => {
  it('hears shouting only from five capital letters on', () => {
    expect(isShouting('OLÁ!')).toBe(false);
    expect(isShouting('PARA AGORA')).toBe(true);
    expect(isShouting('Para AGORA')).toBe(false);
    expect(isShouting('12345 !!!')).toBe(false);
  });

  it('counts a paste as long past 180 characters', () => {
    expect(isLongPaste('x'.repeat(180))).toBe(false);
    expect(isLongPaste('x'.repeat(181))).toBe(true);
  });

  it('hears thanks with or without accents and case', () => {
    expect(isThanks('Muito OBRIGADA!')).toBe(true);
    expect(isThanks('valeu')).toBe(true);
    expect(isThanks('brigado, viu')).toBe(true);
    expect(isThanks('obrigatório')).toBe(false);
  });

  it('matches names after an @ at the end, ignoring accents', () => {
    expect(mentionedNames('oi @to', ['Tomé', 'Íris', 'Toni'])).toEqual(['Tomé', 'Toni']);
    expect(mentionedNames('oi @iri', ['Tomé', 'Íris'])).toEqual(['Íris']);
    expect(mentionedNames('oi @', ['Tomé'])).toEqual([]);
    expect(mentionedNames('@tomé disse', ['Tomé'])).toEqual([]);
  });

  it('plays shouting once per message and erased-all when four or more letters go', () => {
    let memory = emptyComposer;
    const play = (text: string) => {
      const r = composerEdit(memory, text);
      memory = r.memory;
      return r.reactions;
    };
    expect(play('PARA')).toEqual([]);
    expect(play('PARAR')).toEqual(['allCaps']);
    expect(play('PARARR')).toEqual([]);
    expect(play('')).toEqual(['erasedAll']);
    expect(play('abc')).toEqual([]);
    expect(play('')).toEqual([]);
    expect(play('AGORA')).toEqual(['allCaps']);
  });
});

describe('boredom', () => {
  it('seeks, gets drowsy and sleeps at 2, 15 and 40 minutes, times patience', () => {
    const min = 60_000;
    expect(boredom(1 * min, 'curious')).toBe('none');
    expect(boredom(3 * min, 'curious')).toBe('seek');
    expect(boredom(16 * min, 'curious')).toBe('drowsy');
    expect(boredom(41 * min, 'curious')).toBe('asleep');
    expect(boredom(33 * min, 'calm')).toBe('asleep');
    expect(boredom(41 * min, 'shy')).toBe('drowsy');
  });

  it('runs in seconds on the demo clock', () => {
    expect(boredom(13_000, 'curious', 'demo')).toBe('seek');
    expect(boredom(51_000, 'curious', 'demo')).toBe('asleep');
  });
});
