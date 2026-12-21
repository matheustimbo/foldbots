import { cheeks, eyeStyles, lookJsonMaxBytes, mouths, paints, shapes, temperaments } from './generated/look.ts';

export { cheeks, eyeStyles, lookCount, lookJsonMaxBytes, mouths, paints, shapes, temperaments } from './generated/look.ts';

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

const fields: readonly string[] = ['version', ...Object.keys(lookParts)];

/** Validates a look from storage or the wire. Each field is read once, so what passes is what returns. */
export function parseLook(input: unknown): LookResult {
  if (typeof input !== 'object' || input === null || Array.isArray(input)) return { ok: false, error: 'a look is an object' };
  const record = input as Record<string, unknown>;
  for (const key of Object.keys(record)) {
    if (!fields.includes(key)) return { ok: false, error: `unknown field "${key}"` };
  }
  if (record['version'] !== 1) return { ok: false, error: 'version must be 1' };
  const read: Record<string, unknown> = {};
  for (const [part, values] of Object.entries(lookParts)) {
    const value = record[part];
    if (!(values as readonly unknown[]).includes(value)) return { ok: false, error: `${part} must be one of ${values.join(', ')}` };
    read[part] = value;
  }
  const r = read as Omit<FoldieLook, 'version'>;
  return {
    ok: true,
    look: { version: 1, shape: r.shape, paint: r.paint, eyes: r.eyes, mouth: r.mouth, cheek: r.cheek, temperament: r.temperament },
  };
}

/** Parses a stored look. Input over lookJsonMaxBytes UTF-8 bytes is refused before parsing. */
export function lookFromJson(json: string): LookResult {
  // A UTF-8 encoding is never shorter than its UTF-16 length, so long strings are refused unread.
  if (json.length > lookJsonMaxBytes || new TextEncoder().encode(json).length > lookJsonMaxBytes) {
    return { ok: false, error: `a stored look is at most ${lookJsonMaxBytes} bytes` };
  }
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
