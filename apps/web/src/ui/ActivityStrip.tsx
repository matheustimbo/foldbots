// The home's activity strip, above the search: the faces of the bots at work and one phrase. The
// stack names each bot and its state for assistive technology; the phrase says the same to the eye.
import { FoldieStack } from "@foldbots/foldies";
import type { BotProfile } from "../core/gaps.ts";
import { pendingAuthorizations, type ClientState } from "../core/state.ts";
import { t } from "../i18n/index.ts";
import { faceOf, lookOf } from "./face.ts";
import { isolate } from "./text.tsx";

const waits = (bot: BotProfile) => bot.activity === "awaitingApproval" || bot.activity === "asking";

/** Who waits for the owner first, the oldest request at the left, then who works. */
function atWork(state: ClientState): { waiting: BotProfile[]; working: BotProfile[] } {
  const asked = new Map<BotProfile, bigint>();
  for (const bot of state.bots) {
    const first = pendingAuthorizations(state, bot.botId)[0];
    if (first !== undefined || waits(bot)) asked.set(bot, first?.seq ?? state.seq + 1n);
  }
  const waiting = [...asked].sort(([, a], [, b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([bot]) => bot);
  return { waiting, working: state.bots.filter((bot) => bot.activity === "working" && !asked.has(bot)) };
}

export function ActivityStrip({ state }: { state: ClientState }) {
  const { waiting, working } = atWork(state);
  const shown = [...waiting, ...working];
  const first = waiting[0];
  if (shown.length === 0) return null;
  return (
    <div className="activity-strip">
      <FoldieStack
        bots={shown.map((bot) => ({ id: bot.botId, name: bot.name, look: lookOf(bot.botId, bot.color), state: faceOf[bot.activity] }))}
        background="var(--strip-surface)"
      />
      <span className="activity-phrase ellipsis" aria-hidden="true">
        {first ? t.home.activity.waits(isolate(first.name)) : t.home.activity.work(working.map((bot) => isolate(bot.name)))}
      </span>
    </div>
  );
}
