// The client rules of the stream, as a client applies them, over the generated TypeScript. The
// rules are written on EventEnvelope in crates/client-contract/src/event.rs, on the events and
// replies they name, and the replayed state on crates/client-contract/src/bin/client-contract/
// sequences.rs. replay.mjs runs the recorded sequences through `replay`.

import {
  GIVE_UP_AFTER_MAX_MS,
  GIVE_UP_AFTER_MS,
  PING_AFTER_MS,
  decodeCommandEnvelope,
  decodeServiceFrame,
  encodeBotActivity,
  encodeCommandRejection,
  encodeDevice,
  encodeFailureReason,
  encodeMessageState,
  encodeNeedsComputer,
  encodeRequestKind,
  encodeUpdatePhase,
  encodeUpdateProblem,
  encodeUpdateResult,
  type Channel,
  type Device,
  type DeviceLinkEnding,
  type EndedRequest,
  type Event,
  type FailureReason,
  type FolderNotice,
  type Message,
  type RemovedBot,
  type RequestPlace,
  type RequestSummary,
  type Update,
  type UpdateDevice,
  type UpdateRun,
} from "../src/index.ts";

interface HeldMessage {
  messageId: string;
  text: string;
  state: string;
  failure: string | null;
}

interface AskedLine {
  requestId: string;
  kind: string | null;
  place: RequestPlace | null;
}
type EndedLine = AskedLine & { resolution: string };

interface HeldChannel {
  unread: number;
  readUpTo: string | null;
  lastMessageId: string | null;
  /** The history the client holds, oldest first. Null until a page arrives. */
  page: HeldMessage[] | null;
  /** The requests that no longer wait, the one opened first first. Null until a page arrives. */
  ended: EndedLine[] | null;
}

interface RemovedLine {
  botId: string;
  channelId: string;
  /** The last name of the folder its notice is about. */
  notice: string | null;
  /** The history of its conversation, as a channel's. */
  page: HeldMessage[] | null;
}

interface NoticeLine {
  noticeId: string;
  /** The last name of the folder. */
  folder: string;
  waiting: number;
  /** The folders of those that wait. Null until the client reads them, and once the notice or the count is another. */
  behind: string[] | null;
}

/** The notices the client was told of, by the id of their bot. */
interface Notices {
  live: Map<string, FolderNotice>;
  removed: Map<string, FolderNotice>;
  /** Of removed bots, told of apart from them. */
  apart: Map<string, FolderNotice>;
  /** All of a bot, as the client last read them. */
  all: Map<string, readonly FolderNotice[]>;
}

/** Null in place of one is somebody at the computer. */
interface DeviceLine {
  name: string;
  /** It is this client's. */
  own: boolean;
}

interface RunLine {
  runId: string;
  by: DeviceLine | null;
  at: string;
}

interface UpdateLine {
  /** The version that runs. */
  version: string;
  /** Another version ran when the page read its first state. */
  newPage: boolean;
  phase: string;
  since: string;
  run: RunLine | null;
  look: "answered" | "failed" | null;
  offer: { offerId: string; needsComputer: string | null } | null;
  /** The last one that was not left. `ended` holds its problem after a space. */
  last: { run: RunLine; ended: string } | null;
  left: { run: RunLine; by: DeviceLine | null } | null;
  notice: { noticeId: string; device: string; waiting: number } | null;
}

/** What the client holds of an update. A lost connection leaves it as it is. */
interface HeldUpdate {
  first: string | undefined;
  now: Update | undefined;
}

/** The channels whose page of ended requests says that older ones exist. */
type OlderEnded = Set<string>;

export interface ReplayState {
  clientId: string | null;
  /** The last `seq` applied, as a decimal string. */
  position: string;
  /** Events ignored because their `seq` was at or below the position. */
  ignored: number;
  /** The reads the client owes after a lost event, sorted. */
  stale: string[];
  bots: Record<string, string>;
  channels: Record<string, HeldChannel>;
  requests: (AskedLine & { detail: string | null })[];
  /** Null while no service said. */
  spaceFull: boolean | null;
  liveness: { pings: number; givenUp: number };
  away: { since: string; dismissed: boolean } | null;
  /** The owner's devices, as written on the wire. Null while no service said. */
  devices: unknown[] | null;
  /** How each link this client made stands, by its id: `open`, how it ended, or `over`. */
  links: Record<string, string>;
  /** The one removed first first. Null while no service said. */
  removedBots: RemovedLine[] | null;
  /** The notices the client shows, by the id of their bot. */
  notices: Record<string, NoticeLine>;
  /** Null while no service said. */
  update: UpdateLine | null;
  /** The ids of what a command made, by the command's. */
  made: Record<string, string>;
  /** The outcome of each command, by its id. */
  commands: Record<string, string>;
}

const failureOf = (reason: FailureReason | undefined): string | null => (reason === undefined ? null : encodeFailureReason(reason));
const held = (m: Message): HeldMessage => ({ messageId: m.messageId, text: m.text, state: encodeMessageState(m.state), failure: failureOf(m.failure) });
const asked = (r: RequestSummary): AskedLine => ({
  requestId: r.requestId,
  kind: r.kind === undefined ? null : encodeRequestKind(r.kind),
  place: r.place ?? null,
});
const resolutionOf = ({ resolution }: Pick<EndedRequest, "resolution">): string =>
  resolution.by === "$unknown" ? String(resolution.raw.by) : resolution.by;
const ended = (e: EndedRequest): EndedLine => ({ ...asked(e.request), resolution: resolutionOf(e) });
/** `items` with an older page in front of its anchor, or as they are when the anchor is gone. */
const inFront = <T>(items: T[] | null, page: T[], isAnchor: (item: T) => boolean): T[] | null => {
  const at = items?.findIndex(isAnchor) ?? -1;
  return items && at >= 0 ? [...page, ...items.slice(at)] : items;
};
const endingOf = (ending: DeviceLinkEnding): string =>
  ending.how === "$unknown" ? String(ending.raw.how) : ending.how === "used" ? `used ${ending.clientId}` : ending.how;
const devicesOf = (devices: readonly Device[] | undefined): unknown[] | null => devices?.map(encodeDevice) ?? null;
const channelOf = (c: Channel, now?: HeldChannel): HeldChannel => ({
  unread: c.unread,
  readUpTo: c.readUpTo,
  lastMessageId: c.lastMessage?.messageId ?? null,
  page: now?.page ?? null,
  ended: now?.ended ?? null,
});
const removedOf = (b: RemovedBot, page: HeldMessage[] | null = null): RemovedLine => ({
  botId: b.botId,
  channelId: b.channelId,
  notice: b.folderNotice?.folderName ?? null,
  page,
});
const setNotice = (notices: Map<string, FolderNotice>, { botId, folderNotice }: Pick<RemovedBot, "botId" | "folderNotice">): void => {
  if (folderNotice) notices.set(botId, folderNotice);
  else notices.delete(botId);
};
const noticesOf = (bots: readonly Pick<RemovedBot, "botId" | "folderNotice">[] = []): Map<string, FolderNotice> => {
  const notices = new Map<string, FolderNotice>();
  for (const bot of bots) setNotice(notices, bot);
  return notices;
};
const setUpdate = (held: HeldUpdate, update: Update | undefined): void => {
  held.first ??= update?.running.versionId;
  held.now = update;
};
const updateOf = ({ first, now }: HeldUpdate, me: string | null): UpdateLine | null => {
  if (now === undefined) return null;
  const { running, run, look, offer, last, left } = now;
  const deviceOf = (by: UpdateDevice | undefined): DeviceLine | null => (by === undefined ? null : { name: by.deviceName, own: by.clientId === me });
  const runOf = ({ runId, by, at }: UpdateRun): RunLine => ({ runId, by: deviceOf(by), at });
  const notice = now.notices.find((n) => n.clientId !== me);
  return {
    version: running.versionId,
    newPage: running.versionId !== first,
    phase: encodeUpdatePhase(now.phase),
    since: now.since,
    run: run === undefined ? null : runOf(run),
    look: look === undefined ? null : look.failed ? "failed" : "answered",
    offer: offer === undefined ? null : { offerId: offer.offerId, needsComputer: offer.needsComputer === undefined ? null : encodeNeedsComputer(offer.needsComputer) },
    last:
      last === undefined
        ? null
        : { run: runOf(last.run), ended: [encodeUpdateResult(last.result), ...(last.problem === undefined ? [] : [encodeUpdateProblem(last.problem)])].join(" ") },
    left: left === undefined ? null : { run: runOf(left.run), by: deviceOf(left.by) },
    notice: notice === undefined ? null : { noticeId: notice.noticeId, device: notice.deviceName, waiting: notice.waiting },
  };
};
const codePoints = (s: string): number => [...s].length;

export function replay(steps: readonly unknown[]): ReplayState {
  let position: bigint | null = null;
  const state: ReplayState = {
    clientId: null,
    position: "",
    ignored: 0,
    stale: [],
    bots: {},
    channels: {},
    requests: [],
    spaceFull: null,
    liveness: { pings: 0, givenUp: 0 },
    away: null,
    devices: null,
    links: {},
    removedBots: null,
    notices: {},
    update: null,
    made: {},
    commands: {},
  };
  // When each request was opened, for the order of those that ended. The recordings write every
  // time in one form, so their order is the text's.
  const openedAt = new Map<string, string>();
  // How long the client heard nothing on the connection it has: since the last frame, or since
  // the ping when one waits.
  let connected = false;
  let pinged = false;
  let quiet = 0;
  // How long it waits after a ping: longer on connections after one it gave up.
  let patience = GIVE_UP_AFTER_MS;
  const stale = new Set<string>();
  const olderEnded: OlderEnded = new Set();
  const update: HeldUpdate = { first: undefined, now: undefined };
  const notices: Notices = { live: new Map(), removed: new Map(), apart: new Map(), all: new Map() };
  // What the next `readRemovedBotNotices` sends as `before`, and none when there is no more to read,
  // with the pages asked since the last state.
  let noticesBefore: string | undefined;
  const noticePages = new Set<string>();
  // The `before` of each page asked, by command id, null for the newest one: the newest page replaces what the client holds; an older one goes in front of its anchor, or is dropped
  // when the client no longer holds the anchor.
  const anchors = new Map<string, string | null>();

  for (const raw of steps) {
    const step = raw as { step: string; envelope?: unknown; ms?: number };
    if (step.step === "send") {
      const { commandId, command } = decodeCommandEnvelope(JSON.stringify(step.envelope));
      if (command.type === "readMessages" || command.type === "readEndedRequests" || command.type === "readRemovedBots")
        anchors.set(commandId, command.before ?? null);
      if (command.type === "readRemovedBotNotices") {
        if (command.before === undefined || command.before !== noticesBefore)
          throw new Error(`${commandId} asks before ${command.before}, and the rules say ${noticesBefore}`);
        noticePages.add(commandId);
      }
      continue;
    }
    if (step.step === "holds") continue; // replay.mjs checks it
    if (step.step === "silence") {
      if (!connected) continue;
      quiet += step.ms ?? NaN;
      if (!pinged && quiet >= PING_AFTER_MS) {
        quiet -= PING_AFTER_MS;
        pinged = true;
        state.liveness.pings++;
      }
      if (pinged && quiet >= patience) {
        connected = false;
        patience = Math.min(GIVE_UP_AFTER_MAX_MS, 2 * patience);
        state.liveness.givenUp++;
      }
      continue;
    }
    if (step.step === "receive" && pinged && quiet < GIVE_UP_AFTER_MS) patience = GIVE_UP_AFTER_MS;
    pinged = false;
    quiet = 0;
    if (step.step !== "receive") {
      connected = step.step === "connect"; // nothing held changes
      continue;
    }
    const frame = decodeServiceFrame(JSON.stringify(step.envelope));
    if ("commandId" in frame) {
      const { commandId, reply } = frame;
      let outcome = "answered";
      switch (reply.type) {
        case "welcome":
          state.clientId = reply.clientId;
          break;
        case "stateRead":
          position = reply.position;
          stale.clear();
          state.bots = Object.fromEntries(reply.bots.map((b) => [b.botId, encodeBotActivity(b.activity)]));
          state.channels = Object.fromEntries(reply.channels.map((c) => [c.channelId, channelOf(c)]));
          state.removedBots = reply.removedBots?.map((b) => removedOf(b)) ?? null;
          notices.live = noticesOf(reply.bots);
          notices.removed = noticesOf(reply.removedBots);
          notices.apart = new Map(reply.removedBotNotices?.map((n) => [n.bot.botId, n.notice]));
          noticesBefore = reply.olderRemovedBotNotices ? reply.removedBotNotices?.[0]?.bot.botId : undefined;
          noticePages.clear();
          state.requests = reply.requests.map((r) => ({ ...asked(r), detail: null }));
          for (const r of reply.requests) openedAt.set(r.requestId, r.openedAt);
          state.spaceFull = reply.spaceFull ?? null;
          setUpdate(update, reply.update);
          state.devices = devicesOf(reply.devices);
          // A link held as open that the state does not name ended while the client was away.
          for (const [id, how] of Object.entries(state.links)) if (how === "open") state.links[id] = "over";
          if (reply.openLinkId !== undefined) state.links[reply.openLinkId] = "open";
          state.away = reply.away && { since: reply.away.since, dismissed: reply.away.dismissed };
          break;
        case "messagesRead": {
          const channel = state.channels[reply.channelId] ?? state.removedBots?.find((b) => b.channelId === reply.channelId);
          if (!channel) break;
          const page = reply.messages.map(held);
          const anchor = anchors.get(commandId) ?? null;
          if (anchor === null) {
            channel.page = page;
            stale.delete(`page ${reply.channelId}`);
          } else {
            channel.page = inFront(channel.page, page, (m) => m.messageId === anchor);
          }
          break;
        }
        case "endedRequestsRead": {
          const channel = state.channels[reply.channelId];
          if (!channel) break;
          const page = reply.requests.map(ended);
          for (const { request } of reply.requests) openedAt.set(request.requestId, request.openedAt);
          const anchor = anchors.get(commandId) ?? null;
          if (anchor !== null && !channel.ended?.some((r) => r.requestId === anchor)) break;
          channel.ended = anchor === null ? page : inFront(channel.ended, page, (r) => r.requestId === anchor);
          if (reply.hasOlder) olderEnded.add(reply.channelId);
          else olderEnded.delete(reply.channelId);
          break;
        }
        case "requestRead": {
          const found = state.requests.find((r) => r.requestId === reply.request.requestId);
          if (found) found.detail = reply.request.detail.kind === "$unknown" ? String(reply.request.detail.raw.kind) : reply.request.detail.kind;
          break;
        }
        case "removedBotsRead": {
          const page = reply.removedBots.map((b) => removedOf(b));
          const anchor = anchors.get(commandId) ?? null;
          state.removedBots = anchor === null ? page : inFront(state.removedBots, page, (b) => b.botId === anchor);
          for (const bot of reply.removedBots) setNotice(notices.removed, bot);
          break;
        }
        case "removedBotNoticesRead":
          for (const { bot, notice } of reply.notices) notices.apart.set(bot.botId, notice);
          if (noticePages.has(commandId)) noticesBefore = reply.hasOlder ? reply.notices[0]?.bot.botId : undefined;
          break;
        case "folderNoticesRead":
          notices.all.set(reply.botId, reply.notices);
          break;
        case "botMade":
          state.made[commandId] = `${reply.botId} ${reply.channelId}`;
          break;
        case "channelMade":
          state.made[commandId] = reply.channelId;
          break;
        case "spaceMade":
          state.made[commandId] = reply.spaceId;
          break;
        case "deviceLinkMade":
          state.links[reply.linkId] = "open";
          break;
        case "commandAccepted":
          outcome = reply.alreadyApplied ? "alreadyApplied" : "accepted";
          break;
        case "commandRejected":
          outcome = `rejected ${encodeCommandRejection(reply.reason)}`;
          break;
        default:
          break; // a reply this build does not know still answers the command
      }
      state.commands[commandId] = outcome;
      continue;
    }
    const { seq, event } = frame;
    if (position !== null && seq <= position) {
      state.ignored++;
      continue;
    }
    position = seq;
    if (event.type === "updateChanged") setUpdate(update, event.update);
    apply(state, stale, openedAt, olderEnded, notices, event);
  }
  state.position = position === null ? "" : position.toString();
  state.stale = [...stale].sort();
  state.update = updateOf(update, state.clientId);
  for (const id of notices.removed.keys()) if (!state.removedBots?.some((b) => b.botId === id)) notices.removed.delete(id);
  for (const [botId, { noticeId, clientId, folderName, waiting }] of [...notices.apart, ...notices.live, ...notices.removed])
    if (clientId !== state.clientId || waiting > 0) {
      const all = notices.all.get(botId);
      const current = all?.[0]?.noticeId === noticeId && all[0].waiting === waiting;
      state.notices[botId] = { noticeId, folder: folderName, waiting, behind: current ? all.slice(1).map((n) => n.folderName) : null };
    }
  return state;
}

function apply(state: ReplayState, stale: Set<string>, openedAt: Map<string, string>, olderEnded: OlderEnded, notices: Notices, event: Event): void {
  // An event that names a bot, channel, or request the client should hold and does not.
  const lost = () => stale.add("state");
  const message = (channelId: string, messageId: string): HeldMessage | undefined =>
    state.channels[channelId]?.page?.find((m) => m.messageId === messageId);
  const end = (channelId: string, messageId: string, length: number, to: string, failure: string | null) => {
    const found = message(channelId, messageId);
    if (!found || found.state !== "writing") return; // a second end, or an end after a failure
    if (codePoints(found.text) === length) Object.assign(found, { state: to, failure });
    else stale.add(`page ${channelId}`);
  };
  switch (event.type) {
    case "messageCreated": {
      const channel = state.channels[event.message.channelId];
      if (!channel) return void lost();
      if (channel.page) {
        channel.page = channel.page.filter((m) => m.messageId !== event.message.messageId);
        channel.page.push(held(event.message));
      }
      return;
    }
    case "messageAppended": {
      if (!state.channels[event.channelId]) return void lost();
      const found = message(event.channelId, event.messageId);
      if (!found || found.state !== "writing") return;
      const length = codePoints(found.text);
      if (event.offset === length) found.text += event.text;
      else if (event.offset + codePoints(event.text) > length) stale.add(`page ${event.channelId}`);
      return;
    }
    case "messageFinished":
      return end(event.channelId, event.messageId, event.length, "complete", null);
    case "messageFailed":
      return end(event.channelId, event.messageId, event.length, "failed", failureOf(event.reason));
    case "channelPreviewChanged": {
      const channel = state.channels[event.channelId];
      if (!channel) return void lost();
      channel.lastMessageId = event.preview.messageId;
      return;
    }
    case "unreadChanged": {
      const channel = state.channels[event.channelId];
      if (!channel) return void lost();
      Object.assign(channel, { unread: event.unread, readUpTo: event.readUpTo });
      return;
    }
    case "botChanged":
      setNotice(notices.live, event.bot);
      state.bots[event.bot.botId] = encodeBotActivity(event.bot.activity);
      return;
    case "botActivityChanged":
      if (!(event.botId in state.bots)) return void lost();
      state.bots[event.botId] = encodeBotActivity(event.activity);
      return;
    case "botRequestOpened":
      if (!state.requests.some((r) => r.requestId === event.request.requestId)) {
        state.requests.push({ ...asked(event.request), detail: null });
        openedAt.set(event.request.requestId, event.request.openedAt);
      }
      return;
    case "botRequestResolved": {
      const found = state.requests.find((r) => r.requestId === event.requestId);
      if (!found) return void lost();
      state.requests = state.requests.filter((r) => r !== found);
      const list = state.channels[event.channelId]?.ended;
      if (!list) return;
      const { detail: _, ...line } = found;
      const opened = (requestId: string): string => openedAt.get(requestId) ?? "";
      const at = list.findIndex((r) => opened(r.requestId) > opened(line.requestId));
      if (at === 0 && olderEnded.has(event.channelId)) return; // it comes with the older page
      list.splice(at < 0 ? list.length : at, 0, { ...line, resolution: resolutionOf(event) });
      return;
    }
    case "channelChanged":
      state.channels[event.channel.channelId] = channelOf(event.channel, state.channels[event.channel.channelId]);
      return;
    case "channelRemoved":
      delete state.channels[event.channelId];
      return;
    case "botRemoved": {
      const { bot } = event;
      const removed = (state.removedBots ??= []);
      const held = removed.find((b) => b.botId === bot.botId);
      if (held) Object.assign(held, removedOf(bot, held.page));
      else if (bot.botId in state.bots) removed.push(removedOf(bot, state.channels[bot.channelId]?.page));
      // Or it was removed before those the client holds, and comes with their page.
      if (removed.some((b) => b.botId === bot.botId)) setNotice(notices.removed, bot);
      if (notices.apart.has(bot.botId)) setNotice(notices.apart, bot);
      notices.live.delete(bot.botId);
      delete state.bots[bot.botId];
      delete state.channels[bot.channelId];
      return;
    }
    case "spaceFullChanged":
      state.spaceFull = event.full;
      return;
    case "devicesChanged":
      state.devices = devicesOf(event.devices);
      return;
    case "deviceLinkEnded":
      if (event.linkId in state.links) state.links[event.linkId] = endingOf(event.ending); // or another device's
      return;
    case "awayDismissed":
      if (state.away?.since === event.since) state.away.dismissed = true;
      return;
    default:
      return; // version 1 kinds, kinds this build does not know, and what the state does not hold
  }
}
