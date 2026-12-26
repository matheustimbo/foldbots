// A bot as its owner changes it: all in sight, as on the page that makes one. What a bot at work cannot take now has a
// lock, and the way to pause it. The folder it would forget everything for, and the removal, ask for a second press.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { Bot } from "@foldbots/client-contract";
import { JOB_MAX, NAME_MAX, drawnLook, tidy, type Wrong } from "../core/bots.ts";
import { changesOf, editedOf, isAtWork, isChanged, isInAir, mayEdit, mayMove, mayPause, mayRemove, waitsIn, wrongInEdit, type BotEdit, type Changes, type Edited } from "../core/edit-bot.ts";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { JOB_NEAR, Line, NAME_NEAR, Touches, useTyping } from "./BotFields.tsx";
import { Dots, Wrong as WrongLine } from "./Card.tsx";
import { channelName, directBot } from "./channels.ts";
import { useClient } from "./client-context.ts";
import { colorOf } from "./face.ts";
import { BotOnTop } from "./FaceParts.tsx";
import { FolderTrail } from "./FolderPath.tsx";
import { Icon } from "./Icon.tsx";
import { useReturnGuard } from "./lock.ts";
import { failedEditText, notDone, wrongText } from "./making.ts";
import { Page } from "./Page.tsx";
import { useAsking, type Asking } from "./second-press.ts";
import { Plate } from "./Settings.tsx";
import { Said, calledBy, displayName, isolate } from "./text.tsx";
import { useToast } from "./toast.ts";
import { Fold, WorkFolds, type WorkPart } from "./Work.tsx";
import { refusalText, situationText } from "./words.ts";

/** The row that is open. */
export type EditFold = "folder" | WorkPart | "remove";

export interface EditBotProps {
  state: ClientState;
  edit: BotEdit;
  /** Where the owner comes back from. */
  from: "editFace" | "editFolder" | null;
  open: EditFold | null;
  onOpen: (fold: EditFold | null) => void;
  onBack: () => void;
  onFace: () => void;
  onFolder: () => void;
  notice: ReactNode;
}

export function EditBot(props: EditBotProps) {
  const edited = editedOf(props.state, props.edit);
  return edited && <Editing {...props} edited={edited} />;
}

function Editing({ state, edit, edited, from, open, onOpen, onBack, onFace, onFolder, notice }: EditBotProps & { edited: Edited }) {
  const client = useClient();
  const say = useToast();
  const { typing, typed } = useTyping();
  const [drawn, setDrawn] = useState(0);
  /** What the owner tried to save the bot without. */
  const [tried, setTried] = useState<ReadonlySet<Wrong["field"]>>(new Set());
  const name = useRef<HTMLInputElement>(null);
  const job = useRef<HTMLInputElement>(null);
  const face = useRef<HTMLButtonElement>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const [arrivedFrom] = useState(from);
  const canSubmit = useReturnGuard(arrivedFrom !== null);
  useEffect(() => {
    if (arrivedFrom === "editFace") face.current?.focus();
    else if (arrivedFrom === "editFolder") scroll.current?.querySelector<HTMLElement>('[data-fold="folder"] > button')?.focus();
  }, [arrivedFrom]);
  const [opensOn] = useState(open);
  useEffect(() => bringUp(scroll.current, opensOn), [opensOn]);

  const { bot, look, folder, work } = edited;
  const { botId } = bot;
  const called = isolate(bot.name);
  const working = isAtWork(bot);
  const [edits, moves] = [mayEdit(state, bot), mayMove(state, bot)];
  const changes = changesOf(state, edit);
  const changed = isChanged(changes);
  const saving = state.savings.get(botId);
  const busy = isInAir(saving);
  const failed = saving?.status === "failed" ? failedEditText(state, saving) : null;
  const failedField = failed?.field ?? null;
  const latestOpen = useRef(onOpen);
  useEffect(() => {
    latestOpen.current = onOpen;
  });
  useEffect(() => {
    if (failedField === "name") name.current?.focus();
    else if (failedField === "folder") latestOpen.current("folder");
  }, [failedField]);

  const change = (field: Wrong["field"] | null, next: (edited: Edited, random: () => number) => Changes) => {
    client.changeEdit(next);
    if (field !== null && tried.has(field)) setTried(new Set([...tried].filter((f) => f !== field)));
  };
  const wrongs = wrongInEdit(state, edit);
  const wrongOf = (field: "name" | "job"): string | null => {
    if (failed !== null && failed.field === field) return failed.says;
    const wrong = tried.has(field) ? wrongs.find((w) => w.field === field) : undefined;
    return wrong === undefined ? null : wrongText(wrong, "quick");
  };
  const waits = waitsIn(bot, changes);
  const save = () => {
    const [first] = wrongs;
    if (first !== undefined) {
      setTried(new Set(wrongs.map((w) => w.field)));
      (first.field === "job" ? job : name).current?.focus();
    } else if (!client.saveEdit()) onOpen(waits); // all that changed waits: the page shows why
  };
  // What the bot would forget is said before, in the row of the folder, and the button asks.
  const asksFirst = changes.folder !== undefined && wrongs.length === 0 && !working && !busy;
  const { asks, withdrawn, button: { ref: asker, onClick: ask, onKeyDown: askKey }, stop, cancel } = useAsking(JSON.stringify([botId, bot.name, changes, working, asksFirst]), {
    onAsk: () => {
      onOpen("folder");
      bringUp(scroll.current, "folder");
    },
    onConfirm: save,
  });
  /** What was typed is not taken back with one press. */
  const hasTyped = changes.name !== undefined || changes.job !== undefined;
  const dropping = useAsking(
    hasTyped && !asks && !busy ? JSON.stringify([botId, changes]) : null,
    {
      onConfirm: () => {
        client.dropEdit();
        setTried(new Set());
        say(t.editBot.discarded);
        scroll.current?.focus({ preventScroll: true });
      },
    },
    // It is "Cancelar" while the other one asks.
    asks ? null : "discard",
  );
  const { asks: asksToDrop, withdrawn: keptAll, button: { ref: dropper, onClick: drop, onKeyDown: dropKey } } = dropping;
  const show = (fold: EditFold | null) => {
    stop();
    onOpen(fold);
  };

  const words = t.editBot;
  const press = () => {
    if (!busy) save();
  };
  const saves = (
    <button
      ref={asker}
      type="button"
      className="main-button cta fb-text-strong"
      data-asks={asks ? "" : undefined}
      aria-disabled={busy || undefined}
      onKeyDown={askKey}
      onClick={(e) => { if (canSubmit()) (asksFirst ? ask : press)(e); }}
    >
      {busy ? (
        <>
          <Dots />
          {words.saving}
        </>
      ) : asks ? (
        words.folder.confirm
      ) : failed?.field === null ? (
        t.newBot.again
      ) : (
        words.save
      )}
    </button>
  );
  const drops = !busy && (
    <button ref={dropper} type="button" className="quiet-button pill fb-text-strong" data-asks={asksToDrop ? "" : undefined} onKeyDown={dropKey} onClick={asks ? cancel : drop}>
      {asks ? t.devices.cancel : asksToDrop ? words.confirmDiscard : words.discard}
    </button>
  );
  const buttons = changed && (
    <div className="foot-actions">
      {drops}
      {saves}
      <AskedAloud asks={asks || asksToDrop} withdrawn={withdrawn || keptAll} />
    </div>
  );

  const pausing = state.pauses.get(botId);
  const setPaused = (paused: boolean) => {
    if (pausing === undefined) client.setPaused(botId, paused);
  };
  const lockOn = (part: "folder" | "strength" | "acts") => (
    <>
      <p className="fb-text-hint">{words.locked(called)}</p>
      {changes[part] !== undefined && <p className="fb-text-hint">{words.setAside}</p>}
      <div className="fold-actions">
        {mayPause(state) && (
          <button type="button" className="fb-text-strong" onClick={() => setPaused(true)}>
            {words.pauseNow}
          </button>
        )}
        {changes[part] !== undefined && (
          <button type="button" className="take-back fb-text-strong" onClick={() => client.keepPart(part)}>
            {part === "folder" ? words.folder.keep : words.keepAsIs}
          </button>
        )}
      </div>
    </>
  );
  const ownNotice = bot.folderNotice !== undefined && bot.folderNotice.clientId === state.clientId && (state.devices?.length ?? 0) > 1;
  const folderFold = !moves ? (
    <p className="fb-text-hint">{t.refusal.unknownCommand}</p>
  ) : working ? (
    lockOn("folder")
  ) : changes.folder !== undefined ? (
    <>
      {failed?.field === "folder" && <WrongLine>{failed.says}</WrongLine>}
      <p className="fb-text-hint">
        <b>{words.folder.willForget(called)}</b> {words.folder.noWayBack}
      </p>
      <p className="fb-text-hint">{words.folder.stays}</p>
      {failed?.field !== "folder" && <Touches folder={changes.folder} />}
      <div className="fold-actions">
        <button type="button" className="fb-text-strong" onClick={onFolder}>
          {words.folder.another}
        </button>
        <button type="button" className="take-back fb-text-strong" onClick={() => client.keepPart("folder")}>
          {words.folder.keep}
        </button>
      </div>
    </>
  ) : (
    <>
      <p className="fb-text-hint">{words.folder.forgets(called)}</p>
      {ownNotice && <p className="fb-text-hint">{words.folder.ownNotice}</p>}
      <div className="fold-actions">
        <button type="button" className="fb-text-strong" onClick={onFolder}>
          {words.folder.change}
        </button>
      </div>
    </>
  );
  const unread = state.settings.get(botId)?.refusal ?? null;
  const [calledNow, does] = [displayName(tidy(edited.name)), displayName(tidy(edited.job))];
  const paused = bot.paused === true;

  return (
    <Page
      title={words.title(isolate(calledBy(bot)))}
      under={situationText(bot)}
      back={t.newBot.back}
      onBack={onBack}
      notice={notice}
      tint={`var(--fb-bot-${colorOf(look)})`}
      scroll={scroll}
      className="make-page edit-page"
      focused={from === null}
      foot={buttons}
    >
      {failed?.field === null && (
        <div className="not-made">
          <WrongLine>{failed.says}</WrongLine>
          <p className="fb-text-hint">{failed.what}</p>
        </div>
      )}
      {saving?.status === "unsure" && (
        <p className="works-now fb-text-hint" role="status">
          {words.notKnownYet}
        </p>
      )}
      {working && (edits || moves) && (
        <p className="works-now fb-text-hint">
          <b>{words.isWorking(called)}</b> {words.whatWaits}
        </p>
      )}
      <div className="make-columns">
        <BotOnTop
          look={look}
          size={78}
          thinking={busy}
          paused={paused}
          typing={typing}
          drawn={drawn}
          name={
            <p className="bot-called fb-text-title wraps">
              {(does !== "" || edits) && <Said className={does === "" ? "not-yet" : undefined}>{does || t.newBot.parts.job}</Said>}{" "}
              <Said className={`beside fb-text-hint${calledNow === "" ? " not-yet" : ""}`}>{calledNow || t.newBot.parts.name}</Said>
            </p>
          }
        >
          {edits && (
            <div className="small-buttons">
              <button ref={face} type="button" className="pill fb-text-strong" aria-disabled={busy || undefined} onClick={() => !busy && onFace()}>
                <Icon name="pencil" size={18} />
                {t.newBot.look.change}
              </button>
              <button
                type="button"
                className="pill fb-text-strong"
                aria-disabled={busy || undefined}
                onClick={() => {
                  if (busy) return;
                  change(null, (e, random) => ({ look: drawnLook(e.look, random) }));
                  setDrawn(drawn + 1);
                }}
              >
                <Icon name="die" size={18} />
                {t.newBot.look.draw}
              </button>
            </div>
          )}
        </BotOnTop>
        <div className="make-fields">
          {edits && (
            <div className="fields">
              <Line
                ref={name}
                id="bot-name"
                label={t.newBot.name.label}
                value={edited.name}
                max={NAME_MAX}
                near={NAME_NEAR}
                wrong={wrongOf("name")}
                fixed={busy}
                onChange={(value) => {
                  typed();
                  change("name", () => ({ name: value }));
                }}
                onEnter={() => job.current?.focus()}
              />
              <Line
                ref={job}
                id="bot-job"
                label={t.newBot.job.label}
                value={edited.job}
                max={JOB_MAX}
                near={JOB_NEAR}
                wrong={wrongOf("job")}
                fixed={busy}
                onChange={(value) => {
                  typed();
                  change("job", () => ({ job: value }));
                }}
                onEnter={() => job.current?.blur()}
              />
            </div>
          )}
          {(edits || moves) && (
            <section className="edit-part">
              <h2 className="fb-text-group">{words.works}</h2>
              {unread !== null && work === null ? (
                <div className="not-made">
                  <WrongLine>{refusalText(unread)}</WrongLine>
                  <div className="small-buttons">
                    <button type="button" className="fb-text-strong" onClick={() => client.readSettings(botId)}>
                      {t.conversation.retry}
                    </button>
                  </div>
                </div>
              ) : (
                work !== null && (
                  <ul className="rows">
                    <Fold part="folder" icon="folder" name={words.folder.name} says={folder === null ? "" : <FolderTrail path={folder} />} locked={working || !moves} open={open === "folder"} onToggle={() => show(open === "folder" ? null : "folder")}>
                      {folderFold}
                    </Fold>
                    {edits && (
                      <WorkFolds
                        state={state}
                        work={work}
                        phrased={false}
                        locks={working ? { strength: lockOn("strength"), acts: lockOn("acts") } : {}}
                        open={open === "folder" || open === "remove" ? null : open}
                        onOpen={show}
                        onChange={(next) => change(null, () => next)}
                      />
                    )}
                  </ul>
                )
              )}
            </section>
          )}
          {(mayPause(state) || mayRemove(state, bot)) && (
            <section className="edit-part">
              <h2 className="fb-text-group">{words.thisBot}</h2>
              <ul className="rows">
                {mayPause(state) && (
                  <li>
                    <button type="button" className="row fold" aria-disabled={pausing !== undefined || undefined} onClick={() => setPaused(!paused)}>
                      <span className="row-face">
                        <Plate icon={paused ? "play" : "pause"} />
                      </span>
                      <span className="row-text">
                        <span className="fb-text-strong wraps">{(paused ? words.resume : words.pause).name}</span>
                        <span className="row-hint fb-text-hint wraps">{paused ? words.resume.says : working ? words.pause.atWork : words.pause.says}</span>
                      </span>
                    </button>
                  </li>
                )}
                {mayRemove(state, bot) && (
                  <Fold part="remove" icon="bin" name={words.remove.name} says={words.remove.says} open={open === "remove"} onToggle={() => show(open === "remove" ? null : "remove")}>
                    <Removal state={state} bot={bot} working={working} onAsk={stop} />
                  </Fold>
                )}
              </ul>
            </section>
          )}
        </div>
      </div>
    </Page>
  );
}

/** The row that the owner is sent to, or asked about, is in view. */
const bringUp = (page: HTMLElement | null, fold: EditFold | null) => page?.querySelector(`[data-fold="${fold}"]`)?.scrollIntoView({ block: "nearest" });

/** What goes with the bot and what stays, before the button that asks. */
function Removal({ state, bot, working, onAsk }: { state: ClientState; bot: Bot; working: boolean; onAsk: () => void }) {
  const client = useClient();
  const { botId } = bot;
  const words = t.editBot.remove;
  const channels = state.channels.filter((c) => c.botIds.includes(botId) && directBot(state, c) === undefined).map((c) => isolate(channelName(state, c)));
  const removal = state.botRemovals.get(botId);
  const busy = removal !== undefined && removal.status !== "failed";
  const isUnsure = removal?.status === "unsure";
  const { asks, withdrawn, button: { ref: asker, onClick: ask, onKeyDown: askKey }, cancel } = useAsking(JSON.stringify([botId, bot.name, channels, working, busy]), {
    onAsk: () => {
      onAsk();
      client.heardRemoval(botId);
    },
    onConfirm: () => client.removeBot(botId),
  });
  // "Cancelar", or why it was not removed, comes with the button: all of them in view, before the button is looked at.
  const acts = useRef<HTMLDivElement>(null);
  const isFailed = removal?.status === "failed";
  useLayoutEffect(() => {
    if (asks || isFailed || isUnsure) acts.current?.scrollIntoView({ block: "nearest" });
  }, [asks, isFailed, isUnsure]);
  const goes = [words.theBot, ...(channels.length === 0 ? [] : [words.leavesChannels(t.newBot.list(channels), channels.length)]), ...(working ? [words.endsWork] : [])];
  return (
    <>
      <dl className="what-goes fb-text-hint">
        <dt className="danger">{words.goes}</dt>
        <dd className="wraps">{goes.join(" ")}</dd>
        <dt>{words.stays}</dt>
        <dd>{words.theFolder}</dd>
        <dt>{words.stays}</dt>
        <dd>{words.theTalk}</dd>
      </dl>
      {removal?.status === "failed" && <WrongLine>{t.devices.nothingRemoved(notDone(removal.refusal))}</WrongLine>}
      {isUnsure && (
        <p className="fb-text-hint" role="status">
          {words.notKnownYet}
        </p>
      )}
      <div ref={acts} className="fold-actions">
        <button
          ref={asker}
          type="button"
          className="fb-text-strong"
          data-asks={asks ? "" : undefined}
          aria-disabled={busy || undefined}
          onKeyDown={askKey}
          onClick={(e) => !busy && ask(e)}
        >
          {busy ? (
            <>
              <Dots />
              {t.devices.removing}
            </>
          ) : asks ? (
            t.devices.confirm
          ) : (
            <span className="wraps">{words.ask(isolate(bot.name))}</span>
          )}
        </button>
        {asks && (
          <button type="button" className="take-back fb-text-strong" onClick={cancel}>
            {t.devices.cancel}
          </button>
        )}
      </div>
      <AskedAloud asks={asks} withdrawn={withdrawn} />
    </>
  );
}

const AskedAloud = ({ asks, withdrawn }: Pick<Asking, "asks" | "withdrawn">) => (
  <span className="visually-hidden" role="status">
    {asks ? t.devices.again : withdrawn && t.confirm.withdrawn}
  </span>
);
