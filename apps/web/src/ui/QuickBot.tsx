// A new bot from the second one on: all in sight, and a name and what it does are enough.
import { useEffect, useRef, useState } from "react";
import { JOB_MAX, NAME_MAX, drawnLook, emptyFields, isGiven, tidy, wrongWith, type BotDraft, type Wrong } from "../core/bots.ts";
import { offers } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { FolderButton, JOB_NEAR, Line, NAME_NEAR, Touches, useFreshFolder, useTyping } from "./BotFields.tsx";
import { Dots, Wrong as WrongLine } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { colorOf } from "./face.ts";
import { BotOnTop } from "./FaceParts.tsx";
import { FolderTrail } from "./FolderPath.tsx";
import { Icon } from "./Icon.tsx";
import { useReturnGuard } from "./lock.ts";
import { failedText, ideaOf, wrongText } from "./making.ts";
import type { NewBotProps } from "./NewBot.tsx";
import { Page } from "./Page.tsx";
import { Plate } from "./Settings.tsx";
import { Said, displayName } from "./text.tsx";
import { Fold, WorkFolds, workInShort, type WorkPart } from "./Work.tsx";

type Field = Wrong["field"];

export function QuickBot({ state, draft, from, onBack, onFace, onFolder, notice }: NewBotProps & { draft: BotDraft }) {
  const client = useClient();
  const { typing, typed } = useTyping();
  const [drawn, setDrawn] = useState(0);
  /** What the owner tried to make the bot without. */
  const [tried, setTried] = useState<ReadonlySet<Field>>(new Set());
  const [works, setWorks] = useState(false);
  const [part, setPart] = useState<WorkPart | null>(null);
  const name = useRef<HTMLInputElement>(null);
  const job = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLButtonElement>(null);
  const face = useRef<HTMLButtonElement>(null);
  const fresh = useFreshFolder(state, draft.job);
  const sending = state.making?.status === "sending";
  const failed = state.making?.status === "failed" ? failedText(state, state.making, draft) : null;
  const [arrivedFrom] = useState(from);
  const canSubmit = useReturnGuard(arrivedFrom !== null);
  useEffect(() => {
    if (arrivedFrom === "botFace") face.current?.focus();
    else if (arrivedFrom === "botFolder") folder.current?.focus();
    // On a phone the keyboard does not jump up by itself.
    else if (window.matchMedia("(hover: hover)").matches) name.current?.focus({ preventScroll: true });
  }, [arrivedFrom]);
  const focus = (field: Field) => ({ name, job, folder })[field].current?.focus();
  const failedField = failed?.field ?? null;
  useEffect(() => {
    if (failedField !== null) ({ name, job, folder })[failedField].current?.focus();
  }, [failedField]);

  const change = (field: Field | null, next: (draft: BotDraft, random: () => number) => BotDraft) => {
    client.changeDraft(next);
    if (field !== null && tried.has(field)) setTried(new Set([...tried].filter((f) => f !== field)));
  };
  const wrongs = wrongWith(state, draft);
  const wrongOf = (field: Field): string | null => {
    if (failed !== null && failed.field === field) return failed.says;
    const wrong = tried.has(field) ? wrongs.find((w) => w.field === field) : undefined;
    return wrong === undefined ? null : wrongText(wrong, "quick");
  };
  const make = () => {
    if (!canSubmit()) return;
    const [first] = wrongs;
    if (first !== undefined) {
      setTried(new Set(wrongs.map((w) => w.field)));
      focus(first.field);
      return;
    }
    setPart(null);
    client.makeBot(ideaOf(draft.job)?.does ?? null);
  };

  const folderWrong = wrongOf("folder");
  const empty = emptyFields(draft);
  const missing = empty.length === 0 ? "" : t.newBot.missing(t.newBot.list(empty.map((field) => t.newBot.things[field])), empty.length);
  const button = (
    <button type="button" className={`main-button cta fb-text-strong${missing === "" ? "" : " main-button-faint"}`} aria-disabled={sending || undefined} onClick={() => !sending && make()}>
      {sending ? (
        <>
          <Dots />
          {t.newBot.making}
        </>
      ) : failed?.field === null ? (
        t.newBot.again
      ) : (
        t.newBot.make
      )}
    </button>
  );
  const missingLine = <p className="missing fb-text-hint">{missing}</p>;
  const existing = offers(state, "existingFolders");
  const words = t.newBot;
  const [called, does] = [displayName(tidy(draft.name)), displayName(tidy(draft.job))];

  return (
    <Page
      title={words.title}
      under={sending ? words.making : undefined}
      back={words.back}
      onBack={onBack}
      notice={notice}
      tint={`var(--fb-bot-${colorOf(draft.look)})`}
      className="make-page"
      focused={from === null}
      foot={
        <>
          {missing !== "" && missingLine}
          {button}
        </>
      }
    >
      {failed?.field === null && (
        <div className="not-made">
          <WrongLine>{failed.says}</WrongLine>
          <p className="fb-text-hint">{failed.what}</p>
        </div>
      )}
      <div className="make-columns">
        <BotOnTop
          look={draft.look}
          size={78}
          thinking={sending}
          typing={typing}
          drawn={drawn}
          name={
            <p className="bot-called fb-text-title wraps">
              <Said className={does === "" ? "not-yet" : undefined}>{does || words.parts.job}</Said> <Said className={`beside fb-text-hint${called === "" ? " not-yet" : ""}`}>{called || words.parts.name}</Said>
            </p>
          }
        >
          <div className="small-buttons">
            <button ref={face} type="button" className="pill fb-text-strong" aria-disabled={sending || undefined} onClick={() => !sending && onFace()}>
              <Icon name="pencil" size={18} />
              {words.look.change}
            </button>
            <button
              type="button"
              className="pill fb-text-strong"
              aria-disabled={sending || undefined}
              onClick={() => {
                if (sending) return;
                change(null, (d, random) => ({ ...d, look: drawnLook(d.look, random) }));
                setDrawn(drawn + 1);
              }}
            >
              <Icon name="die" size={18} />
              {words.look.draw}
            </button>
          </div>
        </BotOnTop>
        <div className="make-fields">
          <div className="fields">
            <Line
              ref={name}
              id="bot-name"
              label={words.name.label}
              value={draft.name}
              max={NAME_MAX}
              near={NAME_NEAR}
              wrong={wrongOf("name")}
              fixed={sending}
              onChange={(value) => {
                typed();
                change("name", (d) => ({ ...d, name: value }));
              }}
              onEnter={() => job.current?.focus()}
            />
            <Line
              ref={job}
              id="bot-job"
              label={words.job.label}
              value={draft.job}
              max={JOB_MAX}
              near={JOB_NEAR}
              wrong={wrongOf("job")}
              fixed={sending}
              onChange={(value) => {
                typed();
                change("job", (d) => ({ ...d, job: value }));
              }}
              onEnter={make}
            />
            <div className="field">
              <span id="folder-name" className="field-name fb-text-hint-strong">
                {words.folder.label}
              </span>
              {existing ? (
                <FolderButton
                  ref={folder}
                  pick={draft.folder}
                  fresh={isGiven(draft.job) ? <FolderTrail path={fresh} /> : words.folder.notNamed}
                  labelledBy="folder-name folder-chosen"
                  wrong={folderWrong}
                  onChoose={() => !sending && onFolder()}
                />
              ) : (
                <>
                  <div className="folder-button">
                    <Plate icon="folder" />
                    <span id="folder-chosen">{isGiven(draft.job) ? <FolderTrail path={fresh} /> : words.folder.notNamed}</span>
                  </div>
                  {folderWrong !== null && <WrongLine>{folderWrong}</WrongLine>}
                </>
              )}
              {folderWrong === null && <Touches folder={draft.folder} />}
              {draft.folder?.kind !== "fresh" && (
                <div className="small-buttons">
                  <button
                    type="button"
                    className="fb-text-strong"
                    onClick={() => {
                      change("folder", (d) => ({ ...d, folder: { kind: "fresh" } }));
                      folder.current?.focus();
                    }}
                  >
                    {words.folder.useFresh}
                  </button>
                </div>
              )}
            </div>
          </div>
          <ul className="rows work-rows">
            <Fold
              icon="acts"
              name={t.work.title}
              says={workInShort(draft)}
              open={works}
              onToggle={() => {
                setWorks(!works);
                setPart(null);
              }}
            >
              {null}
            </Fold>
            {works && <WorkFolds state={state} work={draft} phrased={false} open={part} onOpen={setPart} onChange={(work) => change(null, (d) => ({ ...d, ...work }))} />}
          </ul>
        </div>
      </div>
    </Page>
  );
}
