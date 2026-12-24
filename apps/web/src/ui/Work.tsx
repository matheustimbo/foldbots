// How a bot works: its strength, how it acts and what it publishes. Each is a row that opens on its choices.
import type { Acts, Publishes, Strength } from "@foldbots/client-contract";
import { useEffect, useId, useLayoutEffect, useRef, type ReactNode } from "react";
import type { Work } from "../core/bots.ts";
import { offers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { Picks, type Pick } from "./Picks.tsx";
import { Plate } from "./Settings.tsx";

export type WorkPart = "strength" | "acts" | "publishes";

/** The values this app offers. One that a newer service sends has no words here, and shows as none chosen. */
const STRENGTHS = ["strongest", "fastest"] as const;
const ACTS = ["directly", "asksFirst"] as const;
const PUBLISHES = ["asksAlways", "asksToSend", "onItsOwn"] as const;

const isOne = <T extends string>(of: readonly T[], value: unknown): value is T => (of as readonly unknown[]).includes(value);
const chosen = <T extends string>(of: readonly T[], value: T | { readonly raw: string }): T | null => (isOne(of, value) ? value : null);

interface Told {
  readonly name: string;
  readonly says: string;
}
const nameOf = (words: Readonly<Record<string, Told>>, value: string | null): string => (value === null ? "" : (words[value]?.name ?? ""));

/** "Mais forte, age direto, pergunta só para enviar". */
export function workInShort({ strength, acts, publishes }: Work): string {
  return t.work.all(nameOf(t.work.strength.choices, chosen(STRENGTHS, strength)), nameOf(t.work.acts.choices, chosen(ACTS, acts)), nameOf(t.work.publishes.choices, chosen(PUBLISHES, publishes)));
}

/** A row that opens on what is under it. */
export function Fold({ part, icon, name, says, locked = false, open, onToggle, children }: { /** What a page looks for it by. */ part?: string; icon: IconName; name: string; says?: ReactNode; /** It opens on why it cannot change now. */ locked?: boolean; open: boolean; onToggle: () => void; /** Null: rows of its own come under it. */ children: ReactNode }) {
  const id = useId();
  const box = useRef<HTMLLIElement>(null);
  const was = useRef(open);
  useEffect(() => {
    if (open && !was.current) box.current?.scrollIntoView({ block: "nearest" });
    was.current = open;
  }, [open]);
  const row = useRef<HTMLButtonElement>(null);
  /** The focus is on something in it. One that goes away takes the focus with it, and says nothing. */
  const holds = useRef(false);
  useLayoutEffect(() => {
    if (!holds.current || document.activeElement !== document.body) return;
    holds.current = false;
    row.current?.focus({ preventScroll: true });
  });
  return (
    <li ref={box} data-fold={part}>
      <button ref={row} type="button" className="row fold" aria-expanded={open} aria-controls={open && children !== null ? id : undefined} onClick={onToggle}>
        <span className="row-face">
          <Plate icon={icon} />
        </span>
        <span className="row-text">
          <span className="fb-text-strong wraps">{name}</span>
          {says !== undefined && <span className="row-hint fb-text-hint wraps">{says}</span>}
        </span>
        {locked ? (
          <span className="fold-end setting-arrow">
            <Icon name="lock" size={17} stroke={2} />
            <Icon name="chevronRight" size={18} stroke={2.2} className="fold-arrow" />
          </span>
        ) : (
          <Icon name="chevronRight" size={18} stroke={2.2} className="setting-arrow fold-arrow" />
        )}
      </button>
      {open && children !== null && (
        <div id={id} className="fold-inside" onFocus={() => (holds.current = true)} onBlur={() => (holds.current = false)}>
          {children}
        </div>
      )}
    </li>
  );
}

const picksOf = <T extends string>(of: readonly T[], words: Readonly<Record<T, Told>>, locked: Partial<Record<T, string>> = {}): Pick<T>[] =>
  of.map((value) => ({ value, ...words[value], locked: locked[value] ?? null }));

export function WorkFolds({
  state,
  work,
  phrased,
  locks = {},
  open,
  onOpen,
  onChange,
}: {
  state: ClientState;
  work: Work;
  /** Each row says what was chosen in a sentence, and not its name with the choice under it. */
  phrased: boolean;
  /** What stands in place of the choices of a part that cannot change now. */
  locks?: Partial<Record<WorkPart, ReactNode>>;
  open: WorkPart | null;
  onOpen: (part: WorkPart | null) => void;
  onChange: (change: Partial<Work>) => void;
}) {
  const row = (part: WorkPart, icon: IconName, name: string, words: Readonly<Record<string, Told>>, phrases: Readonly<Record<string, Told>>, value: string | null, inside: ReactNode) => {
    const phrase = value === null ? undefined : phrases[value];
    return (
      <Fold
        key={part}
        icon={icon}
        name={phrased ? (phrase?.name ?? name) : name}
        says={phrased ? (phrase?.says ?? "") : nameOf(words, value)}
        locked={locks[part] !== undefined}
        open={open === part}
        onToggle={() => onOpen(open === part ? null : part)}
      >
        {locks[part] ?? inside}
      </Fold>
    );
  };
  const strength = chosen<Extract<Strength, string>>(STRENGTHS, work.strength);
  const acts = chosen<Extract<Acts, string>>(ACTS, work.acts);
  const publishes = chosen<Extract<Publishes, string>>(PUBLISHES, work.publishes);
  const words = t.work;
  return (
    <>
      {row(
        "strength",
        "strength",
        words.strength.name,
        words.strength.choices,
        words.strength.phrases,
        strength,
        <>
          <Picks label={words.strength.name} value={strength} picks={picksOf(STRENGTHS, words.strength.choices)} onPick={(value) => onChange({ strength: value })} />
          <p className="fb-text-hint">{words.strength.note}</p>
        </>,
      )}
      {row(
        "acts",
        "acts",
        words.acts.name,
        words.acts.choices,
        words.acts.phrases,
        acts,
        <Picks label={words.acts.name} value={acts} picks={picksOf(ACTS, words.acts.choices, offers(state, "asksFirst") ? {} : { asksFirst: words.acts.locked })} onPick={(value) => onChange({ acts: value })} />,
      )}
      {row(
        "publishes",
        "send",
        words.publishes.name,
        words.publishes.choices,
        words.publishes.phrases,
        publishes,
        <Picks
          label={words.publishes.name}
          value={publishes}
          picks={picksOf(PUBLISHES, words.publishes.choices, offers(state, "publishOnItsOwn") ? {} : { onItsOwn: words.publishes.locked })}
          onPick={(value) => onChange({ publishes: value })}
        />,
      )}
    </>
  );
}
