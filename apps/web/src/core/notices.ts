// The notices that a device put a bot in a folder that already existed. Pure: the state in, what the owner is to be told out.
import type { Bot, BotFace, BotId, ClientId, Device, FolderNotice, FolderNoticeId, RemovedBot, UpdateNotice } from "@foldbots/client-contract";
import type { ClientState } from "./model.ts";
import { isChanging, ofOther, ownEnd, shownNotice } from "./update.ts";

/** The oldest notice of a bot that was not dismissed. */
export interface HeldNotice {
  readonly bot: BotFace;
  /** The bot is no longer in the space. */
  readonly removed: boolean;
  readonly notice: FolderNotice;
  /** Those that wait behind it, oldest first. Null until this client read them as they are now. */
  readonly behind: readonly FolderNotice[] | null;
}

/** What a client reads of a bot's notices, and which ones it asked about. */
export interface NoticesRead {
  /** `noticeKey` of the notice shown when they were asked for. */
  readonly asked: string;
  /** Null until they are read, and when the service refused. */
  readonly notices: readonly FolderNotice[] | null;
}

/** Changes whenever the one shown, or how many wait behind it, does. */
export const noticeKey = ({ noticeId, waiting }: FolderNotice): string => `${waiting} ${noticeId}`;

const faceOf = ({ botId, name, job, look }: Bot | RemovedBot): BotFace => ({ botId, name, look, ...(job === undefined ? {} : { job }) });

/**
 * The notices this device shows, once for each bot, the oldest first. The device that left one cannot dismiss it, and
 * shows it only while others wait behind it, which another device can have left.
 */
export function folderNotices(state: ClientState): readonly HeldNotice[] {
  const held = new Map<BotId, { readonly bot: BotFace; readonly removed: boolean; readonly notice: FolderNotice }>();
  for (const { bot, notice } of state.removedNotices) held.set(bot.botId, { bot, removed: true, notice });
  for (const [bots, removed] of [
    [state.bots, false],
    [state.removedBots ?? [], true],
  ] as const) {
    for (const bot of bots) if (bot.folderNotice !== undefined) held.set(bot.botId, { bot: faceOf(bot), removed, notice: bot.folderNotice });
  }
  return [...held.values()]
    .filter(({ notice }) => notice.clientId !== state.clientId || notice.waiting > 0)
    .map((each) => ({ ...each, behind: behind(state, each.bot.botId, each.notice) }))
    .sort((a, b) => Date.parse(a.notice.at) - Date.parse(b.notice.at));
}

function behind(state: ClientState, botId: BotId, notice: FolderNotice): readonly FolderNotice[] | null {
  const read = state.folderNotices.get(botId)?.notices;
  const first = read?.[0];
  return read != null && first !== undefined && noticeKey(first) === noticeKey(notice) ? read.slice(1) : null;
}

/** One thing to tell the owner: a device that came in or began an update, how their own update ended, or the bots that one device put in folders of theirs. */
export type Notice =
  | { readonly kind: "device"; readonly device: Device }
  | {
      readonly kind: "update";
      readonly notice: UpdateNotice;
      /** One of this device goes before it, so another one dismisses them. */
      readonly behindOwn: boolean;
      /** How many more the service holds behind it. */
      readonly waiting: number;
    }
  /** The update that this device began, and why the page of updates has more to say. */
  | { readonly kind: "ended"; readonly how: "failed" | "wentBack" }
  | {
      readonly kind: "folder";
      /** One of the same device each, the oldest first, and never none. */
      readonly held: readonly [HeldNotice, ...HeldNotice[]];
      /** This device left them, so another one dismisses them. */
      readonly own: boolean;
    };

/**
 * One queue. A device that came in, or that began an update, goes first: it can be the owner's only alarm, and nothing may
 * hold it back. Then how the owner's own update ended, and the folders, those that one device left as one, at the place of
 * its oldest. What this device cannot dismiss goes last, or it would hold back the rest until another device does. In each
 * of them, from the oldest to the newest. While the service changes its version nothing can be answered, and there is none.
 */
export function noticeQueue(state: ClientState, newcomers: readonly Device[]): readonly Notice[] {
  if (isChanging(state)) return [];
  const sent = new Set<FolderNoticeId>([...state.pending.values()].flatMap((c) => (c.type === "noticeBots" ? c.notices.map((n) => n.noticeId) : [])));
  const byDevice = new Map<string, [HeldNotice, ...HeldNotice[]]>();
  for (const held of folderNotices(state)) {
    if (sent.has(held.notice.noticeId)) continue;
    const group = byDevice.get(held.notice.clientId);
    if (group === undefined) byDevice.set(held.notice.clientId, [held]);
    else group.push(held);
  }
  const folders = [...byDevice].map(([clientId, held]) => ({ kind: "folder" as const, held, own: clientId === state.clientId }));
  const update = updateNotice(state);
  const alarms = [
    ...newcomers.map((device) => ({ at: Date.parse(device.addedAt), notice: { kind: "device" as const, device } })),
    ...(update === null || update.behindOwn ? [] : [{ at: Date.parse(update.notice.at), notice: update }]),
  ].toSorted((a, b) => a.at - b.at);
  const how = ownEnd(state.update);
  return [
    ...alarms.map((a) => a.notice),
    ...(how === null ? [] : [{ kind: "ended" as const, how }]),
    ...folders.filter((f) => !f.own),
    ...(update?.behindOwn === true ? [update] : []),
    ...folders.filter((f) => f.own),
  ];
}

/** The notice of an update that this device shows, unless the owner just dismissed it here. */
function updateNotice(state: ClientState): Extract<Notice, { kind: "update" }> | null {
  const shown = shownNotice(state);
  if (shown === null || [...state.pending.values()].some((c) => c.type === "dismissUpdateNotice" && c.noticeId === shown.notice.noticeId)) return null;
  const notice = ofOther(shown, state.clientId);
  return notice && { kind: "update", notice, behindOwn: shown.own, waiting: notice.waiting };
}

/** The first notice of each of these bots that this device did not leave, as far as it was read. */
export const ofAnother = (held: readonly HeldNotice[], clientId: ClientId | null): readonly HeldNotice[] =>
  held.flatMap((each) => {
    const notice = [each.notice, ...(each.behind ?? [])].find((n) => n.clientId !== clientId);
    return notice === undefined ? [] : [{ ...each, notice }];
  });
