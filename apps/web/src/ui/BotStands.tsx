// What stands in a bot's conversation while it does nothing: over the field, that it is paused; in the log, that its folder is
// gone, or that it gave no sign.
import type { Bot, FolderPath } from "@foldbots/client-contract";
import { t } from "../i18n/index.ts";
import { Card } from "./Card.tsx";
import { FolderTrail } from "./FolderPath.tsx";
import { isolate } from "./text.tsx";

/** `full`: no more messages wait. `paused`: the owner can end that here. */
export function Held({ full, paused, onResume }: { full: boolean; paused: boolean; onResume: () => void }) {
  return (
    <div className="held fb-text-hint">
      <span role="status">{!paused ? t.held.fullAndAway : full ? t.held.full : t.held.paused}</span>
      {paused && (
        <button type="button" className="fb-text-strong" onClick={onResume}>
          {t.editBot.resume.name}
        </button>
      )}
    </div>
  );
}

/** `path`: null until the service says it. `onChoose`: null where a bot cannot change its folder. */
export function NoFolder({ bot, path, onChoose }: { bot: Bot; path: FolderPath | null; onChoose: (() => void) | null }) {
  const words = t.noFolder;
  const name = isolate(bot.name);
  return (
    <Card icon="folder" head={words.head} says={words.says(name)} wrong className="no-folder">
      <p className="fb-text-body wraps">
        {words.was} {path !== null && <FolderTrail path={path} />} {words.gone}
      </p>
      <p className="fb-text-body wraps">{words.then(name)}</p>
      {onChoose !== null && (
        <button type="button" className="enter fb-text-strong" onClick={onChoose}>
          {words.choose}
        </button>
      )}
    </Card>
  );
}

export function Silent({ bot }: { bot: Bot }) {
  const words = t.silent;
  const name = isolate(bot.name);
  return (
    <Card icon="clock" head={words.head} says={words.says(name)}>
      <p className="fb-text-body">{words.why}</p>
      <ol className="steps fb-text-body">
        {words.steps(name).map((step) => (
          <li key={step} className="wraps">
            {step}
          </li>
        ))}
      </ol>
    </Card>
  );
}
