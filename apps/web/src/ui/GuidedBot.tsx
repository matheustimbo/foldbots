// The first bot of all: one question at a time, with an answer ready in each, and what was answered still in sight.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { JOB_MAX, NAME_MAX, STEPS, drawnLook, goOn, isGiven, reopen, sameName, spokenInDraft, stepsLeft, tidy, wrongWith, type Answerable, type BotDraft, type Step } from "../core/bots.ts";
import { offers } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { FolderButton, JOB_NEAR, Line, NAME_NEAR, Touches, useFreshFolder, useTyping } from "./BotFields.tsx";
import { Dots, Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { colorOf } from "./face.ts";
import { BotOnTop, FaceGrid, PaintGrid, lookInWords } from "./FaceParts.tsx";
import { FolderTrail } from "./FolderPath.tsx";
import { Icon } from "./Icon.tsx";
import { failedText, ideaOf, spokenPath, wrongText } from "./making.ts";
import type { NewBotProps } from "./NewBot.tsx";
import { Page } from "./Page.tsx";
import { Picks } from "./Picks.tsx";
import { Said, displayName, isolate } from "./text.tsx";
import { WorkFolds, type WorkPart } from "./Work.tsx";

/** Between the open question and the edge of what scrolls, in px. */
const EDGE = 12;

export function GuidedBot({ state, draft, beside, from, onBack, onFace, onFolder, notice }: NewBotProps & { draft: BotDraft }) {
  const client = useClient();
  const { typing, typed } = useTyping();
  const [drawn, setDrawn] = useState(0);
  /** The owner tried to go on from the open question without what it needs. */
  const [tried, setTried] = useState<Step | null>(null);
  const [part, setPart] = useState<WorkPart | null>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLElement>(null);
  const question = useRef<HTMLHeadingElement>(null);
  const line = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLButtonElement>(null);
  const face = useRef<HTMLButtonElement>(null);
  const fresh = useFreshFolder(state, draft.job);
  const sending = state.making?.status === "sending";
  const failed = state.making?.status === "failed" ? failedText(state, state.making, draft) : null;
  const { at } = draft;
  const words = t.newBot;

  // The open question goes to the eyes and to the screen reader. On a phone the keyboard does not jump up by itself.
  const back = useRef(from);
  useEffect(() => {
    const cameFrom = back.current;
    back.current = null;
    if (cameFrom === "botFace" && face.current !== null) face.current.focus();
    else if (cameFrom === "botFolder" && folder.current !== null) folder.current.focus();
    else if (beside && line.current !== null && window.matchMedia("(hover: hover)").matches) line.current.focus({ preventScroll: true });
    else question.current?.focus({ preventScroll: true });
    bringCard(scroll.current, card.current);
  }, [at, beside]);

  // What stopped it stands at the foot of the card.
  const refusal = failed?.says ?? null;
  useEffect(() => {
    if (refusal !== null) bringCard(scroll.current, card.current);
  }, [refusal]);

  const change = (next: (draft: BotDraft, random: () => number) => BotDraft) => {
    client.changeDraft(next);
    setTried(null);
  };
  const wrongs = wrongWith(state, draft);
  const wrong = wrongs.find((w) => w.field === at);
  const says = failed !== null && failed.field === at ? failed.says : tried === at && wrong !== undefined ? wrongText(wrong, "guided") : null;
  const next = () => {
    if (wrong !== undefined) {
      setTried(at);
      (line.current ?? folder.current)?.focus();
      return;
    }
    setPart(null);
    change(goOn);
  };
  const make = () => {
    const [first] = wrongs;
    if (first !== undefined) {
      client.changeDraft((d) => reopen(d, first.field));
      setTried(first.field);
      return;
    }
    setPart(null);
    client.makeBot(ideaOf(draft.job)?.does ?? null);
  };

  const spoken = spokenInDraft(draft);
  const name = spoken === null ? null : isolate(displayName(spoken));
  const named = isGiven(draft.name);
  const ideas = (of: readonly string[], value: string, onTake: (idea: string) => void) => (
    <div className="ideas" role="group" aria-label={words.ideas}>
      {of.map((idea) => (
        <button key={idea} type="button" className="fb-text-strong" aria-pressed={sameName(idea, value)} onClick={() => onTake(idea)}>
          {idea}
        </button>
      ))}
    </div>
  );

  const asked: Record<Step, () => readonly [asks: string, hint: string, answers: ReactNode]> = {
    look: () => [
      named ? words.look.asksAgain(name) : words.look.asks,
      named ? words.look.hintAgain : words.look.hint,
      <>
        <FaceGrid part="shape" look={draft.look} onLook={(look) => change((d) => ({ ...d, look }))} />
        <PaintGrid look={draft.look} onLook={(look) => change((d) => ({ ...d, look }))} />
        <div className="small-buttons">
          <button
            type="button"
            className="fb-text-strong"
            onClick={() => {
              change((d, random) => ({ ...d, look: drawnLook(d.look, random) }));
              setDrawn(drawn + 1);
            }}
          >
            <Icon name="die" size={18} />
            {words.look.draw}
          </button>
          <button ref={face} type="button" className="fb-text-strong" onClick={onFace}>
            {words.look.more}
          </button>
        </div>
      </>,
    ],
    name: () => [
      words.name.asks,
      words.name.hint,
      <>
        {ideas(words.name.ideas, draft.name, (idea) => change((d) => ({ ...d, name: idea })))}
        <Line
          key="name"
          ref={line}
          id="bot-name"
          labelledBy="question"
          placeholder={words.name.other}
          value={draft.name}
          max={NAME_MAX}
          near={NAME_NEAR}
          wrong={says}
          fixed={sending}
          onChange={(value) => {
            typed();
            change((d) => ({ ...d, name: value }));
          }}
          onEnter={next}
        />
      </>,
    ],
    job: () => [
      words.job.asks(name),
      words.job.hint,
      <>
        {ideas(
          words.job.ideas.map((idea) => idea.name),
          draft.job,
          (idea) => change((d) => ({ ...d, job: idea })),
        )}
        <Line
          key="job"
          ref={line}
          id="bot-job"
          labelledBy="question"
          placeholder={words.job.other}
          value={draft.job}
          max={JOB_MAX}
          near={JOB_NEAR}
          wrong={says}
          hint={ideaOf(draft.job)?.does ?? ""}
          fixed={sending}
          onChange={(value) => {
            typed();
            change((d) => ({ ...d, job: value }));
          }}
          onEnter={next}
        />
      </>,
    ],
    folder: () => [
      words.folder.asks(name),
      words.folder.hint,
      <>
        <Picks
          labelledBy="question"
          value={draft.folder?.kind === "fresh" ? "fresh" : "existing"}
          picks={[
            { value: "fresh" as const, name: words.folder.fresh, says: <FolderTrail path={fresh} /> },
            ...(offers(state, "existingFolders") ? [{ value: "existing" as const, name: words.folder.existing, says: words.folder.existingHint }] : []),
          ]}
          onPick={(value) => change((d) => ({ ...d, folder: value === "fresh" ? { kind: "fresh" } : null }))}
        />
        {draft.folder?.kind === "fresh" ? (
          says !== null && <Wrong>{says}</Wrong>
        ) : (
          <>
            <FolderButton ref={folder} pick={draft.folder} fresh={null} label={words.folder.chosen(draft.folder === null ? words.folder.choose : spokenPath(draft.folder.path))} wrong={says} onChoose={() => !sending && onFolder()} />
            {says === null && <Touches folder={draft.folder} />}
          </>
        )}
      </>,
    ],
    rest: () => [
      words.rest.asks(name),
      offers(state, "editBots") ? words.rest.hint : words.look.hintAgain,
      <ul className="work-in-card">
        <WorkFolds state={state} work={draft} phrased open={part} onOpen={setPart} onChange={(work) => change((d) => ({ ...d, ...work }))} />
      </ul>,
    ],
  };
  const answers: Record<Answerable, () => ReactNode> = {
    look: () => lookInWords(draft.look),
    name: () => <Said>{displayName(tidy(draft.name))}</Said>,
    job: () => <Said>{displayName(tidy(draft.job))}</Said>,
    folder: () => <FolderTrail path={draft.folder === null || draft.folder.kind === "fresh" ? fresh : draft.folder.path} />,
  };
  const answered = (steps: readonly Answerable[]) =>
    steps.length > 0 && (
      <div className="answered" role="group" aria-label={words.answered}>
        {steps.map((step) => (
          <button
            key={step}
            type="button"
            className="answered-row"
            aria-disabled={sending || undefined}
            onClick={() => {
              if (sending) return;
              setPart(null);
              change((d) => reopen(d, step));
            }}
          >
            <span className="fb-text-hint">{words.parts[step]}</span>
            <b className="fb-text-strong wraps">{answers[step]()}</b>
            <Icon name="pencil" size={17} stroke={1.9} />
            <span className="visually-hidden">{words.change}</span>
          </button>
        ))}
      </div>
    );

  const [asks, hint, inside] = asked[at]();
  const done = STEPS.filter((s): s is Answerable => s !== "rest" && s !== at && draft.answered.includes(s));
  const left = stepsLeft(draft);
  const [called, does] = [displayName(tidy(draft.name)), displayName(tidy(draft.job))];
  return (
    <Page
      title={words.firstTitle}
      under={sending ? words.making : undefined}
      back={words.back}
      onBack={onBack}
      notice={notice}
      tint={`var(--fb-bot-${colorOf(draft.look)})`}
      focused={false}
      scroll={scroll}
      className={`make-page guided${at === "look" ? " face-stays" : ""}`}
    >
      <div className="make-columns">
        <BotOnTop
          look={draft.look}
          size={94}
          thinking={sending}
          typing={typing}
          drawn={drawn}
          name={
            <p className="bot-called fb-text-title wraps">
              {does !== "" && <Said>{does}</Said>} {called !== "" && <Said className={does === "" ? undefined : "beside fb-text-hint"}>{called}</Said>}
              {does + called === "" && "\u00a0"}
            </p>
          }
        />
        <div className="make-fields">
          {answered(done.filter((s) => STEPS.indexOf(s) < STEPS.indexOf(at)))}
          <section ref={card} className="letter card question-card" aria-labelledby="question">
            <h2 id="question" ref={question} tabIndex={-1} className="letter-question fb-text-question wraps">
              {asks}
            </h2>
            <p className="fb-text-body">{hint}</p>
            {inside}
            {at === "rest" && failed?.field === null && (
              <div className="not-made-here">
                <Wrong>{failed.says}</Wrong>
                <p className="fb-text-hint">{failed.what}</p>
              </div>
            )}
            {at === "rest" ? (
              <button type="button" className="enter fb-text-strong" aria-disabled={sending || undefined} onClick={() => !sending && make()}>
                {sending ? (
                  <>
                    <Dots />
                    {words.making}
                  </>
                ) : state.making?.status === "failed" ? (
                  words.again
                ) : (
                  words.rest.make(name)
                )}
              </button>
            ) : (
              <button type="button" className="enter fb-text-strong" onClick={next}>
                {words.goOn}
              </button>
            )}
          </section>
          {at !== "rest" && <p className="then fb-text-hint">{left.length > 0 ? words.then(words.list(left.map((step) => words.things[step]))) : words.thenOnlyCheck}</p>}
          {answered(done.filter((s) => STEPS.indexOf(s) > STEPS.indexOf(at)))}
        </div>
      </div>
    </Page>
  );
}

/** The open question whole on screen, or its start when it is taller than that. The bot stays over it while its face is chosen. */
function bringCard(box: HTMLElement | null, card: HTMLElement | null) {
  if (box === null || card === null) return;
  const [seen, own] = [box.getBoundingClientRect(), card.getBoundingClientRect()];
  const stays = box.closest(".face-stays") === null ? 0 : (box.querySelector<HTMLElement>(".bot-on-top")?.offsetHeight ?? 0);
  if (own.bottom > seen.bottom - EDGE || own.top < seen.top + stays) box.scrollTop += Math.min(own.bottom - seen.bottom + 44, own.top - seen.top - stays - 8);
}
