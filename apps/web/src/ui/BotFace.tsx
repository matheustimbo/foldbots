// The face of a bot that is made or changed, part by part across 6 tabs. Changes stay local until "Pronto" commits
// them; Back or Escape cancels uncommitted edits.
import { useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import type { Look } from "@foldbots/client-contract";
import { drawnLook, sameLook, tidy } from "../core/bots.ts";
import { t } from "../i18n/index.ts";
import { colorOf } from "./face.ts";
import { BotOnTop, FACE_TABS, FaceGrid, PaintGrid, TemperGrid, tabTitle, type FaceTab } from "./FaceParts.tsx";
import { Icon } from "./Icon.tsx";
import { useTyped } from "./memory.ts";
import { TAB_CURVE, motion } from "./motion.ts";
import { Page } from "./Page.tsx";
import { Said, displayName } from "./text.tsx";

export interface BotFaceProps {
  bot: { readonly look: Look; readonly name: string; readonly job: string };
  /** It is paused, and looks it. */
  paused?: boolean;
  onLook: (look: Look) => void;
  onBack: () => void;
  notice: ReactNode;
}

export function BotFace({ bot: { look, name, job }, paused = false, onLook, onBack, notice }: BotFaceProps) {
  const [picked, setPicked] = useState<Look>(look);
  useTyped("bot face", sameLook(picked, look) ? "" : null);
  const [tab, setTab] = useState<FaceTab>("shape");
  const [drawn, setDrawn] = useState(0);
  const tabsRef = useRef<HTMLDivElement>(null);
  const runnerRef = useRef<HTMLSpanElement>(null);
  const prevRunner = useRef<{ x: number; w: number } | null>(null);

  useLayoutEffect(() => {
    const bar = tabsRef.current;
    const runner = runnerRef.current;
    const active = bar?.querySelector<HTMLElement>(`[data-part="${tab}"]`);
    if (bar === null || runner === null || active === null || active === undefined) return;
    const barRect = bar.getBoundingClientRect();
    const rect = active.getBoundingClientRect();
    if (rect.width <= 0) return;
    const next = { x: rect.left - barRect.left, w: rect.width };
    runner.style.left = `${next.x}px`;
    runner.style.width = `${next.w}px`;
    if (prevRunner.current !== null) {
      const dx = prevRunner.current.x - next.x;
      const sx = prevRunner.current.w / next.w;
      const dir = Math.sign(dx);
      motion(
        runner,
        [
          { transform: `translateX(${dx}px) scaleX(${sx})` },
          { offset: 0.48, transform: `translateX(${dx * 0.23 - 6}px) scaleX(1.25)` },
          { offset: 0.78, transform: `translateX(${-dir * 2}px) scaleX(0.97)` },
          { transform: "none" },
        ],
        330,
        0,
        TAB_CURVE,
      );
    }
    prevRunner.current = next;
  }, [tab]);

  const draw = () => {
    setPicked((current) => drawnLook(current, Math.random));
    setDrawn((n) => n + 1);
  };

  const commit = () => {
    onLook(picked);
    onBack();
  };

  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (by === undefined) return;
    e.preventDefault();
    const next = FACE_TABS[(FACE_TABS.indexOf(tab) + by + FACE_TABS.length) % FACE_TABS.length] ?? "shape";
    setTab(next);
    e.currentTarget.querySelector<HTMLElement>(`[data-part="${next}"]`)?.focus();
  };

  const words = t.newBot;
  const [called, does] = [displayName(tidy(name)), displayName(tidy(job))];
  const tint = `var(--fb-bot-${colorOf(picked)})`;

  return (
    <Page
      title={t.face.title}
      back={words.back}
      onBack={onBack}
      notice={notice}
      tint={tint}
      className="make-page face-stays face-page"
      foot={
        <button type="button" className="main-button cta fb-text-strong" onClick={commit}>
          {t.face.done}
        </button>
      }
    >
      <div className="make-columns face-layout">
        <BotOnTop
          look={picked}
          size={94}
          paused={paused}
          drawn={drawn}
          name={
            does + called !== "" ? (
              <p className="bot-called fb-text-title wraps">
                {does !== "" && <Said>{does}</Said>} {called !== "" && <Said className={does === "" ? undefined : "beside fb-text-hint"}>{called}</Said>}
              </p>
            ) : null
          }
        >
          <div className="small-buttons">
            <button type="button" className="pill fb-text-strong" onClick={draw}>
              <Icon name="die" size={18} />
              {words.look.draw}
            </button>
          </div>
        </BotOnTop>
        <div className="make-fields face-parts">
          <div ref={tabsRef} className="tabs segments" role="tablist" aria-label={t.face.parts} onKeyDown={onKeyDown}>
            {FACE_TABS.map((each) => (
              <button
                key={each}
                type="button"
                role="tab"
                id={`tab-${each}`}
                data-part={each}
                className="fb-text-hint-strong"
                aria-controls="face-part"
                aria-selected={each === tab}
                tabIndex={each === tab ? 0 : -1}
                onClick={() => setTab(each)}
              >
                {tabTitle(each)}
              </button>
            ))}
            <span ref={runnerRef} className="runner" aria-hidden="true" />
          </div>
          <div id="face-part" role="tabpanel" aria-labelledby={`tab-${tab}`}>
            {tab === "paint" ? (
              <PaintGrid look={picked} onLook={setPicked} />
            ) : tab === "temperament" ? (
              <TemperGrid look={picked} onLook={setPicked} />
            ) : (
              <FaceGrid part={tab} look={picked} onLook={setPicked} />
            )}
          </div>
        </div>
      </div>
    </Page>
  );
}
