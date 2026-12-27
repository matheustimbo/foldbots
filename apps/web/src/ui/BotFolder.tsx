// The folder of a bot that is made or moved: written, or found by going through the owner's folders. The computer
// says what serves; what it did not say yet is not offered.
import type { BotId, FolderEntry, FolderPath, Look } from "@foldbots/client-contract";
import { FoldieStill } from "@foldbots/foldies";
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type SubmitEvent } from "react";
import type { FolderPick } from "../core/bots.ts";
import type { NewPlace } from "../core/edit-bot.ts";
import { HOME_FOLDER, above, inside, lastName, nameFolder, namesIn, placeOf, readWritten, type FolderTrouble, type Place, type Written } from "../core/folders.ts";
import { offers, type ClientState, type FolderKey } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { useFolders } from "./BotFields.tsx";
import { Card, Dots, Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { colorOf, lookOf } from "./face.ts";
import { FolderTrail } from "./FolderPath.tsx";
import { Icon } from "./Icon.tsx";
import { folderText } from "./making.ts";
import { useTyped } from "./memory.ts";
import { motion } from "./motion.ts";
import { Page } from "./Page.tsx";
import { Plate } from "./Settings.tsx";
import { displayName, isolate } from "./text.tsx";
import { useToast } from "./toast.ts";
import { refusalText } from "./words.ts";

/** How long the owner stops writing before the path is looked for, in ms. */
export const READ_AFTER_MS = 450;

const botCalled = (state: ClientState, botId: string | null | undefined): string | null => state.bots.find((bot) => bot.botId === botId)?.name ?? null;

export interface BotFolderProps {
  state: ClientState;
  /** The folder that was chosen here before. */
  pick: FolderPick | null;
  /** Optional bot face shown at 32 px in the floating title bar. */
  face?: Look | undefined;
  /** The bot that leaves its folder for another, and that folder, once it is known. */
  moves?: { readonly botId: BotId; readonly from: FolderPath | null };
  onPick: (pick: NewPlace) => void;
  onBack: () => void;
  notice: ReactNode;
}

export function BotFolder({ state, pick, face, moves, onPick, onBack, notice }: BotFolderProps) {
  const client = useClient();
  const say = useToast();
  const chosen = pick === null || pick.kind === "fresh" ? null : pick.path;
  const [text, setText] = useState<string>(chosen ?? HOME_FOLDER);
  /** The path is as the owner wrote it, and not as a tap in the list did. */
  const [byHand, setByHand] = useState(false);
  // A bot that moves starts from beside where it is.
  const [written, setWritten] = useState<Written>({ is: "path", path: chosen ?? above(moves?.from ?? HOME_FOLDER) });
  /** The folders the owner named here. They are made with the bot. */
  const [named, setNamed] = useState<readonly FolderPath[]>(pick?.kind === "make" ? [pick.path] : []);
  const [naming, setNaming] = useState(false);
  useTyped("folder path", byHand ? text : "");
  useTyped("folders named", named.filter((path) => path !== chosen).join("\n"));
  const scroll = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const navDir = useRef<number>(0);
  const reading = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(reading.current), []);
  const place = placeOf(state, written, named);
  useFolders(place.reads);

  const { open, trouble, noContact } = place;
  useLayoutEffect(() => {
    if (navDir.current === 0 || listRef.current === null) return;
    const dir = navDir.current;
    navDir.current = 0;
    motion(
      listRef.current,
      [
        { opacity: 0.25, transform: `translateX(${dir * 15}px)` },
        { opacity: 1, transform: "none" },
      ],
      215,
    );
  }, [open]);

  const write = (next: string) => {
    setText(next);
    setByHand(next !== (chosen ?? HOME_FOLDER));
    clearTimeout(reading.current);
    reading.current = setTimeout(() => {
      setWritten(readWritten(next));
      setNaming(false);
    }, READ_AFTER_MS);
  };
  const go = (path: FolderKey, dir = 1) => {
    clearTimeout(reading.current);
    navDir.current = dir;
    setText(path);
    setByHand(false);
    setWritten({ is: "path", path });
    setNaming(false);
    // The row that was pressed is gone.
    scroll.current?.focus({ preventScroll: true });
  };
  const nameNew = (path: FolderPath) => {
    setNamed([...named, path]);
    go(path, 1);
  };
  const isNew = place.state === "new";
  const usable = trouble === null && open !== HOME_FOLDER && (isNew || (place.state === "free" && offers(state, "existingFolders")));
  const use = () => onPick(isNew ? { kind: "make", path: open as FolderPath } : { kind: "use", path: open as FolderPath, git: place.git });

  const button = usable && (
    <button type="button" className="main-button cta fb-text-strong" onClick={use}>
      <span className="ellipsis">{t.folders.use(isolate(displayName(lastName(open))))}</span>
    </button>
  );
  const words = t.folders;
  const headerFace = face !== undefined && (
    <FoldieStill
      className="avatar page-face"
      style={{ "--avatar-size": "32px" } as CSSProperties}
      look={lookOf(face)}
      state="idle"
      name=""
      size={32}
      decorative
    />
  );

  return (
    <Page
      title={words.title}
      face={headerFace}
      under={words.where}
      back={t.newBot.back}
      onBack={onBack}
      notice={notice}
      tint={face === undefined ? undefined : `var(--fb-bot-${colorOf(face)})`}
      scroll={scroll}
      className="folder-page"
      foot={!noContact && (button || <p className="missing fb-text-hint">{thenText(place)}</p>)}
    >
      {noContact ? (
        <div className="page-column page-cards">
          <Card icon="network" head={words.noContact.head} says={words.noContact.says}>
            <p className="fb-text-body">{words.noContact.what}</p>
            <button type="button" className="enter fb-text-strong" onClick={() => client.forgetFolders()}>
              {words.noContact.again}
            </button>
          </Card>
        </div>
      ) : (
        <div className="page-column">
          <div className="fields">
            <div className="field">
              <label htmlFor="folder-path" className="field-name fb-text-hint-strong">
                {words.write}
              </label>
              <input
                id="folder-path"
                className="text-line glass fb-text-body"
                placeholder={words.example}
                value={text}
                aria-invalid={trouble === null ? undefined : true}
                aria-describedby={trouble === null ? undefined : "path-wrong"}
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                enterKeyHint="done"
                onChange={(e) => write(e.target.value)}
              />
              {trouble !== null && <Wrong id="path-wrong">{troubleText(state, trouble)}</Wrong>}
              {trouble?.why === "missing" && trouble.make !== null && (
                <div className="small-buttons">
                  <button type="button" className="pill fb-text-strong" onClick={() => trouble.make !== null && nameNew(trouble.make)}>
                    {words.makeWritten(isolate(displayName(trouble.name)))}
                  </button>
                </div>
              )}
            </div>
          </div>
          <div className="folder-open">
            {open !== HOME_FOLDER && (
              <button type="button" className="icon-button" aria-label={words.up(namesIn(open).length > 1 ? displayName(lastName(above(open))) : null)} onClick={() => go(above(open), -1)}>
                <Icon name="chevronLeft" size={21} stroke={1.9} />
              </button>
            )}
            <b className="fb-text-strong">{open === HOME_FOLDER ? words.home : <FolderTrail path={open} />}</b>
          </div>
          {namesIn(open).length > 1 && trouble === null && (place.state === "holdsBot" || place.state === "openOnly") && (
            <p className="folder-says fb-text-hint">{place.state === "holdsBot" ? words.inHoldsBot : words.inOpenOnly}</p>
          )}
          {place.list === null ? (
            <div className="folder-reading" role="status">
              <Dots />
              <p className="fb-text-hint">{words.reading}</p>
            </div>
          ) : (
            <ul ref={listRef} className="rows box">
              {place.list.folders.map((entry) => (
                <li key={entry.name}>
                  <FolderRow entry={entry} first={open === HOME_FOLDER} bot={botCalled(state, entry.botId)} own={moves !== undefined && entry.botId === moves.botId} onOpen={() => go(inside(open, entry.name) ?? open, 1)} />
                </li>
              ))}
              {place.list.folders.length === 0 && open !== HOME_FOLDER && <li className="folder-none fb-text-hint">{isNew ? (moves === undefined ? words.isNew : t.editBot.folder.isNew) : words.noneInside}</li>}
              {open !== HOME_FOLDER && !isNew && (
                <li>
                  {naming ? (
                    <NameFolder
                      onName={(name) => {
                        const made = nameFolder(open, name, [...(place.list?.folders.map((f) => f.name) ?? []), ...named.filter((path) => above(path) === open).map(lastName)]);
                        if ("path" in made) nameNew(made.path);
                        else say(words.named[made.wrong]);
                      }}
                    />
                  ) : (
                    <button type="button" className="row fold" onClick={() => setNaming(true)}>
                      <span className="row-face">
                        <Plate icon="plus" />
                      </span>
                      <span className="fb-text-strong">{words.make}</span>
                    </button>
                  )}
                </li>
              )}
            </ul>
          )}
          {open === HOME_FOLDER && place.list !== null && <p className="folder-foot fb-text-hint">{words.notShown}</p>}
        </div>
      )}
    </Page>
  );
}

function FolderRow({ entry: { name, state }, first, bot, own, onOpen }: { entry: FolderEntry; /** It is right in the owner's home, where no folder serves. */ first: boolean; bot: string | null; /** The bot that moves works in it. */ own: boolean; onOpen: () => void }) {
  const say = useToast();
  const words = t.folders;
  const taken = state === "takenByBot";
  /** A state that this version does not know opens nothing. */
  const closed = taken || typeof state !== "string";
  const note = own
    ? t.editBot.folder.now
    : taken
      ? bot === null
        ? words.aBotWorksHere
        : words.worksHere(isolate(bot))
      : first
        ? null
        : state === "holdsBot"
          ? words.holdsBot
          : state === "openOnly"
            ? words.openOnly
            : null;
  return (
    <button
      type="button"
      className="row fold"
      aria-disabled={closed || undefined}
      onClick={() => {
        if (!closed) onOpen();
        else if (own) say(t.editBot.folder.now);
        else if (taken) say(bot === null ? words.aBotWorksHereAlready : words.worksHereAlready(isolate(bot)));
      }}
    >
      <span className="row-face">
        <Plate icon="folder" />
      </span>
      <span className="row-text">
        <span dir="auto" className="fb-text-strong wraps">
          {displayName(name)}
        </span>
        {note !== null && <span className="row-hint fb-text-hint wraps">{note}</span>}
      </span>
      <Icon name={closed ? "lock" : "chevronRight"} size={closed ? 17 : 18} stroke={closed ? 2 : 2.1} className="setting-arrow" />
    </button>
  );
}

function NameFolder({ onName }: { onName: (name: string) => void }) {
  const id = useId();
  const [name, setName] = useState("");
  useTyped("folder name", name);
  const submit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    onName(name);
  };
  return (
    <form className="name-folder" onSubmit={submit}>
      <input id={id} className="text-line fb-text-body" aria-label={t.folders.makeName} placeholder={t.folders.makeName} value={name} maxLength={80} autoComplete="off" autoCapitalize="none" enterKeyHint="done" autoFocus onChange={(e) => setName(e.target.value)} />
      <button type="submit" className="pill fb-text-strong">
        {t.folders.makeIt}
      </button>
    </form>
  );
}

const troubleText = (state: ClientState, trouble: FolderTrouble): string => {
  if (trouble.why === "takenByBot") return folderText("takenByBot", botCalled(state, trouble.botId));
  return trouble.why === "unknown" ? refusalText(trouble.refusal) : t.folders.wrong[trouble.why];
};

/** What to do next, while the open folder cannot be used. */
function thenText({ open, trouble }: Place): string {
  const { then } = t.folders;
  if (trouble?.why === "takenByBot") return then.another;
  if (trouble !== null) return trouble.why === "missing" && trouble.make !== null ? then.makeOrOpen : then.above;
  const deep = namesIn(open).length;
  return deep === 0 ? then.start : deep === 1 ? then.open : then.another;
}
