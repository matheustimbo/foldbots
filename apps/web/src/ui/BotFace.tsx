// The face of a bot that is made or changed, part by part. What the owner chooses is there at once.
import { useState, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";
import type { Look } from "@foldbots/client-contract";
import { tidy } from "../core/bots.ts";
import { t } from "../i18n/index.ts";
import { BotOnTop, FACE_PARTS, FaceGrid, PaintGrid, TemperGrid, partTitle, type FacePart } from "./FaceParts.tsx";
import { Icon } from "./Icon.tsx";
import { Page } from "./Page.tsx";
import { Said, displayName } from "./text.tsx";

/** From this width on every part is in sight, with no tabs. */
const ALL = "(min-width: 1280px)";
const subscribe = (notify: () => void) => {
  const media = window.matchMedia(ALL);
  media.addEventListener("change", notify);
  return () => media.removeEventListener("change", notify);
};

export interface BotFaceProps {
  bot: { readonly look: Look; readonly name: string; readonly job: string };
  /** It is paused, and looks it. */
  paused?: boolean;
  side: boolean;
  onLook: (look: Look) => void;
  /** Another face, at random. */
  onDraw: () => void;
  onBack: () => void;
  notice: ReactNode;
}

export function BotFace({ bot: { look, name, job }, paused = false, side, onLook, onDraw, onBack, notice }: BotFaceProps) {
  const [part, setPart] = useState<FacePart>("shape");
  const [drawn, setDrawn] = useState(0);
  const all = useSyncExternalStore(subscribe, () => window.matchMedia(ALL).matches);
  const draw = () => {
    onDraw();
    setDrawn(drawn + 1);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (by === undefined) return;
    e.preventDefault();
    const next = FACE_PARTS[(FACE_PARTS.indexOf(part) + by + FACE_PARTS.length) % FACE_PARTS.length] ?? "shape";
    setPart(next);
    e.currentTarget.querySelector<HTMLElement>(`[data-part="${next}"]`)?.focus();
  };
  const words = t.newBot;
  const done = (
    <button type="button" className="main-button fb-text-strong" onClick={onBack}>
      {t.face.done}
    </button>
  );
  const [called, does] = [displayName(tidy(name)), displayName(tidy(job))];
  return (
    <Page
      title={t.face.title}
      back={words.back}
      onBack={onBack}
      notice={notice}
      className="make-page face-stays"
      aside={
        side ? (
          <>
            <button type="button" className="main-button main-button-faint fb-text-strong" onClick={draw}>
              <Icon name="die" size={18} />
              {words.look.draw}
            </button>
            {done}
          </>
        ) : (
          <button type="button" className="icon-button" aria-label={words.look.draw} onClick={draw}>
            <Icon name="die" size={22} />
          </button>
        )
      }
      foot={!side && done}
    >
      <div className="make-columns">
        <BotOnTop
          look={look}
          size={96}
          paused={paused}
          drawn={drawn}
          name={
            <p className="bot-called fb-text-title wraps">
              {does !== "" && <Said>{does}</Said>} {called !== "" && <Said className={does === "" ? undefined : "beside fb-text-hint"}>{called}</Said>}
              {does + called === "" && "\u00a0"}
            </p>
          }
        />
        <div className="make-fields face-parts">
          {all ? (
            FACE_PARTS.map((each) => (
              <section key={each}>
                <h2 className="fb-text-group">{partTitle(each)}</h2>
                <FaceGrid part={each} look={look} onLook={onLook} />
              </section>
            ))
          ) : (
            <>
              <div className="tabs" role="tablist" aria-label={t.face.parts} onKeyDown={onKeyDown}>
                {FACE_PARTS.map((each) => (
                  <button key={each} type="button" role="tab" id={`tab-${each}`} data-part={each} className="fb-text-hint-strong" aria-controls="face-part" aria-selected={each === part} tabIndex={each === part ? 0 : -1} onClick={() => setPart(each)}>
                    {partTitle(each)}
                  </button>
                ))}
              </div>
              <div id="face-part" role="tabpanel" aria-labelledby={`tab-${part}`}>
                <FaceGrid part={part} look={look} onLook={onLook} />
              </div>
            </>
          )}
          <section>
            <h2 className="fb-text-group">{partTitle("paint")}</h2>
            <PaintGrid look={look} onLook={onLook} />
          </section>
          <section>
            <h2 className="fb-text-group">{partTitle("temperament")}</h2>
            <TemperGrid look={look} onLook={onLook} />
          </section>
        </div>
      </div>
    </Page>
  );
}
