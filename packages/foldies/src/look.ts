import type { TemperamentKey } from './motion/types.ts';

export const shapes = ['sprout', 'cat', 'wave', 'flame', 'clover', 'bolt', 'curl'] as const;
export const paints = ['iris', 'peach', 'mint', 'sky', 'leaf', 'sun', 'pitanga', 'sand', 'grape', 'ice'] as const;
export const eyeStyles = ['sparkle', 'moon', 'star', 'seed'] as const;
export const mouths = ['smile', 'double', 'dot', 'none'] as const;
export const cheeks = ['dashes', 'freckles', 'spot', 'heart', 'plain'] as const;
export const temperaments = ['calm', 'shy', 'lively', 'curious'] as const satisfies readonly TemperamentKey[];

export type Shape = (typeof shapes)[number];
export type Paint = (typeof paints)[number];
export type EyeStyle = (typeof eyeStyles)[number];
export type Mouth = (typeof mouths)[number];
export type Cheek = (typeof cheeks)[number];
export type Temperament = (typeof temperaments)[number];

/** What a bot looks like and how it moves: the data a client stores and sends. */
export interface FoldieLook {
  readonly version: 1;
  readonly shape: Shape;
  readonly paint: Paint;
  readonly eyes: EyeStyle;
  readonly mouth: Mouth;
  readonly cheek: Cheek;
  readonly temperament: Temperament;
}

export const lookParts = {
  shape: shapes,
  paint: paints,
  eyes: eyeStyles,
  mouth: mouths,
  cheek: cheeks,
  temperament: temperaments,
} as const;
export type LookPart = keyof typeof lookParts;

export type LookResult = { readonly ok: true; readonly look: FoldieLook } | { readonly ok: false; readonly error: string };

const fields = ['version', ...Object.keys(lookParts)] as const;

export function parseLook(input: unknown): LookResult {
  if (typeof input !== 'object' || input === null || Array.isArray(input)) return { ok: false, error: 'a look is an object' };
  const record = input as Record<string, unknown>;
  for (const key of Object.keys(record)) {
    if (!(fields as readonly string[]).includes(key)) return { ok: false, error: `unknown field "${key}"` };
  }
  if (record['version'] !== 1) return { ok: false, error: 'version must be 1' };
  for (const [part, values] of Object.entries(lookParts)) {
    const value = record[part];
    if (!(values as readonly unknown[]).includes(value)) {
      return { ok: false, error: `${part} must be one of ${values.join(', ')}` };
    }
  }
  const r = record as unknown as FoldieLook;
  return {
    ok: true,
    look: { version: 1, shape: r.shape, paint: r.paint, eyes: r.eyes, mouth: r.mouth, cheek: r.cheek, temperament: r.temperament },
  };
}

export function lookFromJson(json: string): LookResult {
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    return { ok: false, error: 'not JSON' };
  }
  return parseLook(value);
}

export function lookToJson(look: FoldieLook): string {
  return JSON.stringify({
    version: look.version,
    shape: look.shape,
    paint: look.paint,
    eyes: look.eyes,
    mouth: look.mouth,
    cheek: look.cheek,
    temperament: look.temperament,
  });
}

/** Every visual combination times every temperament. */
export const lookCount = Object.values(lookParts).reduce((n, values) => n * values.length, 1);
