import type { Temperament } from './look.ts';
import { motion } from './motion/table.ts';
import type { Reaction } from './motion/types.ts';

/**
 * Pure triggers from the study, for the app's composer and clock: what the owner does becomes a reaction
 * or a modifier. The app decides when to call them; the avatar only plays the result.
 */

const fold = (s: string): string => s.normalize('NFD').replace(/\p{Mn}/gu, '').toLowerCase();

/** Five or more letters, all capitals. */
export function isShouting(text: string): boolean {
  const letters = text.replace(/[^\p{L}]/gu, '');
  return letters.length >= 5 && letters === letters.toUpperCase() && letters !== letters.toLowerCase();
}

export const isLongPaste = (pasted: string): boolean => pasted.length > 180;

export const isThanks = (message: string): boolean => /\b(obrigad[oa]|valeu|brigad[oa])\b/.test(fold(message));

/** Names whose start the owner is typing after an @ at the end of the field. */
export function mentionedNames(text: string, names: readonly string[]): string[] {
  const m = text.match(/@(\p{L}+)$/u);
  if (!m?.[1]) return [];
  const query = fold(m[1]);
  return names.filter(name => fold(name).startsWith(query));
}

export interface ComposerMemory {
  readonly text: string;
  /** Shouting already played for this message. */
  readonly shouted: boolean;
}

export const emptyComposer: ComposerMemory = { text: '', shouted: false };

/** The reactions one edit of the field plays, and what to remember for the next edit. */
export function composerEdit(before: ComposerMemory, text: string): { readonly reactions: Reaction[]; readonly memory: ComposerMemory } {
  const reactions: Reaction[] = [];
  let shouted = before.shouted;
  if (!shouted && isShouting(text)) {
    shouted = true;
    reactions.push('allCaps');
  }
  if (before.text.length >= 4 && text.length === 0) {
    reactions.push('erasedAll');
    shouted = false;
  }
  return { reactions, memory: { text, shouted } };
}

export type BoredomStage = 'none' | 'seek' | 'drowsy' | 'asleep';

/** How bored an idle bot is after this long without interaction. The demo clock runs in seconds. */
export function boredom(idleMs: number, temperament: Temperament, clock: 'app' | 'demo' = 'app'): BoredomStage {
  const patience = motion.temperaments[temperament].patience;
  const [seek, drowsy, asleep] = motion.guided.boredom[clock].map(ms => ms * patience) as [number, number, number];
  if (idleMs > asleep) return 'asleep';
  if (idleMs > drowsy) return 'drowsy';
  if (idleMs > seek) return 'seek';
  return 'none';
}
