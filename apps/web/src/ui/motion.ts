// Motion+ helpers: face carry, row expand/part, receipt fold, theme wave, shape morph, and close snapshots.
// Every effect skips or settles immediately under `prefers-reduced-motion: reduce` and cancels cleanly on
// resize, route change, or interruption.

export const SMOOTH = "cubic-bezier(0.2, 0.82, 0.26, 1)";
export const EXPAND_CURVE = "cubic-bezier(0.23, 0.77, 0.21, 1)";
export const CARRY_CURVE = "cubic-bezier(0.3, 0.08, 0.19, 1)";
export const MENU_CURVE = "cubic-bezier(0.21, 0.66, 0.22, 1)";
export const SEND_CURVE = "cubic-bezier(0.21, 0.68, 0.22, 1)";
export const WAVE_CURVE = "cubic-bezier(0.32, 0.08, 0.22, 1)";
export const TAB_CURVE = "cubic-bezier(0.3, 0.65, 0.24, 1)";

export const isReduced = (): boolean =>
  typeof window === "undefined" || window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export const canAnimate = (el: Element | null | undefined): el is HTMLElement | SVGElement =>
  !isReduced() && el != null && typeof el.animate === "function";

export function motion(
  el: Element | null | undefined,
  frames: Keyframe[],
  ms = 280,
  delay = 0,
  easing = SMOOTH,
): Animation | null {
  if (!canAnimate(el)) return null;
  const anim = el.animate(frames, { duration: ms, delay, easing, fill: "backwards" });
  anim.id = "lume-motion";
  return anim;
}

export function reveal(el: Element | null | undefined, dist = 10, delay = 0, ms = 270): Animation | null {
  return motion(el, [{ opacity: 0, transform: `translateY(${dist}px)` }, { opacity: 1, transform: "none" }], ms, delay);
}

let lastHaptic = 0;

/** Optional light haptic feedback when supported and motion is enabled. */
export function buzz(): void {
  if (isReduced() || Date.now() - lastHaptic < 80) return;
  if (typeof navigator === "undefined" || typeof navigator.vibrate !== "function") return;
  const activation = Reflect.get(navigator, "userActivation") as { readonly isActive?: boolean } | undefined;
  if (activation?.isActive === false) return;
  lastHaptic = Date.now();
  try {
    navigator.vibrate(9);
  } catch {
    // Ignore browsers that reject vibration.
  }
}

interface Flight {
  readonly clone: HTMLElement;
  readonly hidden: readonly HTMLElement[];
  readonly animation: Animation;
}

let activeFlight: Flight | null = null;
let activeEntry: Animation | null = null;
let activeReveal: Animation | null = null;

export function clearFlight(): void {
  if (activeFlight === null) return;
  const current = activeFlight;
  activeFlight = null;
  current.animation.cancel();
  current.clone.remove();
  for (const el of current.hidden) el.style.visibility = "";
}

export function currentFlightRect(): DOMRect | null {
  return activeFlight?.clone.isConnected ? activeFlight.clone.getBoundingClientRect() : null;
}

export function stopOpening(root: HTMLElement | null): void {
  if (activeEntry !== null) {
    activeEntry.cancel();
    activeEntry = null;
  }
  root?.classList.remove("opening");
}

export function stopThemeWave(): void {
  if (activeReveal !== null) {
    activeReveal.cancel();
    activeReveal = null;
  }
  document.querySelectorAll(".plus-old").forEach((el) => el.remove());
}

export function resetAllMotion(root: HTMLElement | null): void {
  clearFlight();
  stopOpening(root);
  stopThemeWave();
  if (root && typeof root.getAnimations === "function") {
    for (const effect of root.getAnimations({ subtree: true })) {
      if (effect.id === "lume-motion") effect.cancel();
    }
  }
  document.querySelectorAll(".leaving, .receipt, .plus-old").forEach((el) => el.remove());
}

/** Flies a bot face clone between two live rectangles along the Motion+ arc. */
export function carryFace(
  host: HTMLElement | null,
  from: DOMRect | null,
  toEl: HTMLElement | null,
  hidden: readonly (HTMLElement | null | undefined)[],
  duration = 380,
): void {
  clearFlight();
  if (host === null || from === null || toEl === null || isReduced() || typeof toEl.animate !== "function") return;
  const dest = toEl.getBoundingClientRect();
  if (from.width <= 0 || dest.width <= 0) return;
  const hostRect = host.getBoundingClientRect();
  const clone = document.createElement("span");
  clone.className = "traveller";
  clone.setAttribute("aria-hidden", "true");
  for (const child of toEl.childNodes) clone.append(child.cloneNode(true));
  Object.assign(clone.style, {
    width: `${dest.width}px`,
    height: `${dest.height}px`,
    left: `${dest.left - hostRect.left}px`,
    top: `${dest.top - hostRect.top}px`,
  });
  host.append(clone);
  const masked = hidden.filter((el): el is HTMLElement => el != null);
  for (const el of masked) el.style.visibility = "hidden";
  const dx = from.left + from.width / 2 - (dest.left + dest.width / 2);
  const dy = from.top + from.height / 2 - (dest.top + dest.height / 2);
  const scale = from.width / dest.width;
  const dir = dx >= 0 ? 1 : -1;
  const arc = Math.min(24, Math.hypot(dx, dy) * 0.085) * dir;
  const at = (x: number, y: number, s: number, turn: number) =>
    `translate(${x}px, ${y}px) rotate(${turn}deg) scale(${s})`;
  const animation = clone.animate(
    [
      { transform: at(dx, dy, scale, 0) },
      { offset: 0.48, transform: at(dx * 0.52 + arc, dy * 0.52 - 5, scale * 0.52 + 0.51, dir * 4) },
      { offset: 0.9, transform: at(dx * 0.05, dy * 0.05, 1.025, -dir * 1.6) },
      { transform: at(0, 0, 1, 0) },
    ],
    { duration, easing: CARRY_CURVE },
  );
  activeFlight = { clone, hidden: masked, animation };
  const finish = () => {
    if (activeFlight?.clone === clone) clearFlight();
  };
  animation.onfinish = finish;
  animation.oncancel = finish;
}

/** Expands the conversation pane from a tapped phone row or favorite bounds. */
export function expandFromRow(root: HTMLElement | null, pane: HTMLElement | null, source: DOMRect | null): void {
  stopOpening(root);
  if (root === null || pane === null || source === null || !canAnimate(pane) || source.width <= 0) return;
  const host = root.getBoundingClientRect();
  const top = Math.max(0, source.top - host.top);
  const left = Math.max(0, source.left - host.left);
  const right = Math.max(0, host.right - source.right);
  const bottom = Math.max(0, host.bottom - source.bottom);
  const clip = (k: number, r: number) =>
    `inset(${(top * k).toFixed(1)}px ${(right * k).toFixed(1)}px ${(bottom * k).toFixed(1)}px ${(left * k).toFixed(1)}px round ${r}px)`;
  root.classList.add("opening");
  const anim = motion(
    pane,
    [
      { clipPath: clip(1, 22), opacity: 0.75 },
      { offset: 0.63, clipPath: clip(0.11, 26), opacity: 1 },
      { clipPath: clip(0, 0), opacity: 1 },
    ],
    365,
    0,
    EXPAND_CURVE,
  );
  if (anim === null) {
    root.classList.remove("opening");
    return;
  }
  activeEntry = anim;
  const done = () => {
    if (activeEntry === anim) {
      root.classList.remove("opening");
      activeEntry = null;
    }
  };
  anim.onfinish = done;
  anim.oncancel = done;
}

/** Parts visible neighboring rows on phone, or gently nudges the selected face on desktop. */
export function partHomeRows(
  list: HTMLElement | null,
  source: DOMRect | null,
  beside: boolean,
  selectedFace: HTMLElement | null,
): Animation | null {
  if (isReduced()) return null;
  if (beside) {
    if (selectedFace !== null) {
      motion(
        selectedFace,
        [{ transform: "none" }, { offset: 0.48, transform: "translateY(-3px) rotate(-5deg)" }, { transform: "none" }],
        340,
      );
    }
    return null;
  }
  if (list === null || source === null) return null;
  let last: Animation | null = null;
  const originY = source.top + source.height / 2;
  for (const el of list.querySelectorAll<HTMLElement>(".row, .pins button, .group-button")) {
    const r = el.getBoundingClientRect();
    if (r.height <= 0 || r.bottom < 0 || r.top > window.innerHeight) continue;
    const delta = r.top + r.height / 2 - originY;
    const shift = Math.sign(delta || 1) * Math.max(10, 32 - Math.abs(delta) * 0.04);
    last = motion(el, [{ transform: "none", opacity: 1 }, { transform: `translateY(${shift}px) scale(0.975)`, opacity: 0 }], 255);
  }
  return last;
}

/** Clones a closing overlay (menu, drawer, profile) so it animates out cleanly while inert. */
export function closeSnapshot(host: HTMLElement | null, el: HTMLElement | null, drawer = false): void {
  if (host === null || el === null || !canAnimate(el)) return;
  const clone = el.cloneNode(true) as HTMLElement;
  clone.inert = true;
  clone.setAttribute("aria-hidden", "true");
  clone.querySelectorAll("[id]").forEach((node) => node.removeAttribute("id"));
  clone.querySelectorAll("input[name]").forEach((node) => node.removeAttribute("name"));
  clone.classList.add("leaving");
  clone.style.pointerEvents = "none";
  host.append(clone);
  const panel = clone.querySelector<HTMLElement>(".menu, .drawer");
  if (drawer) {
    motion(panel, [{ transform: "none" }, { transform: "translateX(-100%)" }], 185, 0, "ease-in");
  } else if (panel !== null) {
    motion(panel, [{ transform: "none" }, { transform: "scale(0.84, 0.8)" }], 165, 0, "ease-in");
  }
  const fade = motion(
    clone,
    [{ opacity: 1, transform: "none" }, { opacity: 0, transform: drawer ? "none" : "translateY(6px)" }],
    175,
    0,
    "ease-out",
  );
  if (fade === null) {
    clone.remove();
    return;
  }
  fade.onfinish = () => clone.remove();
  fade.oncancel = () => clone.remove();
}

/** Animates the composer height change anchored to its bottom edge. */
export function animateComposerHeight(box: HTMLElement | null, beforeHeight: number): void {
  if (box === null || !canAnimate(box) || beforeHeight <= 0) return;
  const now = box.getBoundingClientRect().height;
  if (now <= 0 || Math.abs(beforeHeight - now) < 1) return;
  const diff = beforeHeight - now;
  box.style.transformOrigin = "center bottom";
  motion(
    box,
    [
      { transform: `scaleY(${Math.max(0.7, Math.min(1.4, beforeHeight / now))})` },
      { offset: 0.75, transform: `scaleY(${diff < 0 ? 1.02 : 0.99})` },
      { transform: "none" },
    ],
    230,
  );
}

/** Animates an outgoing message emerging from the composer and earlier rows settling. */
export function animateOutgoing(
  bubble: HTMLElement | null,
  composer: HTMLElement | null,
  log: HTMLElement | null,
  previousTop: number | null,
  sendIcon: Element | null,
): void {
  if (isReduced()) return;
  if (bubble !== null && composer !== null && canAnimate(bubble)) {
    const m = bubble.getBoundingClientRect();
    const f = composer.getBoundingClientRect();
    const delta = Math.max(8, Math.min(130, f.bottom - m.bottom - 5));
    bubble.style.transformOrigin = "bottom right";
    motion(
      bubble,
      [
        { opacity: 0.15, transform: `translate(-9px, ${delta}px) scale(0.83, 0.62)` },
        { offset: 0.74, opacity: 1, transform: "translateY(-2px) scale(1.01)" },
        { opacity: 1, transform: "none" },
      ],
      330,
      0,
      SEND_CURVE,
    );
  }
  if (log !== null && previousTop !== null) {
    const prev = log.querySelector<HTMLElement>(".column > :nth-last-child(2)");
    if (prev !== null) {
      const dy = previousTop - prev.getBoundingClientRect().top;
      if (dy > 0 && dy < 180) {
        const items = [...log.querySelectorAll<HTMLElement>(".column > *")].slice(0, -1);
        for (const node of items) {
          if (node.getBoundingClientRect().bottom > 0) {
            motion(node, [{ transform: `translateY(${dy}px)` }, { transform: "none" }], 245);
          }
        }
      }
    }
  }
  if (sendIcon !== null) {
    motion(
      sendIcon,
      [
        { transform: "none", opacity: 1 },
        { offset: 0.42, transform: "translateY(-5px)", opacity: 0 },
        { offset: 0.43, transform: "translateY(5px)", opacity: 0 },
        { transform: "none", opacity: 1 },
      ],
      290,
    );
  }
  buzz();
}

/** Folds an answered request card into a translucent receipt ghost flying toward the reply bubble. */
export function foldReceipt(host: HTMLElement | null, card: HTMLElement | null, log: HTMLElement | null): void {
  if (host === null || card === null || !canAnimate(card)) return;
  const r = card.getBoundingClientRect();
  const box = host.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return;
  const ghost = document.createElement("div");
  ghost.className = "receipt";
  ghost.inert = true;
  ghost.setAttribute("aria-hidden", "true");
  Object.assign(ghost.style, {
    position: "absolute",
    zIndex: "5",
    pointerEvents: "none",
    left: `${r.left - box.left}px`,
    top: `${r.top - box.top}px`,
    width: `${r.width}px`,
    height: `${r.height}px`,
    overflow: "hidden",
    borderRadius: "17px",
    transformOrigin: "top left",
  });
  const inner = card.cloneNode(true) as HTMLElement;
  inner.style.margin = "0";
  inner.style.maxHeight = "none";
  inner.querySelectorAll("[id]").forEach((n) => n.removeAttribute("id"));
  const flap = document.createElement("div");
  flap.className = "receipt-flap";
  const tick = document.createElement("span");
  tick.className = "receipt-tick";
  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.setAttribute("width", "27");
  svg.setAttribute("height", "27");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "2.2");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  const check = document.createElementNS(svgNS, "path");
  check.setAttribute("d", "M5 12.5l4.5 4.5L19 7.5");
  svg.append(check);
  tick.append(svg);
  ghost.append(inner, flap, tick);
  host.append(ghost);

  motion(
    flap,
    [{ clipPath: "polygon(95% 0, 100% 0, 100% 15%)" }, { clipPath: "polygon(-106% 0, 100% 0, 100% 216%)" }],
    225,
    0,
    "cubic-bezier(0.39, 0.1, 0.32, 1)",
  );
  motion(inner, [{ opacity: 1 }, { opacity: 0 }], 116, 40);
  motion(tick, [{ opacity: 0, transform: "scale(0.6)" }, { opacity: 1, transform: "none" }], 100, 100);
  const fade = motion(ghost, [{ opacity: 1, offset: 0 }, { opacity: 1, offset: 0.75 }, { opacity: 0 }], 360, 0, "linear");
  requestAnimationFrame(() => {
    if (!ghost.isConnected || isReduced() || log === null) return;
    const dest = [...log.querySelectorAll<HTMLElement>(".message-owner .balloon-own")].at(-1);
    if (dest === undefined) return;
    const dr = dest.getBoundingClientRect();
    const gr = ghost.getBoundingClientRect();
    if (dr.width <= 0 || gr.width <= 0) return;
    motion(
      ghost,
      [
        { transform: "none" },
        { transform: `translate(${dr.left - gr.left}px, ${dr.top - gr.top}px) scale(${dr.width / r.width}, ${dr.height / r.height})` },
      ],
      241,
      74,
      "cubic-bezier(0.34, 0.04, 0.22, 1)",
    );
  });
  buzz();
  if (fade === null) {
    ghost.remove();
    return;
  }
  fade.onfinish = () => ghost.remove();
  fade.oncancel = () => ghost.remove();
}

const WAVE_VARS = [
  "--fb-color-list-background",
  "--fb-color-sheet",
  "--fb-color-wash",
  "--fb-color-edge",
  "--fb-color-glass",
  "--fb-color-brand",
  "--fb-color-brand-text",
  "--fb-color-text",
  "--fb-color-hint",
  "--fb-color-hint-strong",
  "--fb-color-faint",
  "--fb-color-border",
  "--fb-talk-background",
  "--fb-talk-balloon",
  "--fb-talk-border",
  "--fb-talk-support",
  "--fb-talk-strong",
  "--fb-talk-strong-text",
  "--fb-talk-answer",
  "--fb-talk-answer-text",
] as const;

/** Captures the current Appearance pane before a theme switch and reveals the new theme radially. */
export function startThemeWave(
  pageEl: HTMLElement | null,
  origin: { readonly x: number; readonly y: number } | null,
  apply: () => void,
): void {
  stopThemeWave();
  if (pageEl === null || !canAnimate(pageEl)) {
    apply();
    return;
  }
  const host = pageEl.parentElement;
  if (host === null) {
    apply();
    return;
  }
  const r = pageEl.getBoundingClientRect();
  const hr = host.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) {
    apply();
    return;
  }
  const computed = getComputedStyle(pageEl);
  const old = document.createElement("div");
  old.className = "plus-old";
  old.setAttribute("aria-hidden", "true");
  old.inert = true;
  for (const name of WAVE_VARS) {
    const val = computed.getPropertyValue(name);
    if (val !== "") old.style.setProperty(name, val);
  }
  old.style.color = computed.color;
  old.style.background = computed.backgroundColor;
  Object.assign(old.style, {
    left: `${r.left - hr.left}px`,
    top: `${r.top - hr.top}px`,
    width: `${r.width}px`,
    height: `${r.height}px`,
  });
  const copy = pageEl.cloneNode(true) as HTMLElement;
  copy.querySelectorAll("[id]").forEach((n) => n.removeAttribute("id"));
  copy.querySelectorAll("input[name]").forEach((n) => n.removeAttribute("name"));
  const oldScroll = pageEl.querySelector<HTMLElement>(".page-scroll")?.scrollTop ?? 0;
  old.append(copy);
  host.append(old);
  const copyScroll = copy.querySelector<HTMLElement>(".page-scroll");
  if (copyScroll !== null) copyScroll.scrollTop = oldScroll;

  apply();

  const x = origin !== null ? origin.x - r.left : r.width / 2;
  const y = origin !== null ? origin.y - r.top : 170;
  const radius = Math.hypot(Math.max(x, r.width - x), Math.max(y, r.height - y)) + 3;
  const anim = motion(
    pageEl,
    [{ clipPath: `circle(0px at ${x}px ${y}px)` }, { clipPath: `circle(${radius}px at ${x}px ${y}px)` }],
    450,
    0,
    WAVE_CURVE,
  );
  if (anim === null) {
    old.remove();
    return;
  }
  activeReveal = anim;
  const done = () => {
    old.remove();
    if (activeReveal === anim) activeReveal = null;
  };
  anim.onfinish = done;
  anim.oncancel = done;
}

const MORPH_SAMPLES = 80;

/** Samples 80 equally-spaced perimeter points from a Foldie body path. */
export function sampleFacePath(container: HTMLElement | null): { points: [number, number][]; fill: string } | null {
  if (container === null || isReduced()) return null;
  const path = container.querySelector<SVGPathElement>("svg path");
  if (path === null || typeof path.getTotalLength !== "function") return null;
  const len = path.getTotalLength();
  if (!Number.isFinite(len) || len <= 0) return null;
  const points: [number, number][] = [];
  for (let i = 0; i < MORPH_SAMPLES; i++) {
    const pt = path.getPointAtLength((len * i) / MORPH_SAMPLES);
    points.push([pt.x, pt.y]);
  }
  return { points, fill: path.getAttribute("fill") ?? "" };
}

function parseHex(color: string): [number, number, number] | null {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(color.trim());
  const [, r, g, b] = m ?? [];
  if (r === undefined || g === undefined || b === undefined) return null;
  return [parseInt(r, 16), parseInt(g, 16), parseInt(b, 16)];
}

function mixHex(a: string, b: string, t: number): string {
  const ca = parseHex(a);
  const cb = parseHex(b);
  if (ca === null || cb === null) return b;
  const u = Math.max(0, Math.min(1, t));
  return (
    "#" +
    ca
      .map((v, i) => Math.round(v + ((cb[i] ?? v) - v) * u).toString(16).padStart(2, "0"))
      .join("")
  );
}

/** Morphs the Foldie body outline between 80 cyclic-aligned points with damped cosine settle. Returns a cancel handle. */
export function morphFacePath(
  container: HTMLElement | null,
  from: { points: [number, number][]; fill: string } | null,
): () => void {
  if (container === null || from === null || isReduced()) return () => {};
  const path = container.querySelector<SVGPathElement>("svg path");
  if (path === null || typeof path.getTotalLength !== "function") return () => {};
  const targetSample = sampleFacePath(container);
  if (targetSample === null) return () => {};
  const exactD = path.getAttribute("d") ?? "";
  const exactFill = targetSample.fill;
  const target = targetSample.points;

  let minDist = Infinity;
  let shift = 0;
  for (let k = 0; k < MORPH_SAMPLES; k++) {
    let sum = 0;
    for (let j = 0; j < MORPH_SAMPLES; j += 4) {
      const a = from.points[(j + k) % MORPH_SAMPLES];
      const b = target[j];
      if (a === undefined || b === undefined) continue;
      sum += (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2;
    }
    if (sum < minDist) {
      minDist = sum;
      shift = k;
    }
  }

  let raf = 0;
  let stopped = false;
  const restore = () => {
    stopped = true;
    cancelAnimationFrame(raf);
    if (path.isConnected) {
      path.setAttribute("d", exactD);
      if (exactFill !== "") path.setAttribute("fill", exactFill);
    }
  };
  const start = performance.now();
  const step = (now: number) => {
    if (stopped || !path.isConnected) return;
    const t = Math.max(0, Math.min(1, (now - start) / 350));
    if (t >= 1 || isReduced()) {
      restore();
      return;
    }
    const u = 1 - Math.exp(-6.2 * t) * Math.cos(6.6 * t);
    const d =
      "M" +
      target
        .map((b, j) => {
          const a = from.points[(j + shift) % MORPH_SAMPLES] ?? b;
          return `${(a[0] + u * (b[0] - a[0])).toFixed(2)} ${(a[1] + u * (b[1] - a[1])).toFixed(2)}`;
        })
        .join("L") +
      "Z";
    path.setAttribute("d", d);
    if (from.fill !== "" && exactFill !== "") path.setAttribute("fill", mixHex(from.fill, exactFill, u));
    raf = requestAnimationFrame(step);
  };
  step(start);

  const flap = container.querySelector<SVGElement>("svg path:nth-of-type(2)");
  if (flap !== null) motion(flap, [{ opacity: 0 }, { opacity: 1 }], 150, 110);
  motion(
    container,
    [{ transform: "scale(1.01, 0.94)" }, { offset: 0.64, transform: "scale(0.995, 1.035)" }, { transform: "none" }],
    330,
  );
  buzz();
  return restore;
}
