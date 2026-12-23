// Before there is a bot, and when there is one with nothing said to it yet: the cards of an empty home, and the
// moment a bot arrives.
import type { Bot, FolderPath } from "@foldbots/client-contract";
import { Foldie } from "@foldbots/foldies";
import type { CSSProperties } from "react";
import { BOTS_FOLDER, FIRST_LOOK, spokenInDraft, stepsLeft, type BotDraft } from "../core/bots.ts";
import { namesIn } from "../core/folders.ts";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Card } from "./Card.tsx";
import { lookOf } from "./face.ts";
import { FolderTrail } from "./FolderPath.tsx";
import { ideaOf } from "./making.ts";
import { Said, displayName, isolate } from "./text.tsx";

const Waiting = ({ draft, size }: { draft: BotDraft | null; size: number }) => (
  <span className="bot-waits">
    <Foldie className="avatar" style={{ "--avatar-size": `${size}px` } as CSSProperties} look={lookOf(draft?.look ?? FIRST_LOOK)} state="idle" name="" size={size} decorative />
  </span>
);

export interface NoBotYetProps {
  state: ClientState;
  onMake: () => void;
  /** Forgets what was filled in. */
  onAgain: () => void;
}

/** The home of an owner with no bot here. */
export const NoBotYet = (props: NoBotYetProps) => (
  <div className="no-bot-here" data-talk="channel">
    <NoBotCard {...props} />
  </div>
);

function NoBotCard({ state, onMake, onAgain }: NoBotYetProps) {
  const words = t.newBot.first;
  const start = (says: string) => (
    <button type="button" className="enter fb-text-strong" onClick={onMake}>
      {says}
    </button>
  );
  if (state.making?.status === "sending") {
    const { head, says, what, follow } = t.newBot.onItsWay;
    const spoken = state.draft === null ? null : spokenInDraft(state.draft);
    return (
      <Card icon="bot" head={head} says={says(spoken === null ? null : isolate(displayName(spoken)))} className="no-bot">
        <Waiting draft={state.draft} size={72} />
        <p className="fb-text-body">{what}</p>
        {start(follow)}
      </Card>
    );
  }
  if (state.hadBots !== false) {
    const { head, says, what, start: make } = t.newBot.emptySpace;
    return (
      <Card icon="bot" head={head} says={says} className="no-bot">
        <p className="fb-text-body">{what}</p>
        {start(make)}
      </Card>
    );
  }
  const { draft } = state;
  if (draft?.touched !== true) {
    return (
      <Card icon="bot" head={words.head} says={words.says} className="no-bot">
        <Waiting draft={null} size={96} />
        <p className="fb-text-body">{words.what}</p>
        {start(words.start)}
      </Card>
    );
  }
  const spoken = spokenInDraft(draft);
  const { things, list } = t.newBot;
  const left = stepsLeft(draft);
  const missing = draft.at === "rest" || draft.answered.includes(draft.at) ? left : [draft.at, ...left];
  return (
    <Card icon="bot" head={words.head} says={words.waits(spoken === null ? null : isolate(displayName(spoken)))} className="no-bot">
      <Waiting draft={draft} size={72} />
      <p className="fb-text-body">{missing.length === 0 ? words.onlyToCheck : words.missing(list(missing.map((step) => things[step])), missing.length)}</p>
      {start(words.goOn)}
      <button type="button" className="quiet-button fb-text-strong" onClick={onAgain}>
        {words.again}
      </button>
    </Card>
  );
}

/** The first things to ask a bot, after what it does and where it works. */
function requestsFor(bot: Bot, folder: FolderPath | null): readonly string[] {
  const { requests, whatIsThere } = t.newBot.arrived;
  const own = ideaOf(bot.job ?? "")?.requests ?? requests;
  return folder === null || namesIn(folder)[0] === BOTS_FOLDER ? own : [whatIsThere, ...own.slice(0, 2)];
}

const Happy = ({ bot, size }: { bot: Bot; size: number }) => (
  <Foldie className="avatar" style={{ "--avatar-size": `${size}px` } as CSSProperties} look={lookOf(bot.look)} state="done" name={bot.name} size={size} decorative />
);

/** A conversation with nothing in it. `first`: the bot is the only one the owner ever had. `folder`: where it works, when this page made it. */
export function Arrived({ bot, first, folder, text, onTake }: { bot: Bot; first: boolean; folder: FolderPath | null; /** What is in the field. */ text: string; onTake: (request: string) => void }) {
  const words = t.newBot.arrived;
  if (!first) {
    return (
      <div className="arrived">
        <Happy bot={bot} size={76} />
        <b className="fb-text-title wraps">
          <Said>{bot.job ?? bot.name}</Said>
        </b>
        <p className="fb-text-body wraps">
          {folder !== null && (
            <>
              {words.worksIn(isolate(bot.name))} <FolderTrail path={folder} />.{" "}
            </>
          )}
          {words.askFirst}
        </p>
      </div>
    );
  }
  return (
    <div className="arrived">
      <Happy bot={bot} size={96} />
      <b className="fb-text-title wraps">{words.says(isolate(bot.name))}</b>
      <p className="fb-text-body">{words.hint}</p>
      <div className="first-requests" role="group" aria-label={words.ideas}>
        {requestsFor(bot, folder).map((request) => (
          <button key={request} type="button" className="fb-text-strong" aria-pressed={text === request} onClick={() => onTake(request)}>
            {request}
          </button>
        ))}
      </div>
    </div>
  );
}
