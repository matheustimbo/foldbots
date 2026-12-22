import { lookV1 } from './generated/look-v1.ts';
import { cheeks, eyeStyles, lookJsonMaxBytes, lookVersion, mouths, paints, shapes, temperaments } from './generated/look.ts';

export { cheeks, eyeStyles, lookCount, lookJsonMaxBytes, mouths, paints, shapes, temperaments } from './generated/look.ts';

export type Shape = (typeof shapes)[number];
export type Paint = (typeof paints)[number];
export type EyeStyle = (typeof eyeStyles)[number];
export type Mouth = (typeof mouths)[number];
/** The extra on the face. Named after the cheek marks of version 1, which it took over from. */
export type Cheek = (typeof cheeks)[number];
export type Temperament = (typeof temperaments)[number];

/** What a bot looks like and how it moves: the data a client stores and sends. */
export interface FoldieLook {
  readonly version: typeof lookVersion;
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

/** Any value a part has had: of version 1 or of this one. A value in both means the same part. */
export type EverPart<P extends LookPart> = keyof (typeof lookV1)[P] | FoldieLook[P];
export type EverLookParts = { readonly [P in LookPart]: EverPart<P> };

/** The look these parts draw as now: a part of version 1 becomes what data/look-v1.json says. */
export function upgradeLook(parts: EverLookParts): FoldieLook {
  const now = <P extends LookPart>(part: P): FoldieLook[P] => {
    const map: Readonly<Record<string, string>> = lookV1[part];
    const value = parts[part] as string;
    return (Object.hasOwn(map, value) ? map[value] : value) as FoldieLook[P];
  };
  return {
    version: lookVersion,
    shape: now('shape'),
    paint: now('paint'),
    eyes: now('eyes'),
    mouth: now('mouth'),
    cheek: now('cheek'),
    temperament: now('temperament'),
  };
}

export type LookResult = { readonly ok: true; readonly look: FoldieLook } | { readonly ok: false; readonly error: string };

/**
 * Validates a look from storage or the wire. Each field is read once, so what passes is what returns.
 * A version 1 look is held to version 1's sets and returned as the look it draws as now.
 */
export function parseLook(input: unknown): LookResult {
  if (typeof input !== 'object' || input === null || Array.isArray(input)) return { ok: false, error: 'a look is an object' };
  const record = input as Record<string, unknown>;
  for (const key of Object.keys(record)) {
    if (key !== 'version' && !Object.hasOwn(lookParts, key)) return { ok: false, error: `unknown field "${key}"` };
  }
  const version = record['version'];
  if (version !== 1 && version !== lookVersion) return { ok: false, error: `version must be 1 or ${lookVersion}` };
  const read: Record<string, unknown> = {};
  for (const part of Object.keys(lookParts) as LookPart[]) {
    const values: readonly unknown[] = version === 1 ? Object.keys(lookV1[part]) : lookParts[part];
    const value = record[part];
    if (!values.includes(value)) return { ok: false, error: `${part} must be one of ${values.join(', ')}` };
    read[part] = value;
  }
  return { ok: true, look: upgradeLook(read as EverLookParts) };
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
