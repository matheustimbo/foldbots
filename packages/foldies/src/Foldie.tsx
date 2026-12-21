import {
  createContext,
  useContext,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
  type Ref,
} from 'react';
import { FoldieEngine, stillFrame, type Target } from './engine.ts';
import { smallSigns } from './geometry.ts';
import { lookToJson, type FoldieLook } from './look.ts';
import { motion } from './motion/table.ts';
import type { FoldieState, Modifier, Reaction } from './motion/types.ts';
import { createPainter, firstPaint, FoldieSkeleton, type Painter } from './paint.tsx';
import { defaultScheduler, systemReducedMotion, type Animated, type Point, type Scheduler } from './scheduler.ts';
import { boundedName } from './names.ts';
import { stateOrFallback } from './state.ts';
import { ptBR, type FoldieStrings } from './strings.pt-BR.ts';

export interface FoldieHandle {
  /** Plays a reaction. Returns false while it cools down. */
  react(reaction: Reaction, options?: { readonly force?: boolean }): boolean;
  /** Looks at a point in client coordinates for a while: the caret, a clip button, a mention. */
  lookAt(point: () => Point | null, ms: number): void;
  /** Lag and stretch while the page scrolls: amount 0 to 1, direction of the scroll. */
  scroll(amount: number, direction: number): void;
}

export interface FoldieProps {
  readonly look: FoldieLook;
  /** An unknown state, such as one a newer server sends, draws as fallbackState. */
  readonly state: FoldieState;
  /** The bot's name, read by assistive technology with its state. Empty reads as strings.unnamed; past nameLimit it is cut. */
  readonly name: string;
  /** Edge of the square, in px. */
  readonly size: number;
  /** Conditions held by the caller while they last: typing, drowsy, asleep, forgotten and the like. */
  readonly modifiers?: readonly Modifier[];
  /** Hides the avatar from assistive technology when the name is already next to it. */
  readonly decorative?: boolean;
  /** Overrides the system's reduced-motion setting. */
  readonly reducedMotion?: boolean;
  /** pointer: follows the mouse or finger nearby. hover: only while hovered (a list row). none: never. */
  readonly attention?: 'pointer' | 'hover' | 'none';
  /** A list row under the pointer: the caller owns the row's hover. */
  readonly hovered?: boolean;
  /** full: tap, long press, petting and drag. tap: taps only, so the page still scrolls. none. */
  readonly gestures?: 'full' | 'tap' | 'none';
  readonly strings?: Pick<FoldieStrings, 'states' | 'label' | 'unnamed'>;
  /** A separation outline around the body in this colour, for faces that overlap. */
  readonly outline?: string | undefined;
  readonly className?: string;
  readonly style?: CSSProperties;
  readonly ref?: Ref<FoldieHandle>;
}

/** The loop that moves the avatars below it. Defaults to the page's own; tests and captures pass theirs. */
export const FoldieSchedulerContext = createContext<Scheduler | null>(null);

/** Pointer attention follows a pointer up to this far from the avatar's centre. */
const attentionRange = 700;

let instances = 0;
function seeded(seed: number): () => number {
  let a = seed | 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const hash = (s: string): number => [...s].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 16777619), 2166136261);

const elastic = (px: number, size: number): number => {
  const units = (Math.abs(px) / size) * 100;
  return Math.sign(px) * 34 * (1 - Math.exp(-units / 34));
};

interface Press {
  readonly id: number;
  readonly x0: number;
  readonly y0: number;
  moved: boolean;
  long: boolean;
  side: number;
  peak: number;
  stroked: boolean;
  timer: ReturnType<typeof setTimeout> | undefined;
}

export function Foldie(props: FoldieProps): ReactElement {
  const { look, name, size, decorative = false, ref } = props;
  const state = stateOrFallback(props.state);
  const strings = props.strings ?? ptBR;
  const attention = props.attention ?? (size > 64 ? 'pointer' : 'hover');
  const gestures = props.gestures ?? (size > 64 ? 'full' : 'tap');
  const scheduler = useContext(FoldieSchedulerContext) ?? defaultScheduler();
  const { now, pointer } = scheduler;
  const systemReduced = useSyncExternalStore(systemReducedMotion.subscribe, systemReducedMotion.get, () => false);
  const reduced = props.reducedMotion ?? systemReduced;

  const svgRef = useRef<SVGSVGElement>(null);
  const engineRef = useRef<FoldieEngine | null>(null);
  const engine = (engineRef.current ??= new FoldieEngine({
    state,
    temperament: look.temperament,
    size,
    now: now(),
    random: seeded(hash(name) + instances++),
  }));
  const live = useRef({ reduced, attention, hovered: props.hovered ?? false, selfHover: false, near: false });
  live.current.reduced = reduced;
  live.current.attention = attention;
  const lookAtRef = useRef<{ until: number; point: () => Point | null } | null>(null);
  const painterRef = useRef<Painter | null>(null);
  const small = smallSigns(size);
  // The svg remounts when the look or the sign marks' size class changes; the painter binds to it.
  const skeletonKey = `${lookToJson(look)}${small ? ':small' : ''}`;
  // Computed once per mount of the svg, so React never rewrites what the painter owns.
  const first = useMemo(() => firstPaint(stillFrame(state, look.temperament, size), look, small), [skeletonKey]);
  const targetRef = useRef<Target | null>(null);

  const animated = useMemo<Animated>(
    () => ({
      pointerReach() {
        const l = live.current;
        if (l.reduced) return 0;
        if (l.attention === 'pointer') return attentionRange;
        return l.attention === 'hover' && (l.hovered || l.selfHover) ? Infinity : 0;
      },
      measure(time, boxOf) {
        const l = live.current;
        targetRef.current = null;
        if (l.reduced) return;
        const look = lookAtRef.current;
        let point: Point | null = null;
        if (look && look.until > time) point = look.point();
        else if (l.attention === 'hover') {
          if (l.hovered || l.selfHover) point = pointer.finger ?? pointer.mouse;
        } else if (l.attention === 'pointer') {
          const p = pointer.finger ?? (pointer.mouse && time - pointer.mouseAt < 4000 ? pointer.mouse : null);
          if (p) {
            const box = boxOf();
            const d = Math.hypot(p.x - box.x, p.y - box.y);
            const near = d < box.size * 0.9;
            if (near && !l.near) engine.react('arrive', time, false);
            l.near = near;
            if (d < attentionRange) point = p;
          } else l.near = false;
        }
        if (point) {
          const box = boxOf();
          targetRef.current = { dx: point.x - box.x, dy: point.y - box.y };
        }
      },
      step(time, dt) {
        const input = { reduced: live.current.reduced, target: targetRef.current };
        const frame = engine.tick(time, dt, input);
        painterRef.current?.(frame);
        return engine.resting(input);
      },
    }),
    [engine, pointer],
  );
  const wake = (): void => scheduler.wake(animated);

  useLayoutEffect(() => {
    const el = svgRef.current;
    if (!el) return;
    try {
      painterRef.current = createPainter(el, look, small);
      painterRef.current(engine.tick(now(), 0.016, { reduced: live.current.reduced, target: null }));
    } catch (error) {
      painterRef.current = null;
      scheduler.report(error);
    }
    scheduler.wake(animated);
  }, [scheduler, engine, animated, skeletonKey]);

  useEffect(() => {
    const el = svgRef.current;
    if (!el) return;
    return scheduler.register(animated, el);
  }, [scheduler, animated, skeletonKey]);

  useEffect(() => {
    engine.setState(state, now(), reduced);
    wake();
  }, [engine, animated, state, reduced]);

  useEffect(() => {
    engine.setTemperament(look.temperament);
    engine.setSize(size);
  }, [engine, look.temperament, size]);

  const held = props.modifiers ?? [];
  const heldKey = [...held].sort().join(',');
  const prevHeld = useRef<readonly Modifier[]>([]);
  useEffect(() => {
    const next = heldKey ? (heldKey.split(',') as Modifier[]) : [];
    const t = now();
    for (const m of prevHeld.current) if (!next.includes(m)) engine.hold(m, false, t, reduced);
    for (const m of next) engine.hold(m, true, t, reduced);
    prevHeld.current = next;
    wake();
  }, [engine, animated, heldKey, state, reduced]);

  useEffect(() => {
    const was = live.current.hovered;
    live.current.hovered = props.hovered ?? false;
    if (props.hovered && !was && !reduced) engine.react('arrive', now(), false);
    wake();
  }, [engine, animated, props.hovered, reduced]);

  useImperativeHandle(
    ref,
    () => ({
      react(reaction, options) {
        const fired = engine.react(reaction, now(), live.current.reduced, options ?? {});
        wake();
        return fired;
      },
      lookAt(point, ms) {
        lookAtRef.current = { until: now() + ms, point };
        wake();
      },
      scroll(amount, direction) {
        engine.setScroll(amount, direction);
        wake();
      },
    }),
    [engine, animated],
  );

  const press = useRef<Press | null>(null);
  useEffect(
    () => () => {
      clearTimeout(press.current?.timer);
      press.current = null;
    },
    [],
  );
  const onPointerDown = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (gestures === 'none' || press.current || e.button !== 0) return;
    if (gestures === 'tap') {
      engine.react('arrive', now(), reduced);
      engine.tap(now(), reduced);
      wake();
      return;
    }
    e.currentTarget.setPointerCapture?.(e.pointerId);
    const p: Press = { id: e.pointerId, x0: e.clientX, y0: e.clientY, moved: false, long: false, side: 0, peak: 0, stroked: false, timer: undefined };
    p.timer = setTimeout(() => {
      if (press.current === p && !p.moved) {
        p.long = true;
        engine.hold('petting', true, now(), live.current.reduced);
        wake();
      }
    }, motion.guided.longPressMs);
    press.current = p;
  };
  const onPointerMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    const p = press.current;
    if (!p || p.id !== e.pointerId) return;
    const dx = e.clientX - p.x0;
    const dy = e.clientY - p.y0;
    if (p.long) {
      engine.setFingerLean(dx / 60);
      const distance = motion.reactions.stroke.distance ?? 26;
      if (!p.side && Math.abs(dx) >= distance) p.side = Math.sign(dx);
      const travel = dx * p.side;
      p.peak = Math.max(p.peak, travel);
      if (!p.stroked && p.side && p.peak - travel >= distance) {
        p.stroked = true;
        engine.react('stroke', now(), live.current.reduced);
      }
      wake();
      return;
    }
    if (!p.moved && Math.hypot(dx, dy) > motion.guided.dragThresholdPx) {
      p.moved = true;
      engine.hold('dragged', true, now(), live.current.reduced);
    }
    if (p.moved) {
      engine.setDrag({ dx: elastic(dx, size), dy: elastic(dy, size) });
      wake();
    }
  };
  const endPress = (e: ReactPointerEvent<SVGSVGElement>) => {
    const p = press.current;
    if (!p || p.id !== e.pointerId) return;
    press.current = null;
    clearTimeout(p.timer);
    const t = now();
    const r = live.current.reduced;
    if (p.long) {
      engine.hold('petting', false, t, r);
      engine.setFingerLean(0);
      engine.react('shakeOff', t, r);
    } else if (p.moved) {
      engine.setDrag(null);
      engine.hold('dragged', false, t, r);
      engine.react('released', t, r);
    } else if (e.type === 'pointerup') engine.tap(t, r);
    wake();
  };

  const label = strings.label(boundedName(name, strings.unnamed), strings.states[state].name);
  return (
    <svg
      ref={svgRef}
      key={skeletonKey}
      className={props.className}
      style={{ display: 'block', overflow: 'visible', touchAction: gestures === 'full' ? 'none' : undefined, userSelect: 'none', ...props.style }}
      width={size}
      height={size}
      viewBox="0 0 100 100"
      overflow="visible"
      role={decorative ? undefined : 'img'}
      aria-label={decorative ? undefined : label}
      aria-hidden={decorative ? true : undefined}
      data-state={state}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endPress}
      onPointerCancel={endPress}
      onPointerEnter={() => {
        live.current.selfHover = true;
        if (attention === 'hover' && props.hovered === undefined && !reduced) engine.react('arrive', now(), false);
        wake();
      }}
      onPointerLeave={() => {
        live.current.selfHover = false;
        wake();
      }}
      onContextMenu={e => {
        if (gestures === 'full') e.preventDefault();
      }}
    >
      <FoldieSkeleton look={look} small={small} outline={props.outline} first={first} />
    </svg>
  );
}
