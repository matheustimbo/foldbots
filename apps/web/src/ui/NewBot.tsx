// The page that makes a bot: led by the hand for the first one of all, and all in sight from the second on.
import type { ReactNode } from "react";
import { fullOf } from "../core/bots.ts";
import { offers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Card } from "./Card.tsx";
import { GuidedBot } from "./GuidedBot.tsx";
import { Page } from "./Page.tsx";
import { QuickBot } from "./QuickBot.tsx";
import type { Route } from "./route.ts";

export interface NewBotProps {
  state: ClientState;
  /** The page has room for the list at its side. */
  beside: boolean;
  /** Its buttons are at the top, not at the foot. */
  side: boolean;
  /** The page of its own that the owner comes back from. */
  from: Extract<Route["at"], "botFace" | "botFolder"> | null;
  onBack: () => void;
  onFace: () => void;
  onFolder: () => void;
  notice: ReactNode;
}

export function NewBot(props: NewBotProps) {
  const { state, onBack, notice } = props;
  const { draft, making } = state;
  const full = making?.status === "sending" ? null : fullOf(state);
  if (full !== null) {
    const { says, what, remove, go } = t.newBot.limit[full];
    return (
      <Page title={t.newBot.title} back={t.newBot.back} onBack={onBack} notice={notice}>
        <div className="page-column page-cards">
          <Card icon="stop" head={t.newBot.limit.head} says={says}>
            <p className="fb-text-body">{offers(state, "removeBots") ? `${what} ${remove}` : what}</p>
            <button type="button" className="enter fb-text-strong" onClick={onBack}>
              {go}
            </button>
          </Card>
        </div>
      </Page>
    );
  }
  // It opens in a moment, or the bot was made and the page goes to it.
  if (draft === null) return <Page title={t.newBot.title} back={t.newBot.back} onBack={onBack} notice={notice} children={null} />;
  return draft.page === "guided" ? <GuidedBot {...props} draft={draft} /> : <QuickBot {...props} draft={draft} />;
}
