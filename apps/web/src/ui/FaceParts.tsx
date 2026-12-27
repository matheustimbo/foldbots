// The parts of a bot's face, and the face they make. The options and their names are the package's own.
import type { Look } from "@foldbots/client-contract";
import { Foldie, FoldieStill, ptBR as words, type FoldieHandle } from "@foldbots/foldies";
import { cheeks, eyeStyles, mouths, paints, shapes, temperaments, type Paint } from "@foldbots/foldies/description";
import { useEffect, useId, useLayoutEffect, useRef, type CSSProperties, type ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { colorOf, lookOf } from "./face.ts";
import { Icon } from "./Icon.tsx";
import { buzz, morphFacePath, sampleFacePath } from "./motion.ts";

export type FacePart = "shape" | "eyes" | "mouth" | "cheek";
export type FaceTab = "shape" | "paint" | "eyes" | "mouth" | "cheek" | "temperament";
export const FACE_PARTS: readonly FacePart[] = ["shape", "eyes", "mouth", "cheek"];
export const FACE_TABS: readonly FaceTab[] = ["shape", "paint", "eyes", "mouth", "cheek", "temperament"];
const options: Record<FacePart, readonly string[]> = { shape: shapes, eyes: eyeStyles, mouth: mouths, cheek: cheeks };

export const partTitle = (part: FaceTab): string => words.partTitles[part];
export const tabTitle = (tab: FaceTab): string => t.face.tabs[FACE_TABS.indexOf(tab)] ?? partTitle(tab);
const nameOf = (part: FacePart, value: string): string => (words.parts[part] as Readonly<Record<string, string>>)[value] ?? "";

/** "Menta, curioso". */
export const lookInWords = (look: Look): string => t.face.both(words.parts.paint[lookOf(look).paint], words.temperaments[lookOf(look).temperament].name);

/** The bot over what is said of it, drawn as it will be. Morphs shape/color smoothly via Motion+ when changed. */
export function BotOnTop({
  look,
  size,
  thinking = false,
  paused = false,
  typing = false,
  drawn = 0,
  name,
  children,
}: {
  look: Look;
  size: number;
  thinking?: boolean;
  paused?: boolean;
  typing?: boolean;
  drawn?: number;
  name: ReactNode;
  children?: ReactNode;
}) {
  const face = useRef<FoldieHandle>(null);
  const stageRef = useRef<HTMLSpanElement>(null);
  const shown = useRef(look);
  const sampleRef = useRef<ReturnType<typeof sampleFacePath>>(null);
  const cancelMorph = useRef<() => void>(() => {});

  // Keep the latest resting sample captured right after render.
  useLayoutEffect(() => {
    const prev = shown.current;
    if (prev === look) {
      sampleRef.current = sampleFacePath(stageRef.current);
      return;
    }
    const prevLook = lookOf(prev);
    const nextLook = lookOf(look);
    shown.current = look;
    if (prevLook.shape !== nextLook.shape || prevLook.paint !== nextLook.paint) {
      cancelMorph.current();
      const from = sampleRef.current;
      cancelMorph.current = morphFacePath(stageRef.current, from);
      sampleRef.current = sampleFacePath(stageRef.current);
    } else {
      face.current?.react("tap");
      buzz();
      sampleRef.current = sampleFacePath(stageRef.current);
    }
  }, [look]);

  useEffect(() => () => cancelMorph.current(), []);

  return (
    <div className="bot-on-top">
      <span ref={stageRef} key={drawn} className={drawn > 0 ? "bot-stage drawn" : "bot-stage"}>
        <Foldie
          ref={face}
          className="avatar"
          style={{ "--avatar-size": `${size}px` } as CSSProperties}
          look={lookOf(look)}
          state={thinking ? "thinking" : paused ? "paused" : "idle"}
          name=""
          size={size}
          modifiers={typing ? TYPING : NOTHING}
          decorative
          gestures="tap"
        />
      </span>
      {name}
      {children}
    </div>
  );
}
const TYPING = ["typing"] as const;
const NOTHING = [] as const;

/** The mark of the one that is chosen. */
const Tick = () => (
  <span className="face-tick">
    <Icon name="check" size={12} stroke={3.4} />
  </span>
);

export function FaceGrid({ part, look, onLook }: { part: FacePart; look: Look; onLook: (look: Look) => void }) {
  const id = useId();
  const drawn = lookOf(look);
  return (
    <div className="face-grid" data-part={part} role="radiogroup" aria-label={partTitle(part)}>
      {options[part].map((value) => (
        <label key={value} className="face-option">
          <input type="radio" name={id} value={value} checked={drawn[part] === value} aria-label={nameOf(part, value)} onChange={() => onLook({ ...look, [part]: value })} />
          <FoldieStill className="avatar" style={{ "--avatar-size": "52px" } as CSSProperties} look={{ ...drawn, [part]: value }} state="idle" name="" size={52} decorative />
          <Tick />
        </label>
      ))}
    </div>
  );
}

export function PaintGrid({ look, onLook }: { look: Look; onLook: (look: Look) => void }) {
  const id = useId();
  return (
    <div className="paint-grid" role="radiogroup" aria-label={partTitle("paint")}>
      {paints.map((paint: Paint) => (
        <label key={paint} className="face-option paint-option">
          <input type="radio" name={id} value={paint} checked={colorOf(look) === paint} aria-label={words.parts.paint[paint]} onChange={() => onLook({ ...look, color: paint })} />
          <span className="paint" style={{ "--paint": `var(--fb-bot-${paint})` } as CSSProperties}>
            <Icon name="check" size={17} stroke={3} />
          </span>
        </label>
      ))}
    </div>
  );
}

export function TemperGrid({ look, onLook }: { look: Look; onLook: (look: Look) => void }) {
  const id = useId();
  const drawn = lookOf(look);
  return (
    <div className="temper-grid" role="radiogroup" aria-label={partTitle("temperament")}>
      {temperaments.map((temperament) => (
        <label key={temperament} className="face-option temper">
          <input
            type="radio"
            name={id}
            value={temperament}
            checked={drawn.temperament === temperament}
            aria-label={`${words.temperaments[temperament].name}: ${t.face.tempers[temperament]}`}
            onChange={() => onLook({ ...look, temperament })}
          />
          <FoldieStill className="avatar" style={{ "--avatar-size": "44px" } as CSSProperties} look={{ ...drawn, temperament }} state="idle" name="" size={44} decorative />
          <span>
            <b className="fb-text-strong">{words.temperaments[temperament].name}</b>
            <span className="fb-text-situation">{t.face.tempers[temperament]}</span>
          </span>
        </label>
      ))}
    </div>
  );
}
