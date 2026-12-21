import type { ReactElement } from 'react';
import type { Frame } from './engine.ts';
import { colors, foldPath, geometry, mixHex, mouthLine, round2 as r2, type Mark } from './geometry.ts';
import type { FoldieLook } from './look.ts';
import type { Sign } from './motion/types.ts';

const { ink } = colors;
const { signs, fx } = geometry;

const clamp = (v: number, a: number, b: number): number => (v < a ? a : v > b ? b : v);
const svgNs = 'http://www.w3.org/2000/svg';

function MarkView({ mark, part }: { mark: Mark; part?: string }): ReactElement {
  const p = part ? { 'data-part': part } : {};
  switch (mark.kind) {
    case 'circle':
      return <circle {...p} cx={mark.cx} cy={mark.cy} r={mark.r} fill={colors[mark.fill]} />;
    case 'fill':
      return <path {...p} d={mark.d} fill={colors[mark.fill]} />;
    case 'stroke':
      return <path {...p} d={mark.d} fill="none" stroke={colors[mark.color]} strokeWidth={mark.width} strokeLinecap="round" strokeLinejoin="round" />;
    case 'ring':
      return <circle {...p} cx={mark.cx} cy={mark.cy} r={mark.r} fill="none" stroke={ink} strokeWidth={mark.width} />;
  }
}

/**
 * The avatar's vector skeleton. Only attributes that never animate are set here; the painter
 * owns every animated attribute, so React and the painter never write the same one.
 */
export function FoldieSkeleton({ look, outline: separation }: { look: FoldieLook; outline?: string | undefined }): ReactElement {
  const eye = geometry.eyes[look.eyes];
  const outline = geometry.outlines[look.shape];
  const { mouthDot, mouthOpen, blush } = geometry;
  const eyeGroup = (j: 0 | 1) => (
    <g data-part={`eye${j}`} key={j}>
      <g data-part={`pupil${j}`}>
        <MarkView mark={eye.pupil} />
        <g data-part={`highlight${j}`}>
          <MarkView mark={eye.highlight} />
        </g>
      </g>
      <path data-part={`drawnEye${j}`} fill="none" stroke={ink} strokeLinecap="round" strokeLinejoin="round" />
    </g>
  );
  return (
    <>
      <g data-part="body">
        {separation ? <path d={outline} fill="none" stroke={separation} strokeWidth={geometry.separation} strokeLinejoin="round" /> : null}
        <path data-part="skin" d={outline} />
        <g data-part="face">
          {eyeGroup(0)}
          {eyeGroup(1)}
          <path data-part="mouth" fill="none" stroke={ink} strokeLinecap="round" strokeLinejoin="round" />
          <circle data-part="mouthDot" cx={mouthDot.cx} cy={mouthDot.cy} r={mouthDot.r} fill={ink} />
          <ellipse data-part="mouthOpen" cy={mouthOpen.cy} fill={ink} />
          {geometry.cheeks[look.cheek].map((mark, i) => (
            <MarkView mark={mark} key={i} />
          ))}
          <ellipse data-part="blush" cx={blush.cx} cy={blush.cy} rx={blush.rx} ry={blush.ry} fill={colors.blush} />
        </g>
        <path data-part="fold" />
        <g data-part="sign" />
      </g>
      <g data-part="sleep">
        {fx.sleep.map((mark, i) => (
          <MarkView mark={mark} key={i} />
        ))}
      </g>
      <path data-part="sweat" d={fx.sweat.d} fill={colors[fx.sweat.fill]} stroke={colors[fx.sweat.stroke]} strokeWidth={fx.sweat.width} />
      <path data-part="heart" d={fx.heart.d} fill={colors[fx.heart.fill]} />
      <g data-part="sparkle">
        {Array.from({ length: fx.sparkle.count }, (_, i) => (
          <circle key={i} r={fx.sparkle.r} fill={colors[fx.sparkle.fills[i % fx.sparkle.fills.length]!]} stroke={colors[fx.sparkle.stroke]} strokeWidth={fx.sparkle.width} />
        ))}
      </g>
    </>
  );
}

function markElement(mark: Mark): SVGElement {
  const el = document.createElementNS(svgNs, mark.kind === 'circle' || mark.kind === 'ring' ? 'circle' : 'path');
  const set = (k: string, v: string | number) => el.setAttribute(k, String(v));
  switch (mark.kind) {
    case 'circle':
      set('cx', mark.cx);
      set('cy', mark.cy);
      set('r', mark.r);
      set('fill', colors[mark.fill]);
      break;
    case 'ring':
      set('cx', mark.cx);
      set('cy', mark.cy);
      set('r', mark.r);
      set('fill', 'none');
      set('stroke', ink);
      set('stroke-width', mark.width);
      break;
    case 'fill':
      set('d', mark.d);
      set('fill', colors[mark.fill]);
      break;
    case 'stroke':
      set('d', mark.d);
      set('fill', 'none');
      set('stroke', colors[mark.color]);
      set('stroke-width', mark.width);
      set('stroke-linecap', 'round');
      set('stroke-linejoin', 'round');
      break;
  }
  return el;
}

export type Painter = (frame: Frame) => void;

/** Binds to a rendered skeleton and writes only the attributes that changed since the last frame. */
export function createPainter(root: Element, look: FoldieLook): Painter {
  const parts = new Map<string, Element>();
  root.querySelectorAll('[data-part]').forEach(el => parts.set(el.getAttribute('data-part') ?? '', el));
  const part = (name: string): Element => {
    const el = parts.get(name);
    if (!el) throw new Error(`Foldie skeleton has no part ${name}`);
    return el;
  };
  const cache = new WeakMap<Element, Map<string, string>>();
  const set = (el: Element, attr: string, value: string | number): void => {
    let c = cache.get(el);
    if (!c) cache.set(el, (c = new Map()));
    const v = String(value);
    if (c.get(attr) !== v) {
      el.setAttribute(attr, v);
      c.set(attr, v);
    }
  };
  const body = part('body');
  const skin = part('skin');
  const face = part('face');
  const eyes = [0, 1].map(j => ({ group: part(`eye${j}`), pupil: part(`pupil${j}`), highlight: part(`highlight${j}`), drawn: part(`drawnEye${j}`) }));
  const mouth = part('mouth');
  const mouthDot = part('mouthDot');
  const mouthOpen = part('mouthOpen');
  const blush = part('blush');
  const fold = part('fold');
  const signGroup = part('sign');
  const sleep = part('sleep');
  const sweat = part('sweat');
  const heart = part('heart');
  const sparkles = [...part('sparkle').children];
  const sparkle = part('sparkle');
  const paint = geometry.paints[look.paint];
  let sign: Sign | null | undefined;
  let sequenced: SVGElement[] = [];

  return frame => {
    const o = frame.values;
    if (frame.sign !== sign) {
      sign = frame.sign;
      signGroup.replaceChildren(...(sign ? signs[sign].marks.map(markElement) : []));
      sequenced = sign && signs[sign].sequence ? [...(signGroup.children as HTMLCollectionOf<SVGElement>)] : [];
      cache.delete(signGroup);
    }
    const L = clamp((o.foldOpen + o.foldPeek) * frame.foldClose, 0, 1.3);
    set(body, 'transform', `translate(${r2(o.bodyX)} ${r2(o.bodyY)}) rotate(${r2(o.bodySpin % 360)} 50 55) rotate(${r2(o.bodyTilt)} 50 95) translate(50 95) scale(${r2(1 + o.bodyScaleX)} ${r2(1 + o.bodyScaleY)}) translate(-50 -95)`);
    set(skin, 'fill', mixHex(paint, colors.paused, clamp(o.pauseTint, 0, 1)));
    set(face, 'transform', `translate(${r2(o.faceX)} ${r2(o.faceY)})`);
    const open = Math.max(0.06, 1 + o.eyeOpen);
    const size = 1 + o.eyeSize;
    const isOpen = frame.eyes === 'open';
    for (const j of [0, 1] as const) {
      const e = eyes[j]!;
      const [x0, y0] = geometry.eyeCentres[j];
      const bx = x0 + (j ? o.rightEyeX : 0);
      const by = y0 + (j ? o.rightEyeY : 0);
      const gx = isOpen ? frame.gazeX * 3.2 : frame.gazeX * 1.2;
      const gy = isOpen ? frame.gazeY * 2.4 : frame.gazeY * 0.8;
      const spin = frame.eyes === 'spiral' ? ` rotate(${r2(o.eyeSpin * (j ? -1 : 1))})` : '';
      set(e.group, 'transform', `translate(${r2(bx + gx)} ${r2(by + gy)})${spin} scale(${r2(size)} ${r2(size * open)})`);
      set(e.pupil, 'visibility', isOpen ? 'visible' : 'hidden');
      if (!frame.small) set(e.highlight, 'transform', `translate(${r2(-frame.gazeX * 0.9)} ${r2(-frame.gazeY * 0.7)})`);
      const drawn = isOpen ? null : geometry.drawnEyes[frame.eyes][j];
      set(e.drawn, 'd', drawn ? drawn.d : '');
      if (drawn) set(e.drawn, 'stroke-width', drawn.width);
    }
    const mouthKind = frame.mouthDot ? 'dot' : look.mouth;
    const talking = o.mouthOpen > geometry.mouthOpen.threshold;
    const line = mouthLine(mouthKind, o.mouthCurve);
    set(mouth, 'd', !talking && line ? line.d : '');
    if (line) set(mouth, 'stroke-width', line.width);
    set(mouth, 'transform', `translate(${r2(o.mouthX)} 0)`);
    set(mouthDot, 'visibility', !talking && mouthKind === 'dot' ? 'visible' : 'hidden');
    set(mouthOpen, 'visibility', talking ? 'visible' : 'hidden');
    if (talking) {
      const m = geometry.mouthOpen;
      set(mouthOpen, 'ry', r2(m.ry[0] + m.ry[1] * o.mouthOpen));
      set(mouthOpen, 'rx', r2(m.rx[0] + m.rx[1] * o.mouthOpen));
      set(mouthOpen, 'cx', r2(m.cx + o.mouthX));
    }
    set(blush, 'opacity', r2(clamp(o.blush, 0, 1) * geometry.blush.opacity));
    set(fold, 'd', foldPath(L));
    set(fold, 'fill', geometry.foldColors[frame.foldColor]);
    const signOpacity = clamp((L - 0.55) / 0.35, 0, 1);
    set(signGroup, 'opacity', r2(signOpacity));
    if (sign && signOpacity > 0) {
      const [px, py] = signs[sign].pivot;
      set(signGroup, 'transform', `translate(${geometry.signOffset[0]} ${r2(geometry.signOffset[1] + o.signY)}) rotate(${r2(o.signTilt)} ${px} ${py}) translate(${px} ${py}) scale(${r2(1 + o.signScale)}) translate(${-px} ${-py})`);
      const f = o.signPhase;
      if (signs[sign].sequence === 'bubble') {
        const fade = 1 - clamp((f - 0.9) / 0.1, 0, 1);
        for (const el of sequenced) set(el, 'r', r2(7 * clamp(f / 0.12, 0, 1) * fade));
      } else if (signs[sign].sequence === 'lines') {
        sequenced.forEach((el, i) => {
          const len = (geometry.lineLengths[i] ?? 0) * clamp(f * 3 - i, 0, 1);
          set(el, 'd', `M60 ${60 + 7 * i}H${r2(60 + len)}`);
          set(el, 'visibility', len > 0.5 ? 'visible' : 'hidden');
        });
      }
    }
    const zz = o.fxSleep;
    set(sleep, 'opacity', r2(zz > 0 ? Math.sin(Math.PI * clamp(zz, 0, 1)) : 0));
    if (zz > 0) set(sleep, 'transform', `translate(0 ${r2(-8 * zz)})`);
    const drop = o.fxSweat;
    set(sweat, 'opacity', r2(drop > 0 ? Math.sin(Math.PI * clamp(drop, 0, 1)) : 0));
    if (drop > 0) set(sweat, 'transform', `translate(22 ${r2(26 + 9 * drop)})`);
    const h = o.fxHeart;
    set(heart, 'opacity', r2(h > 0 ? (h < 0.15 ? h / 0.15 : 1 - (h - 0.15) / 0.85) : 0));
    if (h > 0) set(heart, 'transform', `translate(24 ${r2(30 - 22 * h)}) scale(${r2(1.6 + 0.6 * h)})`);
    const b = o.fxSparkle;
    set(sparkle, 'opacity', r2(b > 0 ? 1 - b : 0));
    if (b > 0) {
      sparkles.forEach((el, i) => {
        const a = (i / 8) * Math.PI * 2;
        const rr = 30 + 30 * b;
        set(el, 'transform', `translate(${r2(50 + Math.cos(a) * rr)} ${r2(55 + Math.sin(a) * rr)})`);
      });
    }
  };
}
