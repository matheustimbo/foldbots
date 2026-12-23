// The fields that the two pages which make a bot share: a line of text, the folder and what is said of it.
import { useEffect, useState, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { expectedFolderName, BOTS_FOLDER, type BotDraft, type FolderPick } from "../core/bots.ts";
import { inside } from "../core/folders.ts";
import { codePoints, type ClientState, type FolderKey } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { TYPING_QUIET_MS } from "./Conversation.tsx";
import { FolderTrail } from "./FolderPath.tsx";
import { Icon } from "./Icon.tsx";
import { Plate } from "./Settings.tsx";

/** From this many letters on the field says how many there are. */
export const NAME_NEAR = 30;
export const JOB_NEAR = 16;

/** Whether the owner is writing: the bot looks at it. */
export function useTyping(): { readonly typing: boolean; readonly typed: () => void } {
  const [keystrokes, setKeystrokes] = useState(0);
  useEffect(() => {
    if (keystrokes === 0) return;
    const quiet = setTimeout(() => setKeystrokes(0), TYPING_QUIET_MS);
    return () => clearTimeout(quiet);
  }, [keystrokes]);
  return { typing: keystrokes > 0, typed: () => setKeystrokes((n) => n + 1) };
}

export interface LineProps {
  id: string;
  /** Over the field. Without it, `labelledBy` names it. */
  label?: string;
  labelledBy?: string;
  placeholder?: string;
  /** What stands before what is written, and is no part of it. A name after it starts small, and is the last field. */
  prefix?: string;
  value: string;
  max: number;
  /** From this many letters on, how many there are is said. */
  near: number;
  wrong: string | null;
  /** Under the field. */
  hint?: string;
  fixed: boolean;
  ref?: Ref<HTMLInputElement>;
  onChange: (value: string) => void;
  onEnter: () => void;
}

/** One line of the owner's, with how much of it there is room for. */
export function Line({ id, label, labelledBy, placeholder, prefix, value, max, near, wrong, hint, fixed, ref, onChange, onEnter }: LineProps) {
  const written = codePoints(value);
  const count = <span className="field-count fb-text-situation">{written >= near ? t.newBot.counted(written, max) : ""}</span>;
  const onKeyDown = (e: KeyboardEvent) => {
    // An input method's own Enter chooses a word.
    if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
    e.preventDefault();
    onEnter();
  };
  const input = (
    <input
      ref={ref}
      id={id}
      className="text-line fb-text-body"
      aria-labelledby={labelledBy}
      aria-invalid={wrong === null ? undefined : true}
      aria-describedby={wrong === null ? undefined : `${id}-wrong`}
      placeholder={placeholder}
      value={value}
      readOnly={fixed}
      autoComplete="off"
      autoCapitalize={prefix === undefined ? "sentences" : "none"}
      enterKeyHint={prefix === undefined ? "next" : "done"}
      onChange={(e) => onChange(Array.from(e.target.value).slice(0, max).join(""))}
      onKeyDown={onKeyDown}
    />
  );
  return (
    <div className="field">
      {label !== undefined && (
        <label htmlFor={id} className="field-name fb-text-hint-strong">
          {label}
          {count}
        </label>
      )}
      {prefix === undefined ? (
        input
      ) : (
        <div className="prefixed fb-text-body">
          <span aria-hidden="true">{prefix}</span>
          {input}
        </div>
      )}
      {wrong !== null && <Wrong id={`${id}-wrong`}>{wrong}</Wrong>}
      {label === undefined && (
        <p className="field-under fb-text-situation">
          <span>{hint}</span>
          {count}
        </p>
      )}
    </div>
  );
}

/** Keeps the lists of these folders read while the page is there. They are read again as it opens: no event tells of a new folder. */
export function useFolders(paths: readonly FolderKey[]): void {
  const client = useClient();
  useEffect(() => client.forgetFolders(), [client]);
  const all = JSON.stringify(paths);
  useEffect(() => {
    const releases = (JSON.parse(all) as FolderKey[]).map((path) => client.showFolder(path));
    return () => releases.forEach((release) => release());
  }, [client, all]);
}

const BOTS_PLACE = BOTS_FOLDER as FolderKey;

/** The folder a bot gets, as far as this client can tell. The computer has the last word, and the answer says it. */
export function useFreshFolder(state: ClientState, job: string): FolderKey {
  useFolders(FRESH_READS);
  const there = state.folders.get(BOTS_PLACE)?.folders.map((f) => f.name) ?? [];
  return inside(BOTS_PLACE, expectedFolderName(job, there)) ?? BOTS_PLACE;
}
const FRESH_READS = [BOTS_PLACE];

/** The folder that was chosen, and the way to choose another. */
export function FolderButton({ pick, fresh, label, labelledBy, wrong, ref, onChoose }: { pick: FolderPick | null; /** What it says of a folder that is made with the bot. */ fresh: ReactNode; label?: string; labelledBy?: string; wrong: string | null; ref?: Ref<HTMLButtonElement>; onChoose: () => void }) {
  return (
    <>
      <button
        ref={ref}
        type="button"
        className="folder-button"
        aria-label={label}
        aria-labelledby={labelledBy}
        aria-describedby={wrong === null ? undefined : "folder-wrong"}
        data-wrong={wrong === null ? undefined : ""}
        onClick={onChoose}
      >
        <Plate icon="folder" />
        <span id="folder-chosen">{pick === null ? t.newBot.folder.choose : pick.kind === "fresh" ? fresh : <FolderTrail path={pick.path} />}</span>
        <Icon name="chevronRight" size={18} stroke={2.2} />
      </button>
      {wrong !== null && <Wrong id="folder-wrong">{wrong}</Wrong>}
    </>
  );
}

/** What it means to work where the owner's own files are. */
export function Touches({ folder }: Pick<BotDraft, "folder">) {
  if (folder?.kind !== "use") return null;
  const words = t.newBot.folder;
  return (
    <div className="touches fb-text-hint">
      <p>
        <b>{words.touches}</b> {words.noWayBack}
      </p>
      {folder.git && <p>{words.git}</p>}
    </div>
  );
}
