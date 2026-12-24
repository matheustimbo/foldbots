// Beside the list, with no conversation open: who needs the owner stands there, and opens theirs.
import type { Bot, ChannelId } from "@foldbots/client-contract";
import type { ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { groupsOf, namesOf } from "./groups.ts";
import { Said, calledBy, isolate, spokenName } from "./text.tsx";

/** With nobody waiting, this many bots stand there. */
const FREE = 3;

export function EmptySide({ state, size, onOpen }: { state: ClientState; /** Of each bot, in px. */ size: number; onOpen: (channelId: ChannelId) => void }) {
  const { waiting, working, talks } = groupsOf(state);
  // A bot that asks in two channels stands once.
  const rows = waiting.length > 0 ? waiting : talks.flatMap(({ bot, channel, removed }) => (bot === undefined || removed === true ? [] : [{ bot, channel }])).slice(0, FREE);
  const standing = [...new Map([...rows].reverse().map((row) => [row.bot.botId, row] as const)).values()].reverse();
  const n = waiting.length === 0 ? 0 : standing.length;
  const names = (bots: readonly Bot[]) => namesOf(bots.map((bot) => isolate(calledBy(bot))));
  const atWork = working.map((row) => row.bot);
  return (
    <section className="empty-side" aria-label={t.empty.label}>
      {standing.length > 0 && (
        <ul className="standing">
          {standing.map(({ bot, channel }) => (
            <li key={bot.botId}>
              <button type="button" className="standing-bot" aria-label={t.empty.open(spokenName(bot))} onClick={() => onOpen(channel.channelId)}>
                <Avatar bot={bot} size={size} />
                <Said className="standing-name fb-text-situation" aria-hidden="true">
                  {calledBy(bot)}
                </Said>
              </button>
            </li>
          ))}
        </ul>
      )}
      <h2 className="fb-text-empty-side wraps">{n === 0 ? t.home.noneWaiting : t.empty.waiting(names(standing.map((row) => row.bot)), n)}</h2>
      <p className="fb-text-hint wraps">{n === 0 ? t.empty.choose : t.empty.chooseWaiting(n)}</p>
      {atWork.length > 0 && <p className="fb-text-hint wraps">{t.empty.working(names(atWork), atWork.length)}</p>}
      <p className="empty-side-keys fb-text-aside">{t.empty.keys}</p>
    </section>
  );
}
