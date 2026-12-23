// What another device did, until the owner says that they know it: a device that came in, one that began an update, or bots
// put in folders of theirs. And how the owner's own update ended, until they read why. One at a time, in the order of `noticeQueue`, in a strip over the list, and over the conversation when that has the whole
// screen. That it was answered leaves every device, and cannot be taken back.
import type { BotId, ClientId } from "@foldbots/client-contract";
import { useEffect, useId, useMemo, useState } from "react";
import { authorOf } from "../core/devices.ts";
import { newcomers, type ClientState } from "../core/model.ts";
import { noticeQueue, ofAnother, type HeldNotice, type Notice } from "../core/notices.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { Dots } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { useStill } from "./still.ts";
import { displayName, isolate } from "./text.tsx";
import { cameInAt, noticedAt, useNow, versionDate } from "./time.ts";

export type FolderNotices = Extract<Notice, { kind: "folder" }>;

/** The bot of a notice as a face: of one that was removed the page holds no more than that. */
const faceOf = ({ bot, removed }: HeldNotice) => ({ ...bot, role: "", pinned: false, activity: removed ? ("paused" as const) : ("idle" as const) });

/** Who put a bot in a folder, and when. */
const leftBy = ({ at, deviceName }: HeldNotice["notice"], now: Date) => t.newcomer.by(cameInAt(at, now), isolate(displayName(deviceName) || t.devices.unnamed));

interface Told {
  readonly notice: Notice;
  /** Changes with what the strip is about. */
  readonly about: string;
  readonly label: string;
  readonly says: string;
  readonly under: string;
  readonly last: boolean;
}

/** The first of the line, and what is said of it. */
function useNotice(state: ClientState): Told | null {
  const now = useNow();
  const queue = useMemo(() => noticeQueue(state, newcomers(state)), [state]);
  const [notice] = queue;
  if (notice === undefined) return null;
  // One of an update that the service holds behind the one shown comes as that one goes.
  const total = queue.reduce((sum, n) => sum + (n.kind === "update" ? 1 + n.waiting : 1), 0);
  const last = total === 1;
  const count = last ? "" : `${t.newcomer.oneOf(total)} `;
  if (notice.kind === "ended") {
    const words = t.update.notice[notice.how];
    const { running, offer } = state.update.now ?? {};
    const hint = typeof words.hint === "string" ? words.hint : words.hint(running === undefined ? "" : versionDate(running.madeAt, now, offer?.madeAt));
    return { notice, about: notice.how, label: t.update.notice.label, says: words.says, under: `${count}${hint}`, last };
  }
  if (notice.kind === "update") {
    const { noticeId, deviceName, at } = notice.notice;
    return {
      notice,
      about: noticeId,
      label: t.update.notice.label,
      says: t.update.notice.began(isolate(displayName(deviceName) || t.devices.unnamed)),
      under: `${count}${noticedAt(at, now)}${notice.behindOwn ? `. ${t.folderNotice.onAnother}` : ""}`,
      last,
    };
  }
  if (notice.kind === "device") {
    const { clientId, name, addedAt } = notice.device;
    const author = authorOf(notice.device, state.devices ?? [], state.removed);
    const when = cameInAt(addedAt, now);
    return {
      notice,
      about: clientId,
      label: t.newcomer.label,
      says: t.newcomer.says(isolate(name)),
      under: `${count}${author === null || author === "removed" ? when : t.newcomer.by(when, isolate(author.name))}`,
      last,
    };
  }
  const { held, own } = notice;
  const [first] = held;
  const words = t.folderNotice;
  const alone = held.length === 1;
  const [bot, folder] = [isolate(first.bot.name), isolate(displayName(first.notice.folderName))];
  const names = alone ? "" : `${t.newBot.list(held.map((h) => isolate(h.bot.name)))}. `;
  const after = own ? `. ${words.onAnother}` : alone && first.removed ? `. ${words.gone}` : "";
  return {
    notice,
    about: held.map((h) => h.notice.noticeId).join(" "),
    label: words.label,
    says: !alone ? words.several(held.length) : first.removed ? words.worked(bot, folder) : words.works(bot, folder),
    under: `${count}${names}${leftBy(first.notice, now)}${after}`,
    last,
  };
}

export function Notices({ state, onUnknown, onNotMine, onUpdate }: { state: ClientState; /** The owner does not know the device. */ onUnknown: (clientId: ClientId) => void; /** Nor who put the bot there. */ onNotMine: () => void; /** They want to read why their update ended so. */ onUpdate: () => void }) {
  const client = useClient();
  const told = useNotice(state);
  const { ref, saw } = useStill(told?.about ?? null);
  if (told === null) return null;
  const { notice, label, says, under, last } = told;
  const mine = () => {
    // With no other notice the strip goes, and the focus with it.
    if (last) ref.current?.closest(".strip")?.parentElement?.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
    if (notice.kind === "device") client.noticeDevice(notice.device.clientId);
    else if (notice.kind === "update") client.dismissUpdateNotice(notice.notice.noticeId);
    else if (notice.kind === "folder") client.noticeBots(notice.held);
  };
  const notMine = () => {
    if (notice.kind === "device") onUnknown(notice.device.clientId);
    else if (notice.kind === "update") onUnknown(notice.notice.clientId);
    else onNotMine();
  };
  const ofUpdate = notice.kind === "update" || notice.kind === "ended";
  const canDismiss = notice.kind === "device" || (notice.kind === "update" && !notice.behindOwn) || (notice.kind === "folder" && !notice.own);
  const canDoubt = notice.kind === "device" || notice.kind === "update" || (notice.kind === "folder" && ofAnother(notice.held, state.clientId).length > 0);
  return (
    <section className={ofUpdate ? "strip strip-long" : "strip"} data-talk="channel" aria-label={label}>
      {notice.kind === "folder" && (
        <span className="strip-face">
          <Avatar bot={faceOf(notice.held[0])} size={36} />
        </span>
      )}
      <div className="strip-text">
        <b className="fb-text-strong wraps">{says}</b>
        <span className="fb-text-strip wraps">{under}</span>
      </div>
      <div ref={ref} className="strip-answers" onClickCapture={(e) => !saw(e) && e.stopPropagation()}>
        {canDismiss && (
          <button type="button" className="fb-text-hint-strong" onClick={mine}>
            {ofUpdate ? t.update.notice.mine : t.newcomer.mine}
          </button>
        )}
        {canDoubt && (
          <button type="button" className="fb-text-hint-strong" onClick={notMine}>
            {t.newcomer.notMine}
          </button>
        )}
        {notice.kind === "ended" && (
          <button type="button" className="fb-text-hint-strong" onClick={onUpdate}>
            {t.update.notice.why}
          </button>
        )}
      </div>
      {notice.kind === "folder" && <WaitingBehind key={told.about} state={state} held={notice.held} />}
    </section>
  );
}

/** Has the notices that wait behind these read, for as long as they are on screen. */
export function useBehind(held: readonly HeldNotice[]) {
  const client = useClient();
  const bots = held.map((h) => h.bot.botId).join(" ");
  useEffect(() => {
    if (bots === "") return;
    const releases = bots.split(" ").map((botId) => client.showNotices(botId as BotId));
    return () => {
      for (const release of releases) release();
    };
  }, [client, bots]);
}

/** Offers to show the notices that wait behind the ones shown. They are read as the owner asks. */
export function WaitingBehind({ state, held }: { state: ClientState; held: readonly HeldNotice[] }) {
  const now = useNow();
  const id = useId();
  const [open, setOpen] = useState(false);
  const more = held.filter((h) => h.notice.waiting > 0);
  useBehind(open ? more : []);
  if (more.length === 0) return null;
  const isReading = [...state.pending.values()].some((c) => c.type === "readFolderNotices");
  return (
    <div className="waiting-behind">
      <button type="button" className="link fb-text-hint-strong" aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen(!open)}>
        {t.folderNotice.waiting(more.reduce((sum, h) => sum + h.notice.waiting, 0))}
      </button>
      {open && (
        <ul id={id} className="fb-text-strip">
          {more.flatMap(({ bot, behind }) =>
            (behind ?? []).map((notice) => (
              <li key={notice.noticeId} className="wraps">
                {t.folderNotice.waits(isolate(bot.name), isolate(displayName(notice.folderName)), leftBy(notice, now))}
              </li>
            )),
          )}
          {isReading && (
            <li>
              <Dots />
              <span className="visually-hidden">{t.folderNotice.reading}</span>
            </li>
          )}
        </ul>
      )}
    </div>
  );
}

/** The same, read aloud. Not every screen reader reads what a region brings as it comes, so this one is there before, empty. `shown`: the strip is on screen. */
export function NoticesAloud({ state, shown }: { state: ClientState; shown: boolean }) {
  const told = useNotice(state);
  const [there, setThere] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() => setThere(true));
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <p className="visually-hidden" role="status" data-aloud="newcomer">
      {there && shown && told !== null && `${told.says}. ${told.under}`}
    </p>
  );
}
