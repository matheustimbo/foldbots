import type { ReactElement } from 'react';
import type { Frame } from './engine.ts';
import { colors, foldPath, geometry, linePath, mixHex, mouthLine, round2 as r2, signMarks, type Mark } from './geometry.ts';
import type { FoldieLook } from './look.ts';
import type { Sign } from './motion/types.ts';

const { ink } = colors;
const { signs, fx } = geometry;
const signNames = Object.keys(signs) as Sign[];
const clamp = (v: number, a: number, b: number): number => (v < a ? a : v > b ? b : v);

type Value = string | number;
/** Writes one attribute of one part, by the part's data-part name. */
export type Write = (part: string, attr: string, value: Value) => void;
/** Every animated attribute per part, as the first paint sets them. */
export type FirstPaint = ReadonlyMap<string, Readonly<Record<string, Value>>>;

/**
 * Every animated attribute of every part for one frame. The painter writes what changed; the first
 * paint, on the server or before effects, renders them as attributes. `small` picks the small sign
 * marks, as the skeleton drew them.
 */
export function paintFrame(frame: Frame, look: FoldieLook, small: boolean, write: Write): void {
  const o = frame.values;
  const L = clamp((o.foldOpen + o.foldPeek) * frame.foldClose, 0, 1.3);
  write('body', 'transform', `translate(${r2(o.bodyX)} ${r2(o.bodyY)}) rotate(${r2(o.bodySpin % 360)} 50 55) rotate(${r2(o.bodyTilt)} 50 95) translate(50 95) scale(${r2(1 + o.bodyScaleX)} ${r2(1 + o.bodyScaleY)}) translate(-50 -95)`);
  write('skin', 'fill', mixHex(geometry.paints[look.paint], colors.paused, clamp(o.pauseTint, 0, 1)));
  write('face', 'transform', `translate(${r2(o.faceX)} ${r2(o.faceY)})`);
  const open = Math.max(0.06, 1 + o.eyeOpen);
  const size = 1 + o.eyeSize;
  const isOpen = frame.eyes === 'open';
  for (const j of [0, 1] as const) {
    const [x0, y0] = geometry.eyeCentres[j];
    const bx = x0 + (j ? o.rightEyeX : 0);
    const by = y0 + (j ? o.rightEyeY : 0);
    const gx = isOpen ? frame.gazeX * 3.2 : frame.gazeX * 1.2;
    const gy = isOpen ? frame.gazeY * 2.4 : frame.gazeY * 0.8;
    const spin = frame.eyes === 'spiral' ? ` rotate(${r2(o.eyeSpin * (j ? -1 : 1))})` : '';
    write(`eye${j}`, 'transform', `translate(${r2(bx + gx)} ${r2(by + gy)})${spin} scale(${r2(size)} ${r2(size * open)})`);
    write(`pupil${j}`, 'visibility', isOpen ? 'visible' : 'hidden');
    if (!frame.small) write(`highlight${j}`, 'transform', `translate(${r2(-frame.gazeX * 0.9)} ${r2(-frame.gazeY * 0.7)})`);
    const drawn = isOpen ? null : geometry.drawnEyes[frame.eyes][j];
    write(`drawnEye${j}`, 'd', drawn ? drawn.d : '');
    if (drawn) write(`drawnEye${j}`, 'stroke-width', drawn.width);
  }
  const mouthKind = frame.mouthDot ? 'dot' : look.mouth;
  const talking = o.mouthOpen > geometry.mouthOpen.threshold;
  const line = mouthLine(mouthKind, o.mouthCurve);
  write('mouth', 'd', !talking && line ? line.d : '');
  if (line) write('mouth', 'stroke-width', line.width);
  write('mouth', 'transform', `translate(${r2(o.mouthX)} 0)`);
  write('mouthDot', 'visibility', !talking && mouthKind === 'dot' ? 'visible' : 'hidden');
  write('mouthOpen', 'visibility', talking ? 'visible' : 'hidden');
  if (talking) {
    const m = geometry.mouthOpen;
    write('mouthOpen', 'ry', r2(m.ry[0] + m.ry[1] * o.mouthOpen));
    write('mouthOpen', 'rx', r2(m.rx[0] + m.rx[1] * o.mouthOpen));
    write('mouthOpen', 'cx', r2(m.cx + o.mouthX));
  }
  write('blush', 'opacity', r2(clamp(o.blush, 0, 1) * geometry.blush.opacity));
  write('fold', 'd', foldPath(L));
  write('fold', 'fill', geometry.foldColors[frame.foldColor]);
  const sign = frame.sign;
  for (const name of signNames) write(`sign-${name}`, 'display', name === sign ? 'inline' : 'none');
  const signOpacity = clamp((L - 0.55) / 0.35, 0, 1);
  write('sign', 'opacity', r2(signOpacity));
  if (sign && signOpacity > 0) {
    const [px, py] = signs[sign].pivot;
    const [ox, oy] = geometry.signOffset;
    write('sign', 'transform', `translate(${ox} ${r2(oy + o.signY)}) rotate(${r2(o.signTilt)} ${px} ${py}) translate(${px} ${py}) scale(${r2(1 + o.signScale)}) translate(${-px} ${-py})`);
    const f = o.signPhase;
    const marks = signMarks(sign, small);
    if (signs[sign].sequence === 'bubble') {
      const fade = 1 - clamp((f - 0.9) / 0.1, 0, 1);
      marks.forEach((mark, i) => {
        if (mark.kind === 'ring') write(`sign-${sign}-${i}`, 'r', r2(mark.r * clamp(f / 0.12, 0, 1) * fade));
      });
    } else if (signs[sign].sequence === 'lines') {
      marks.forEach((mark, i) => {
        if (mark.kind !== 'line') return;
        const len = mark.length * clamp(f * marks.length - i, 0, 1);
        write(`sign-${sign}-${i}`, 'd', linePath(mark, len));
        write(`sign-${sign}-${i}`, 'visibility', len > 0.5 ? 'visible' : 'hidden');
      });
    }
  }
  const zz = o.fxSleep;
  write('sleep', 'opacity', r2(zz > 0 ? Math.sin(Math.PI * clamp(zz, 0, 1)) : 0));
  if (zz > 0) write('sleep', 'transform', `translate(0 ${r2(-8 * zz)})`);
  const drop = o.fxSweat;
  write('sweat', 'opacity', r2(drop > 0 ? Math.sin(Math.PI * clamp(drop, 0, 1)) : 0));
  if (drop > 0) write('sweat', 'transform', `translate(22 ${r2(26 + 9 * drop)})`);
  const h = o.fxHeart;
  write('heart', 'opacity', r2(h > 0 ? (h < 0.15 ? h / 0.15 : 1 - (h - 0.15) / 0.85) : 0));
  if (h > 0) write('heart', 'transform', `translate(24 ${r2(30 - 22 * h)}) scale(${r2(1.6 + 0.6 * h)})`);
  const b = o.fxSparkle;
  write('sparkle', 'opacity', r2(b > 0 ? 1 - b : 0));
  if (b > 0) {
    for (let i = 0; i < fx.sparkle.count; i++) {
      const a = (i / fx.sparkle.count) * Math.PI * 2;
      const rr = 30 + 30 * b;
      write(`sparkle-${i}`, 'transform', `translate(${r2(50 + Math.cos(a) * rr)} ${r2(55 + Math.sin(a) * rr)})`);
    }
  }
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

function MarkView({ mark, part, first }: { mark: Mark; part?: string; first?: FirstPaint }): ReactElement {
  const p = part ? { 'data-part': part, ...first?.get(part) } : {};
  switch (mark.kind) {
    case 'circle':
      return <circle cx={mark.cx} cy={mark.cy} r={mark.r} fill={colors[mark.fill]} {...p} />;
    case 'fill':
      return <path d={mark.d} fill={colors[mark.fill]} {...p} />;
    case 'stroke':
      return <path d={mark.d} fill="none" stroke={colors[mark.color]} strokeWidth={mark.width} strokeLinecap="round" strokeLinejoin="round" {...p} />;
    case 'ring':
      return <circle cx={mark.cx} cy={mark.cy} r={mark.r} fill="none" stroke={ink} strokeWidth={mark.width} {...p} />;
    case 'line':
      return <path d={linePath(mark, mark.length)} fill="none" stroke={colors[mark.color]} strokeWidth={mark.width} strokeLinecap="round" strokeLinejoin="round" {...p} />;
  }
}

/**
 * The avatar's vector skeleton, drawn with the first paint's attributes. React sets those once; the
 * painter owns them after that, so the first paint is computed once per mount and never changes.
 * `small` draws the small sign marks; a change of it needs a new skeleton and painter.
 */
export function FoldieSkeleton({ look, small, outline: separation, first }: { look: FoldieLook; small: boolean; outline?: string | undefined; first: FirstPaint }): ReactElement {
  const at = (part: string) => ({ 'data-part': part, ...first.get(part) });
  const eye = geometry.eyes[look.eyes];
  const outline = geometry.outlines[look.shape];
  const { mouthDot, mouthOpen, blush } = geometry;
  const eyeGroup = (j: 0 | 1) => (
    <g {...at(`eye${j}`)} key={j}>
      <g {...at(`pupil${j}`)}>
        <MarkView mark={eye.pupil} />
        <g {...at(`highlight${j}`)}>
          <MarkView mark={eye.highlight} />
        </g>
      </g>
      <path fill="none" stroke={ink} strokeLinecap="round" strokeLinejoin="round" {...at(`drawnEye${j}`)} />
    </g>
  );
  return (
    <>
      <g {...at('body')}>
        {separation ? <path d={outline} fill="none" stroke={separation} strokeWidth={geometry.separation} strokeLinejoin="round" /> : null}
        <path d={outline} {...at('skin')} />
        <g {...at('face')}>
          {eyeGroup(0)}
          {eyeGroup(1)}
          <path fill="none" stroke={ink} strokeLinecap="round" strokeLinejoin="round" {...at('mouth')} />
          <circle cx={mouthDot.cx} cy={mouthDot.cy} r={mouthDot.r} fill={ink} {...at('mouthDot')} />
          <ellipse cy={mouthOpen.cy} fill={ink} {...at('mouthOpen')} />
          {geometry.cheeks[look.cheek].map((mark, i) => (
            <MarkView mark={mark} key={i} />
          ))}
          <ellipse cx={blush.cx} cy={blush.cy} rx={blush.rx} ry={blush.ry} fill={colors.blush} {...at('blush')} />
        </g>
        <path {...at('fold')} />
        <g {...at('sign')}>
          {signNames.map(name => (
            <g key={name} {...at(`sign-${name}`)}>
              {signMarks(name, small).map((mark, i) => (
                <MarkView key={i} mark={mark} first={first} {...(signs[name].sequence ? { part: `sign-${name}-${i}` } : {})} />
              ))}
            </g>
          ))}
        </g>
      </g>
      <g {...at('sleep')}>
        {fx.sleep.map((mark, i) => (
          <MarkView mark={mark} key={i} />
        ))}
      </g>
      <path d={fx.sweat.d} fill={colors[fx.sweat.fill]} stroke={colors[fx.sweat.stroke]} strokeWidth={fx.sweat.width} {...at('sweat')} />
      <path d={fx.heart.d} fill={colors[fx.heart.fill]} {...at('heart')} />
      <g {...at('sparkle')}>
        {Array.from({ length: fx.sparkle.count }, (_, i) => (
          <circle key={i} r={fx.sparkle.r} fill={colors[fx.sparkle.fills[i % fx.sparkle.fills.length]!]} stroke={colors[fx.sparkle.stroke]} strokeWidth={fx.sparkle.width} {...at(`sparkle-${i}`)} />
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
