// The owner does not know who put a bot in a folder of theirs: what to do, in order. The notice stays until they say it is solved.
import type { ChannelId, ClientId } from "@foldbots/client-contract";
import type { ReactNode } from "react";
import { mayPause } from "../core/edit-bot.ts";
import { botById, type ClientState } from "../core/model.ts";
import { ofAnother, type HeldNotice } from "../core/notices.ts";
import { t } from "../i18n/index.ts";
import { Card, Dots } from "./Card.tsx";
import { channelOfBot } from "./channels.ts";
import { useClient } from "./client-context.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { WaitingBehind, useBehind, type FolderNotices } from "./Notices.tsx";
import { Page } from "./Page.tsx";
import { Plate } from "./Settings.tsx";
import { useStill } from "./still.ts";
import { displayName, isolate } from "./text.tsx";
import { onDayAt, useNow } from "./time.ts";

export interface NotMineProps {
  state: ClientState;
  notices: FolderNotices;
  /** The service was asked to dismiss them, and did not answer yet. */
  solving: boolean;
  onSolved: (held: readonly HeldNotice[]) => void;
  onBack: () => void;
  onDevice: (clientId: ClientId) => void;
  onTalk: (channelId: ChannelId) => void;
  notice: ReactNode;
}

export function NotMine({ state, notices: { held: all, own }, solving, onSolved, onBack, onDevice, onTalk, notice }: NotMineProps) {
  const client = useClient();
  const now = useNow();
  // What this device did itself is no news: the page is about what another did after that, once it is read.
  const others = ofAnother(all, state.clientId);
  const held = others.length > 0 ? others : all;
  const { ref, saw } = useStill(held.map((h) => h.notice.noticeId).join(" "));
  useBehind(own ? all : []);
  const words = t.folderNotice.page;
  const [first = all[0]] = held;
  const alone = held.length === 1;
  const { clientId, deviceName, folderName, at } = first.notice;
  const device = isolate(displayName(deviceName) || t.devices.unnamed);
  const [bot, folder] = [isolate(first.bot.name), isolate(displayName(folderName))];
  const says = !alone ? words.several(held.length) : first.removed ? words.worked(bot, folder) : words.works(bot, folder);
  const isIn = state.devices?.some((d) => d.clientId === clientId) === true;
  const there = held.flatMap(({ bot: { botId } }) => botById(state, botId) ?? []);
  const [one] = there;
  const awake = there.filter((b) => b.paused !== true);
  const pauses = t.pauseThem;
  /** `leads`: it goes to another page. */
  const row = (key: string, icon: IconName, name: string, hint: string, onPress: (() => void) | null, leads = true) => (
    <li key={key}>
      {onPress === null ? (
        <div className="row fold fold-done">
          <Inside icon={icon} name={name} hint={hint} />
          <Icon name="check" size={19} stroke={2.4} className="setting-arrow" />
        </div>
      ) : (
        <button type="button" className="row fold" onClick={onPress}>
          <Inside icon={icon} name={name} hint={hint} />
          {leads && <Icon name="chevronRight" size={18} stroke={2.2} className="setting-arrow" />}
        </button>
      )}
    </li>
  );
  return (
    <Page
      title={t.folderNotice.label}
      back={words.back}
      onBack={onBack}
      notice={notice}
      className="not-mine"
      foot={
        own ? (
          <p className="missing fb-text-hint">{t.folderNotice.onAnother}</p>
        ) : (
          <button
            ref={ref}
            type="button"
            className="main-button fb-text-strong"
            aria-disabled={solving || undefined}
            onClick={(e) => !solving && saw(e) && onSolved(held)}
          >
            {solving && <Dots />}
            {words.solved}
          </button>
        )
      }
    >
      <div className="page-column">
        <div className="page-cards">
          <Card icon="stop" head={words.head} says={says} wrong>
            <p className="fb-text-body wraps">{words.by(device, onDayAt(at, now))}</p>
            <WaitingBehind state={state} held={all} />
          </Card>
        </div>
        <ul className="rows">
          {isIn
            ? row("device", "phone", words.removeDevice, words.stopsAtOnce(device), () => onDevice(clientId))
            : row("device", "phone", words.deviceLeft(device), words.cannotEnter, null)}
          {mayPause(state) &&
            one !== undefined &&
            (awake.length === 0
              ? row("pause", "pause", there.length > 1 ? pauses.allPaused : pauses.onePaused(isolate(one.name)), pauses.then, null)
              : row("pause", "pause", there.length > 1 ? pauses.all(there.length) : pauses.one(isolate(one.name)), pauses.says, () => awake.forEach((b) => client.setPaused(b.botId, true)), false))}
          {held.map(({ bot: { botId, name }, notice: { folderName: worksIn }, removed }) => {
            const talk = channelOfBot(state, botId);
            if (removed) return row(botId, "bin", words.botLeft(isolate(name)), words.stayed, null);
            return talk === undefined ? null : row(botId, "talk", alone ? words.read : words.readOf(isolate(name)), alone ? words.inTalk(isolate(name)) : isolate(displayName(worksIn)), () => onTalk(talk.channelId));
          })}
        </ul>
        <p className="folder-foot fb-text-hint">{words.look}</p>
        <p className="folder-foot fb-text-hint">{words.stolen}</p>
      </div>
    </Page>
  );
}

const Inside = ({ icon, name, hint }: { icon: IconName; name: string; hint: string }) => (
  <>
    <span className="row-face">
      <Plate icon={icon} />
    </span>
    <span className="row-text">
      <span className="fb-text-strong wraps">{name}</span>
      {hint !== "" && <span className="row-hint fb-text-hint wraps">{hint}</span>}
    </span>
  </>
);
