import type { ReactElement } from 'react';
import type { Frame } from './engine.ts';
import { colors, geometry, mixHex, round2 as r2, type MouthShape } from './geometry.ts';
import type { FoldieLook } from './look.ts';
import { bandPath, creasePath, folded } from './outline.ts';

const { ink, white } = colors;
const { brows, glasses, highlight, mouthDot, mouthOpen, spot } = geometry;
const clamp = (v: number, a: number, b: number): number => (v < a ? a : v > b ? b : v);

type Value = string | number;
/** Writes one attribute of one part, by the part's data-part name. */
export type Write = (part: string, attr: string, value: Value) => void;
/** Every animated attribute per part, as the first paint sets them. */
export type FirstPaint = ReadonlyMap<string, Readonly<Record<string, Value>>>;

/** A stroke mouth, its middle moved down by `curve`. */
const mouthPath = ({ from, control, to }: Extract<MouthShape, { kind: 'stroke' }>, curve: number): string =>
  `M${from[0]} ${from[1]}Q${control[0]} ${r2(control[1] + geometry.mouthStroke.bend * curve)} ${to[0]} ${to[1]}`;

/** What the look wears that follows its eyes, about the point between them, or null. */
function wornPath(look: FoldieLook, lift: number): string | null {
  const gap = geometry.shapes[look.shape].eyeGap;
  if (look.cheek === 'glasses') {
    const r = r2(gap * glasses.r);
    const lens = (x: number) => `M${r2(x - r)} 0a${r} ${r} 0 1 1 ${r2(2 * r)} 0a${r} ${r} 0 1 1 ${r2(-2 * r)} 0`;
    return `${lens(-gap)}${lens(gap)}M${r2(r - gap)} 0H${r2(gap - r)}`;
  }
  if (look.cheek === 'brows') {
    const brow = (x: number, ends: typeof brows.left) => `M${ends.map(([dx, y, up]) => `${r2(x + dx)} ${r2(y + up * lift)}`).join('L')}`;
    return brow(-gap, brows.left) + brow(gap, brows.right);
  }
  return null;
}

/**
 * Every animated attribute of every part for one frame. The painter writes what changed; the first
 * paint, on the server or before effects, renders them as attributes. `small` is a face with no mouth.
 */
export function paintFrame(frame: Frame, look: FoldieLook, small: boolean, write: Write): void {
  const o = frame.values;
  const shape = geometry.shapes[look.shape];
  const [faceX, faceY] = shape.face;
  write('body', 'transform', `translate(${r2(o.bodyX)} ${r2(o.bodyY)}) rotate(${r2(o.bodySpin % 360)} 50 55) rotate(${r2(o.bodyTilt + shape.tilt)} 50 91) translate(50 91) scale(${r2(1 + o.bodyScaleX)} ${r2(1 + o.bodyScaleY)}) translate(-50 -91)`);

  const paint = geometry.paints[look.paint];
  const skin = mixHex(paint, colors.paused, clamp(o.pauseTint, 0, 1));
  const { sheet, flap } = folded(look.shape, (o.foldOpen + o.foldPeek) * frame.foldClose * shape.foldScale);
  write('skin', 'd', sheet);
  write('skin', 'fill', skin);
  if (look.cheek === 'crease') write('trim', 'fill', mixHex(skin, ink, geometry.crease.ink));
  if (look.cheek === 'band') write('trim', 'fill', mixHex(skin, white, geometry.band.white));
  write('fold', 'd', flap);
  write('fold', 'fill', frame.foldColor === 'own' ? mixHex(paint, white, geometry.ownFoldWhite) : geometry.foldColors[frame.foldColor]);

  const { room } = geometry.folds[shape.fold];
  write('face', 'transform', `translate(${r2(faceX + o.faceX + o.asideX * room[0])} ${r2(faceY + o.faceY + o.asideY * room[1])})`);
  const gazeX = frame.gazeX * geometry.gazeTravel[0];
  const gazeY = frame.gazeY * geometry.gazeTravel[1];
  const open = Math.max(0.06, 1 + o.eyeOpen);
  const size = 1 + o.eyeSize;
  const eye = geometry.eyes[look.eyes];
  const drawn = frame.eyes === 'open' ? null : geometry.drawnEyes[frame.eyes];
  // An upright stroke gets shorter as it closes, and only flattens once it is a dot.
  const flat = eye.kind === 'stroke' && !drawn ? Math.min(1, open * 2) : open;
  for (const j of [0, 1] as const) {
    write(`eye${j}`, 'transform', `translate(${r2(gazeX + (j ? shape.eyeGap : -shape.eyeGap))} ${r2(gazeY)}) scale(${r2(size)} ${r2(size * flat)})`);
    write(`pupil${j}`, 'visibility', drawn ? 'hidden' : 'visible');
    if (eye.kind === 'stroke') write(`pupil${j}`, 'd', `M0 ${r2(-eye.half * Math.max(open, 0.5))}V${r2(eye.half * Math.max(open, 0.5))}`);
    write(`drawnEye${j}`, 'd', drawn ? (j ? drawn.right : drawn.left) : '');
    if (drawn) write(`drawnEye${j}`, 'stroke-width', frame.eyes === 'happy' && look.cheek === 'glasses' ? glasses.happyEyes : drawn.width);
  }
  const worn = wornPath(look, clamp(o.browLift, 0, 1));
  if (worn !== null) {
    write('worn', 'd', worn);
    write('worn', 'transform', `translate(${r2(gazeX)} ${r2(gazeY)})`);
  }

  if (!small) {
    const mouth = geometry.mouths[frame.mouth ?? look.mouth];
    // A look without a mouth stays without one while it talks or gasps.
    const talking = mouth.kind !== 'none' && o.mouthOpen > mouthOpen.threshold;
    write('mouth', 'transform', `translate(${r2(o.mouthX)} ${geometry.mouthY})`);
    write('mouthLine', 'd', mouth.kind === 'stroke' && !talking ? mouthPath(mouth, o.mouthCurve) : '');
    write('mouthDot', 'visibility', talking || mouth.kind === 'dot' ? 'visible' : 'hidden');
    write('mouthDot', 'rx', talking ? r2(mouthOpen.rx[0] + mouthOpen.rx[1] * o.mouthOpen) : mouthDot.rx);
    write('mouthDot', 'ry', talking ? r2(mouthOpen.ry[0] + mouthOpen.ry[1] * o.mouthOpen) : mouthDot.ry);
  }

  const zz = o.fxSleep;
  write('sleep', 'opacity', r2(zz > 0 ? Math.sin(Math.PI * clamp(zz, 0, 1)) : 0));
  if (zz > 0) write('sleep', 'transform', `translate(0 ${r2(-8 * zz)})`);
}

/** The attributes of one frame per part, for the first paint. */
export function firstPaint(frame: Frame, look: FoldieLook, small: boolean): FirstPaint {
  const parts = new Map<string, Record<string, Value>>();
  paintFrame(frame, look, small, (part, attr, value) => {
    const name = attr === 'stroke-width' ? 'strokeWidth' : attr;
    parts.set(part, { ...parts.get(part), [name]: value });
  });
  return parts;
}

const pen = { fill: 'none', stroke: ink, strokeLinecap: 'round', strokeLinejoin: 'round' } as const;

/**
 * The avatar's vector skeleton, drawn with the first paint's attributes. React sets those once; the
 * painter owns them after that, so the first paint is computed once per mount and never changes.
 * `small` leaves the mouth out; a change of it needs a new skeleton and painter.
 */
export function FoldieSkeleton({ look, small, outline: separation, first }: { look: FoldieLook; small: boolean; outline?: string | undefined; first: FirstPaint }): ReactElement {
  const at = (part: string) => ({ 'data-part': part, ...first.get(part) });
  const { face, eyeGap } = geometry.shapes[look.shape];
  const eye = geometry.eyes[look.eyes];
  const eyeGroup = (j: 0 | 1) => (
    <g {...at(`eye${j}`)} key={j}>
      {eye.kind === 'stroke' ? (
        <path {...pen} strokeWidth={eye.width} {...at(`pupil${j}`)} />
      ) : (
        <g {...at(`pupil${j}`)}>
          <path d={eye.d} fill={ink} />
          {eye.highlight ? <circle cx={highlight.cx} cy={highlight.cy} r={highlight.r} fill={colors.highlight} /> : null}
        </g>
      )}
      <path {...pen} {...at(`drawnEye${j}`)} />
    </g>
  );
  return (
    <>
      <g {...at('body')}>
        <path {...(separation ? { stroke: separation, strokeWidth: geometry.separation, strokeLinejoin: 'round', paintOrder: 'stroke' } : {})} {...at('skin')} />
        {look.cheek === 'crease' ? <path d={creasePath(look.shape)} {...at('trim')} /> : null}
        {look.cheek === 'band' ? <path d={bandPath(look.shape)} {...at('trim')} /> : null}
        <path {...at('fold')} />
        <g {...at('face')}>
          {eyeGroup(0)}
          {eyeGroup(1)}
          {small ? null : (
            <g {...at('mouth')}>
              <path {...pen} strokeWidth={geometry.mouthStroke.width} {...at('mouthLine')} />
              <ellipse cy={mouthDot.cy} fill={ink} {...at('mouthDot')} />
            </g>
          )}
          {look.cheek === 'glasses' || look.cheek === 'brows' ? <path {...pen} strokeWidth={look.cheek === 'glasses' ? glasses.width : brows.width} {...at('worn')} /> : null}
        </g>
        {look.cheek === 'spot' ? <circle cx={face[0] - eyeGap + spot.dx} cy={face[1] + spot.dy} r={spot.r} fill={ink} /> : null}
      </g>
      <g {...pen} stroke={geometry.paints[look.paint]} {...at('sleep')}>
        {geometry.sleep.map(({ d, width }) => (
          <path d={d} strokeWidth={width} key={d} />
        ))}
      </g>
    </>
  );
}

export type Painter = (frame: Frame) => void;

/** Binds to a rendered skeleton and writes only the attributes that changed since the last frame. */
export function createPainter(root: Element, look: FoldieLook, small: boolean): Painter {
  const parts = new Map<string, Element>();
  root.querySelectorAll('[data-part]').forEach(el => parts.set(el.getAttribute('data-part') ?? '', el));
  const cache = new Map<string, Map<string, string>>();
  const write: Write = (part, attr, value) => {
    let c = cache.get(part);
    if (!c) cache.set(part, (c = new Map()));
    const v = String(value);
    if (c.get(attr) === v) return;
    const el = parts.get(part);
    if (!el) throw new Error(`Foldie skeleton has no part ${part}`);
    el.setAttribute(attr, v);
    c.set(attr, v);
  };
  return frame => paintFrame(frame, look, small, write);
}
