// What the client holds, and the pure functions that change it. No I/O here: `client.ts` feeds it
// every command it sends and every frame it receives, in order.
import {
  type Ability,
  type Approval,
  type ApprovalToken,
  type AwayNotice,
  type Bot,
  type BotFace,
  type BotId,
  type BotRequest,
  type BotRequestId,
  type Channel,
  type ChannelId,
  type ClientId,
  type CloseReason,
  type Command,
  type CommandEnvelope,
  type CommandId,
  type CommandRejection,
  type ComputerState,
  type Device,
  type DeviceLinkCode,
  type DeviceLinkEnding,
  type DeviceLinkId,
  type DeviceLinkMade,
  type EditChannel,
  type EndedRequest as EndedAsRead,
  type EndedRequestsRead,
  type Event,
  type FolderEntry,
  type FolderNoticeId,
  type FolderPath,
  type FolderProblem,
  type FoldersRead,
  type MakeBot,
  type MakeChannel,
  type Message,
  type MessageId,
  type MessagesRead,
  type PersonId,
  type Refusal as ContractRefusal,
  type RemovedBot,
  type RemovedBotNotice,
  type RemovedBotsRead,
  type RemoveChannel,
  type Reply,
  type RequestReply,
  type RequestSummary,
  type Resolution,
  type ServiceFrame,
  type Space,
  type SpaceProfile,
  type StateRead,
  type Timestamp,
} from "@foldbots/client-contract";
import { keptNotes, letInBy, type RemovedDevice } from "./devices.ts";
import { madeBy, reopen, workOf, type BotDraft } from "./bots.ts";
import { LOST_ANSWER_MS, holdsMessages, isAsAsked, leftAfter, settingsAfter, type BotEdit, type Pausing, type Saving, type SettingsRead, type Unsure } from "./edit-bot.ts";
import { channelMadeBy, followed, type ChannelDraft } from "./channels.ts";
import type { Barred } from "./entry.ts";
import { noticeKey, type NoticesRead } from "./notices.ts";
import { noUpdate, runsOf, withAsked, withRefusal, withUpdate, type HeldUpdate } from "./update.ts";

/** `outdated`: the service no longer serves this version of the app. Only a new version helps. */
export type ConnectionStatus = "connecting" | "live" | "offline" | "outdated";

/**
 * Why a command had no effect: the service's rejection, or what the client itself found.
 * `undecodable`: the service could not read the frame. `unknownReply`: a read was answered with
 * something this build does not know.
 */
export type Refusal = CommandRejection | "undecodable" | "unknownReply";

/** A refusal with what the service says of it: why it does not take a folder, and the bot in the way. */
export interface Refused {
  readonly refusal: Refusal;
  readonly folderProblem?: FolderProblem;
  readonly botId?: BotId;
}

export type Delivery = { readonly status: "sending" } | { readonly status: "accepted" } | { readonly status: "failed"; readonly refusal: Refusal };

/** The owner's answer to a request, from the moment it is sent until the request ends. */
export type Answer = { readonly commandId: CommandId; readonly reply: RequestReply } & Delivery;

/**
 * A message the owner posted, shown until the service's own copy of it arrives. A text past the
 * contract's bound goes as several, which share a `textId`: the id of the first.
 */
export type Outgoing = { readonly commandId: CommandId; readonly textId: CommandId; readonly channelId: ChannelId; readonly text: string } & Delivery;

/** A text of the owner as they wrote it: what is left of it to arrive, and one state for all of it. */
export type OutgoingText = { readonly id: CommandId; readonly text: string } & Delivery;

/** Consecutive messages of a channel, up to its newest. */
export interface History {
  /** Oldest first. */
  readonly messages: readonly Message[];
  readonly hasOlder: boolean;
}

/** A whole request as the service gave it to this client, with the token an approval returns. */
export interface RequestDetailRead {
  readonly request: BotRequest;
  readonly approvalToken: ApprovalToken;
}

export interface EndedRequest {
  readonly request: RequestSummary;
  /** Null when a state read no longer listed the request: it ended, and the client missed how. */
  readonly resolution: Resolution | null;
  /**
   * The newest message held when it ended. Null: it ended before every message held. Only for a
   * request whose own place the service did not say.
   */
  readonly after: MessageId | null;
}

/** Consecutive requests of a channel that no longer wait, up to the one opened last. */
export interface EndedPage {
  /** The one opened first first. */
  readonly requests: readonly EndedAsRead[];
  readonly hasOlder: boolean;
  /** Read before the last state read: shown until it is read again. */
  readonly stale: boolean;
}

/** A line of the log: a request that ended, and how. */
export interface EndedHere extends Omit<EndedRequest, "after"> {
  /** It ended while this client watched. */
  readonly watched: boolean;
}

/** The reads the client owes the service after an event it could not apply. */
export interface Owed {
  readonly state: boolean;
  /** Channels whose newest page to read. */
  readonly pages: ReadonlySet<ChannelId>;
}

/** A removal the owner asked for. `unsure`: the connection ended before the answer, and the next state tells. */
export type Removal =
  | { readonly status: "sending" | "accepted" }
  | { readonly status: "unsure" }
  /** Nothing was removed. `noAnswer`: the service did not take it. */
  | { readonly status: "failed"; readonly refusal: Refusal | "noAnswer" };

/** The same of a bot. The computer may be at it after the connection ended. */
export type BotRemoval = Exclude<Removal, { readonly status: "unsure" }> | Unsure;

/** How a link ended. `timeOver`: its time is over by this client's clock, and the service did not say yet. `over`: no more is known. `cancelledHere`: as the owner asked on this screen. */
export type LinkEnding =
  /** `again`: the device was in the list when the link was made, and was authorised once more. */
  { readonly how: "used"; readonly clientId: ClientId; readonly again: boolean } | { readonly how: "expired" | "cancelled" | "replaced" | "timeOver" | "over" | "cancelledHere" };

/** The link this client made for another device. */
export type DeviceLink =
  | { readonly step: "making"; readonly commandId: CommandId }
  | {
      readonly step: "open";
      readonly linkId: DeviceLinkId;
      /** Whoever has it gets in. It is here while the link is open, and nowhere else. */
      readonly code: DeviceLinkCode;
      /** Where the other device opens it. Null: the service names no address. */
      readonly address: string | null;
      /** By the client's clock, in ms. */
      readonly endsAt: number;
      /** The devices in the list when it was made. */
      readonly known: ReadonlySet<ClientId>;
      /** The owner cancels it: `asked` until the service says that it did, and then why it did not. It lets a device in all the while. */
      readonly cancel: "asked" | Refusal | "noAnswer" | null;
    }
  | { readonly step: "ended"; readonly linkId: DeviceLinkId; readonly ending: LinkEnding; /** When, by the service. Null when it did not say. */ readonly at: Timestamp | null }
  | { readonly step: "failed"; readonly refusal: Refusal | "noAnswer" };

/** The bot the owner asked for last. While it is `sending`, whether it was made is not known. */
export type Making = { readonly commandId: CommandId; readonly command: MakeBot } & (
  | { readonly status: "sending" }
  | { readonly status: "made"; readonly botId: BotId; readonly channelId: ChannelId; /** Null when the service did not say it. */ readonly folder: FolderPath | null }
  | ({ readonly status: "failed" } & Refused)
);

/**
 * What the owner asked of a channel last: to make it, to change it or to remove it. While it is `sending`, whether it
 * happened is not known. `name`: what the channel was called when they asked.
 */
export type ChannelAct = { readonly commandId: CommandId | null; readonly command: MakeChannel | EditChannel | RemoveChannel; readonly name: string } & (
  | { readonly status: "sending" }
  | { readonly status: "done"; readonly channelId: ChannelId }
  | { readonly status: "failed"; readonly refusal: Refusal | "noAnswer" }
);

/** A folder of the computer the bots run on, by its path from the owner's home. The empty one is the home itself. */
export type FolderKey = FolderPath | "";

/** The folders inside one, as the computer had them when they were read. */
export interface FolderList {
  /** In the order the service gives. */
  readonly folders: readonly FolderEntry[];
  /** There are more, still to be read. */
  readonly more: boolean;
  /** Why the last read failed. */
  readonly refused: Refused | null;
}

/** What the page has to say of this device at the service's door, in place of the space. */
export type Entry =
  /** It has a link, and waits for the owner to say what the device is called. `name`: what it would call itself. */
  | { readonly step: "naming"; readonly name: string }
  | { readonly step: "pairing"; readonly name: string }
  /** A link let it in just now, by this name. */
  | { readonly step: "paired"; readonly name: string }
  /** It was authorised already when it opened a link, which it did not use. Said until the owner goes on. */
  | { readonly step: "alreadyIn" }
  /** Nothing more is asked until the page loads again, or the owner tries the same link again. `lostText`: the owner had written something that was not sent. `others`: whether another device was in then. Null when the page cannot know. */
  | { readonly step: "refused"; readonly why: Barred; readonly lostText: boolean; readonly others: boolean | null };

export interface ClientState {
  readonly status: ConnectionStatus;
  /** Null when there is nothing to say: the device is in, or the service did not say that it is not. */
  readonly entry: Entry | null;
  readonly clientId: ClientId | null;
  /** The contract version the service speaks. Null until it says. */
  readonly serviceVersion: number | null;
  /** Why the service closed the last connection, until one is live. Null when it did not say. */
  readonly closed: CloseReason | null;
  /** The `seq` of the last event applied. Null until the first state read. */
  readonly position: bigint | null;
  readonly owed: Owed;
  /** Null until the first state read. */
  readonly space: SpaceProfile | null;
  /** The service takes no text from a bot and no new request. Null when it does not tell. */
  readonly spaceFull: boolean | null;
  /** What the service lets the owner do, of what this build knows. Empty for one older than version 5. */
  readonly abilities: ReadonlySet<KnownAbility>;
  /** The owner had a bot once, in any space. Null when the service does not tell. */
  readonly hadBots: boolean | null;
  /** Empty when the service tells none: it is older than version 5. */
  readonly spaces: readonly Space[];
  /** The service does not reach the computer the bots run on. False when it does not tell. */
  readonly computerAway: boolean;
  readonly owner: PersonId | null;
  readonly bots: readonly Bot[];
  readonly channels: readonly Channel[];
  /** The bots removed last, the one removed first first. Null when the service tells none. */
  readonly removedBots: readonly RemovedBot[] | null;
  /** The notices of bots removed before those. */
  readonly removedNotices: readonly RemovedBotNotice[];
  /** There are more of them, of bots removed before this one. Null when all were read. */
  readonly noticesBefore: BotId | null;
  /** Every notice of a bot, where the owner looked at them. */
  readonly folderNotices: ReadonlyMap<BotId, NoticesRead>;
  /** Those that the service did not dismiss when it was last asked to. */
  readonly noticesRefused: ReadonlySet<FolderNoticeId>;
  readonly making: Making | null;
  readonly folders: ReadonlyMap<FolderKey, FolderList>;
  /** The bot the owner is filling in. */
  readonly draft: BotDraft | null;
  /** The channels, the one with the newest message first. */
  readonly recent: readonly ChannelId[];
  readonly histories: ReadonlyMap<ChannelId, History>;
  /** What a dropped history showed, until it is read again. */
  readonly faded: ReadonlyMap<ChannelId, readonly Message[]>;
  /** Open requests, oldest first. */
  readonly requests: readonly RequestSummary[];
  readonly details: ReadonlyMap<BotRequestId, RequestDetailRead>;
  /** What a dropped detail showed, until it is read again. Its token is not used. */
  readonly fadedDetails: ReadonlyMap<BotRequestId, RequestDetailRead>;
  /** The requests that ended while this client watched, oldest first. */
  readonly ended: readonly EndedRequest[];
  /** The requests of each channel that no longer wait, as the service keeps them. */
  readonly endedPages: ReadonlyMap<ChannelId, EndedPage>;
  readonly away: AwayNotice | null;
  /** The owner's devices, the one added first first. Null when the service tells none: it is older than version 4. */
  readonly devices: readonly Device[] | null;
  readonly removals: ReadonlyMap<ClientId, Removal>;
  /** The devices this client removed, or is removing, while someone they let in is to be looked at, or in the list with no word of the service on its author. */
  readonly removed: readonly RemovedDevice[];
  readonly link: DeviceLink | null;
  /** The version of FoldBots that runs, and a newer one. */
  readonly update: HeldUpdate;
  /** Commands with no final answer yet, in the order they were made. */
  readonly pending: ReadonlyMap<CommandId, Command>;
  readonly outgoing: readonly Outgoing[];
  readonly answers: ReadonlyMap<BotRequestId, Answer>;
  /** Why a channel's last history read failed. */
  readonly pageRefusals: ReadonlyMap<ChannelId, Refusal>;
  /** Why a request's last read failed. */
  readonly requestRefusals: ReadonlyMap<BotRequestId, Refusal>;
  /** Bots were removed before the ones held, and their conversations can be read. */
  readonly olderRemoved: boolean;
  /** The bots that wrote what is held and are gone, by what the pages of messages say of them. */
  readonly faces: ReadonlyMap<BotId, BotFace>;
  /** The bot the owner is changing. */
  readonly edit: BotEdit | null;
  readonly settings: ReadonlyMap<BotId, SettingsRead>;
  readonly savings: ReadonlyMap<BotId, Saving>;
  readonly pauses: ReadonlyMap<BotId, Pausing>;
  /** One whose bot is gone took effect. It stays until the page said so. */
  readonly botRemovals: ReadonlyMap<BotId, BotRemoval>;
  /** The conversations whose bot has as many messages waiting as the service keeps. */
  readonly waitingFull: ReadonlySet<ChannelId>;
  /** When each bot last gave a sign of work, by the service's clock, in ms. */
  readonly signs: ReadonlyMap<BotId, number>;
  /** The channel the owner is filling in, on the page that is open. */
  readonly channelDraft: ChannelDraft | null;
  /** By the channel each is about. Null: one that is being made. */
  readonly channelActs: ReadonlyMap<ChannelId | null, ChannelAct>;
}

/** The messages a channel's history grows to on its own. Only the owner reading older ones passes it. */
export const MESSAGES_HELD = 400;
/** The ended requests remembered of those this client saw end. */
export const ENDED_HELD = 30;
/** The longest text of one message, in Unicode code points (the contract's bound). */
export const TEXT_MAX = 16_384;

export const initialState: ClientState = {
  status: "connecting",
  entry: null,
  clientId: null,
  serviceVersion: null,
  closed: null,
  position: null,
  owed: { state: false, pages: new Set() },
  space: null,
  spaceFull: null,
  abilities: new Set(),
  hadBots: null,
  spaces: [],
  computerAway: false,
  owner: null,
  bots: [],
  channels: [],
  removedBots: null,
  removedNotices: [],
  noticesBefore: null,
  folderNotices: new Map(),
  noticesRefused: new Set(),
  making: null,
  folders: new Map(),
  draft: null,
  recent: [],
  histories: new Map(),
  faded: new Map(),
  requests: [],
  details: new Map(),
  fadedDetails: new Map(),
  ended: [],
  endedPages: new Map(),
  away: null,
  devices: null,
  removals: new Map(),
  removed: [],
  link: null,
  update: noUpdate,
  pending: new Map(),
  outgoing: [],
  answers: new Map(),
  pageRefusals: new Map(),
  requestRefusals: new Map(),
  olderRemoved: false,
  faces: new Map(),
  edit: null,
  settings: new Map(),
  savings: new Map(),
  pauses: new Map(),
  botRemovals: new Map(),
  waitingFull: new Set(),
  signs: new Map(),
  channelDraft: null,
  channelActs: new Map(),
};

/** The length of `text` in Unicode code points, as the contract counts. */
export function codePoints(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; count++) i += (text.codePointAt(i) ?? 0) > 0xffff ? 2 : 1;
  return count;
}

function without<K, V>(map: ReadonlyMap<K, V>, key: K): ReadonlyMap<K, V> {
  if (!map.has(key)) return map;
  const next = new Map(map);
  next.delete(key);
  return next;
}

const withEntry = <K, V>(map: ReadonlyMap<K, V>, key: K, value: V): ReadonlyMap<K, V> => new Map(map).set(key, value);

function withoutOne<T>(set: ReadonlySet<T>, value: T): ReadonlySet<T> {
  if (!set.has(value)) return set;
  const next = new Set(set);
  next.delete(value);
  return next;
}

const only = <K, V>(map: ReadonlyMap<K, V>, keep: (key: K, value: V) => boolean): ReadonlyMap<K, V> => new Map([...map].filter(([k, v]) => keep(k, v)));

// Commands

/** The client made a command: shows the owner's message, a part of the text `textId`, or answer as being sent. */
export function sent(state: ClientState, { commandId, command }: CommandEnvelope, textId: CommandId = commandId): ClientState {
  const next = { ...state, pending: withEntry(state.pending, commandId, command) };
  switch (command.type) {
    case "postMessage": {
      const echo: Outgoing = { commandId, textId, channelId: command.channelId, text: command.text, status: "sending" };
      const again = state.outgoing.some((o) => o.commandId === commandId);
      return { ...next, outgoing: again ? state.outgoing.map((o) => (o.commandId === commandId ? echo : o)) : [...state.outgoing, echo] };
    }
    case "answerBotRequest":
      return { ...next, answers: withEntry(state.answers, command.requestId, { commandId, reply: command.reply, status: "sending" }) };
    case "noticeBots": {
      const again = new Set(command.notices.map((n) => n.noticeId));
      return { ...next, noticesRefused: new Set([...state.noticesRefused].filter((id) => !again.has(id))) };
    }
    case "readMessages":
      return { ...next, pageRefusals: without(state.pageRefusals, command.channelId) };
    case "readRequest":
      return { ...next, requestRefusals: without(state.requestRefusals, command.requestId) };
    case "hello":
    case "ping":
    case "readState":
    case "readEndedRequests":
    case "markRead":
    case "dismissAway":
    case "renameBot":
    case "answerAuthorization":
    case "noticeDevice":
    case "readFolders":
    case "readBotSettings":
    case "readRemovedBots":
    case "readRemovedBotNotices":
    case "makeSpace":
    case "renameSpace":
    case "removeSpace":
    case "readTasks":
    case "readTask":
    case "cancelTask":
    case "readRoutines":
    case "readRoutineRuns":
    case "readMessageFiles":
    case "createRoutine":
    case "changeRoutine":
    case "pauseRoutine":
    case "resumeRoutine":
    case "runRoutine":
    case "removeRoutine":
    case "dismissRoutineNotice":
    case "dismissUpdateNotice":
    case "$unknown":
      return next;
    case "editBot":
      return { ...next, savings: withEntry(state.savings, command.botId, { commandId, command, status: "sending" }) };
    case "pauseBot":
    case "resumeBot":
      return { ...next, pauses: withEntry(state.pauses, command.botId, { paused: command.type === "pauseBot", status: "sending" }) };
    case "removeBot":
      return { ...next, botRemovals: withEntry(state.botRemovals, command.botId, { status: "sending" }) };
    case "removeDevice": {
      const { clientId } = command;
      const devices = state.devices ?? [];
      const name = devices.find((d) => d.clientId === clientId)?.name ?? "";
      const note: RemovedDevice = { clientId, name, letIn: letInBy(devices, clientId, state.removed).map((d) => d.clientId), looked: false };
      return {
        ...next,
        removals: withEntry(state.removals, clientId, { status: "sending" }),
        removed: [...state.removed.filter((r) => r.clientId !== clientId), note],
      };
    }
    case "makeBot":
      return { ...next, making: { commandId, command, status: "sending" } };
    case "makeChannel":
      return withAct(next, null, { commandId, command, name: command.name, status: "sending" });
    case "editChannel":
    case "removeChannel":
      return withAct(next, command.channelId, { commandId, command, name: channelById(state, command.channelId)?.name ?? "", status: "sending" });
    case "readFolderNotices": {
      const shown = noticeOf(state, command.botId);
      return shown === undefined ? next : { ...next, folderNotices: withEntry(state.folderNotices, command.botId, { asked: noticeKey(shown), notices: null }) };
    }
    case "makeDeviceLink":
      return { ...next, link: { step: "making", commandId } };
    case "endDeviceLink":
      return withCancel(next, command.linkId, "asked");
    case "lookForUpdate":
    case "startUpdate":
    case "leaveUpdate":
      return { ...next, update: { ...state.update, asked: { commandId, command, known: runsOf(state.update.now), status: "sending" } } };
  }
}

const readKinds: ReadonlySet<Command["type"]> = new Set(["hello", "ping", "readState", "readMessages", "readEndedRequests", "readRequest", "readFolders", "readBotSettings", "readRemovedBots", "readFolderNotices", "readRemovedBotNotices", "readTasks", "readTask", "readRoutines", "readRoutineRuns", "readMessageFiles"]);
/** The answer of a read, or of a ping, matters only on the connection that asked. */
const isRead = (command: Command) => readKinds.has(command.type);

/**
 * What is not sent again on the next connection. A removal that waited would happen long after the owner asked, out of
 * their sight, and so would a change of folder, or a pause that they ended since on another device. The answer with a
 * link's code comes once. A link that is to be cancelled lets a device in while that waits. A look for a newer version is
 * asked again by the page that wants it.
 */
const nowOrNever = (command: Command) => nowKinds.has(command.type);
const nowKinds: ReadonlySet<Command["type"]> = new Set(["removeDevice", "removeChannel", "makeDeviceLink", "endDeviceLink", "lookForUpdate", "editBot", "pauseBot", "resumeBot", "removeBot"]);
/** The answer of one that was on its way is lost. */
const unsure = <K, T extends { readonly status: string }, U extends { readonly status: "unsure" }>(asked: ReadonlyMap<K, T>, lost: U): ReadonlyMap<K, T | (T & U)> =>
  new Map([...asked].map(([id, a]) => [id, a.status === "sending" ? { ...a, ...lost } : a]));

/**
 * The connection ended. The owner's other commands stay pending: the next connection sends them again.
 * The whole requests read stay on screen, but an approval needs one read on the connection it goes on.
 * `clock`: the client's, now.
 */
export const disconnected = (state: ClientState, closed: CloseReason | null = null, clock = 0): ClientState => ({
  ...state,
  closed,
  details: new Map(),
  fadedDetails: new Map([...state.fadedDetails, ...state.details]),
  status: state.status === "outdated" ? "outdated" : "offline",
  pending: only(state.pending, (_, command) => !isRead(command) && !nowOrNever(command)),
  folderNotices: only(state.folderNotices, (_, { notices }) => notices !== null),
  removals: unsure(state.removals, { status: "unsure" }),
  botRemovals: unsure(state.botRemovals, { status: "unsure", until: clock + LOST_ANSWER_MS }),
  pauses: unsure(state.pauses, { status: "unsure", until: clock + LOST_ANSWER_MS }),
  savings: unsure(state.savings, { status: "unsure", until: clock + LOST_ANSWER_MS }),
  link: state.link?.step === "making" ? { step: "failed", refusal: "noAnswer" } : state.link,
  update: { ...state.update, asked: state.update.asked?.command.type === "lookForUpdate" ? null : state.update.asked },
});

/** This device is not authorised: nothing of the space stays. */
export const shutOut = (why: Barred, lostText: boolean, others: boolean | null): ClientState => ({ ...initialState, status: "offline", entry: { step: "refused", why, lostText, others } });

/** A command is over, with no effect. */
export function refused(state: ClientState, commandId: CommandId, refusal: Refusal, why: Omit<Refused, "refusal"> = {}): ClientState {
  const command = state.pending.get(commandId);
  if (command === undefined) return state;
  const next = { ...state, pending: without(state.pending, commandId) };
  switch (command.type) {
    case "postMessage": {
      // The parts after it stop with it: a text never arrives with a hole, or out of order.
      const from = state.outgoing.findIndex((o) => o.commandId === commandId);
      const stopped = new Set(state.outgoing.flatMap((o, i) => (from >= 0 && i >= from && o.textId === state.outgoing[from]?.textId ? [o.commandId] : [])));
      return {
        ...next,
        waitingFull: refusal === "waitingFull" ? new Set(state.waitingFull).add(command.channelId) : state.waitingFull,
        pending: only(next.pending, (id) => !stopped.has(id)),
        outgoing: state.outgoing.map((o) => (stopped.has(o.commandId) ? { ...o, status: "failed", refusal } : o)),
      };
    }
    case "answerBotRequest": {
      const { requestId } = command;
      const answer = state.answers.get(requestId);
      if (answer?.commandId !== commandId) return next;
      const failed = { ...next, answers: withEntry(state.answers, requestId, { commandId, reply: answer.reply, status: "failed" as const, refusal }) };
      // The service cannot tie the approval to a read: the request must be read, and shown, again.
      return refusal === "notShown" ? fadeDetail(failed, requestId) : failed;
    }
    case "noticeBots":
      return { ...next, noticesRefused: new Set([...state.noticesRefused, ...command.notices.map((n) => n.noticeId)]) };
    case "readMessages":
      return { ...next, pageRefusals: withEntry(state.pageRefusals, command.channelId, refusal) };
    case "readRequest":
      return { ...next, requestRefusals: withEntry(state.requestRefusals, command.requestId, refusal) };
    case "readEndedRequests": {
      // The lines of the ended requests are missed, and nothing else: no more of them is asked
      // for until the next state read.
      const { requests = [] } = state.endedPages.get(command.channelId) ?? {};
      return { ...next, endedPages: withEntry(state.endedPages, command.channelId, { requests, hasOlder: false, stale: false }) };
    }
    case "hello":
      // The service is back, so a change of version is over. What it says of updates from now on, this page cannot know.
      return refusal === "unsupportedVersion" ? { ...next, status: "outdated", update: { ...state.update, now: null, late: false } } : next;
    case "ping":
    case "readState":
    case "markRead":
    case "dismissAway":
    case "renameBot":
    case "answerAuthorization":
    case "noticeDevice":
    case "readFolderNotices":
    case "makeSpace":
    case "renameSpace":
    case "removeSpace":
    case "readTasks":
    case "readTask":
    case "cancelTask":
    case "readRoutines":
    case "readRoutineRuns":
    case "readMessageFiles":
    case "createRoutine":
    case "changeRoutine":
    case "pauseRoutine":
    case "resumeRoutine":
    case "runRoutine":
    case "removeRoutine":
    case "dismissRoutineNotice":
    case "dismissUpdateNotice":
    case "$unknown":
      return next;
    case "makeBot": {
      if (state.making?.commandId !== commandId) return next;
      const made = madeBy(state, command);
      if (made !== null) return withMade(next, commandId, command, { ...made, folder: null });
      // The guided page goes to the question that the refusal is about.
      const about = refusal === "nameTaken" ? "name" : refusal === "folderRefused" ? "folder" : null;
      const draft = about !== null && state.draft?.page === "guided" ? reopen(state.draft, about) : state.draft;
      return { ...next, draft, making: { commandId, command, status: "failed", refusal, ...why } };
    }
    case "makeChannel": {
      const made = channelMadeBy(state, command);
      return actEnds(next, commandId, null, made === null ? { status: "failed", refusal } : { status: "done", channelId: made });
    }
    case "editChannel":
      return actEnds(next, commandId, command.channelId, { status: "failed", refusal });
    case "removeChannel": // one that is not there is gone
      return refusal === "notFound" ? applied(state, commandId, command) : actEnds(next, commandId, command.channelId, { status: "failed", refusal });
    case "readFolders":
      return isForgotten(state, command) ? next : onFolder(next, command.path, (list) => ({ ...list, refused: { refusal, ...why } }));
    case "readBotSettings": {
      const { settings = null } = state.settings.get(command.botId) ?? {};
      return { ...next, draft: following(state, command.botId, {}), settings: withEntry(state.settings, command.botId, { settings, stale: true, refusal }) };
    }
    case "editBot":
      return state.savings.get(command.botId)?.commandId === commandId ? { ...next, savings: withEntry(state.savings, command.botId, { commandId, command, status: "failed", refusal, ...why }) } : next;
    case "pauseBot":
    case "resumeBot":
      return { ...next, pauses: withEntry(state.pauses, command.botId, { paused: command.type === "pauseBot", status: "failed", refusal }) };
    case "removeBot":
      return { ...next, botRemovals: withEntry(state.botRemovals, command.botId, { status: "failed", refusal }) };
    case "readRemovedBots": // no more of them is offered until the next state read
      return { ...next, olderRemoved: refusal === "busy" && state.olderRemoved };
    case "readRemovedBotNotices": // no more of them is asked for until the next state read
      return { ...next, noticesBefore: state.noticesBefore === command.before ? null : state.noticesBefore };
    case "endDeviceLink":
      return withCancel(next, command.linkId, refusal);
    case "removeDevice":
      return refusal === "notFound" ? applied(state, commandId, command) : removalFailed(next, command.clientId, refusal);
    case "makeDeviceLink":
      return isMaking(state, commandId) ? { ...next, link: { step: "failed", refusal } } : next;
    case "lookForUpdate":
    case "startUpdate":
    case "leaveUpdate":
      return { ...next, update: withRefusal(state.update, commandId, refusal) };
  }
}

const withAct = (state: ClientState, of: ChannelId | null, act: ChannelAct): ClientState => ({ ...state, channelActs: withEntry(state.channelActs, of, act) });

type Over = { readonly status: "done"; readonly channelId: ChannelId } | { readonly status: "failed"; readonly refusal: Refusal | "noAnswer" };
/** What came of the command, when it is still the last one about that channel. */
function actEnds(state: ClientState, commandId: CommandId, of: ChannelId | null, over: Over): ClientState {
  const act = state.channelActs.get(of);
  return act?.commandId !== commandId ? state : withAct(state, of, { commandId, command: act.command, name: act.name, ...over });
}

/** The channel was not removed: nothing waits for a connection to do it. */
export const channelStays = (state: ClientState, command: RemoveChannel): ClientState =>
  withAct(state, command.channelId, { commandId: null, command, name: channelById(state, command.channelId)?.name ?? "", status: "failed", refusal: "noAnswer" });

/** The device is still in: what was noted of it is of no use. */
export const removalFailed = (state: ClientState, clientId: ClientId, refusal: Refusal | "noAnswer"): ClientState => ({
  ...state,
  removals: withEntry(state.removals, clientId, { status: "failed", refusal }),
  removed: state.removed.filter((r) => r.clientId !== clientId),
});

/** What came of cancelling the open link. The service does not find one that is over: how it ended comes by itself, or with the next state. */
export const withCancel = (state: ClientState, linkId: DeviceLinkId, cancel: "asked" | Refusal | "noAnswer" | null): ClientState => {
  const { link } = state;
  if (link?.step !== "open" || link.linkId !== linkId) return state;
  return { ...state, link: cancel === "notFound" ? { step: "ended", linkId, ending: { how: "over" }, at: null } : { ...link, cancel } };
};

/** The owner still waits for the link this command asked for. */
export const isMaking = ({ link }: ClientState, commandId: CommandId): boolean => link?.step === "making" && link.commandId === commandId;

/** A command took effect, now or when it was first sent. */
function applied(state: ClientState, commandId: CommandId, command: Command): ClientState {
  const next = { ...state, pending: without(state.pending, commandId) };
  switch (command.type) {
    case "postMessage":
      return { ...next, waitingFull: withoutOne(state.waitingFull, command.channelId), outgoing: state.outgoing.map((o) => (o.commandId === commandId ? { commandId, textId: o.textId, channelId: o.channelId, text: o.text, status: "accepted" } : o)) };
    case "answerBotRequest": {
      const { requestId } = command;
      const answer = state.answers.get(requestId);
      if (answer?.commandId === commandId) return { ...next, answers: withEntry(state.answers, requestId, { commandId, reply: answer.reply, status: "accepted" }) };
      // A state read already said the request ended, not how: this says how.
      const { clientId } = state;
      const { reply } = command;
      if (clientId === null || reply.answer === "$unknown") return next;
      const resolution: Resolution = { by: "client", clientId, answer: reply.answer };
      return { ...next, ended: state.ended.map((e) => (e.request.requestId === requestId && e.resolution === null ? { ...e, resolution } : e)) };
    }
    // A read answered with no data: this build cannot use the answer, and asking again gets the same.
    case "readMessages":
    case "readEndedRequests":
    case "readRequest":
    case "makeBot":
    case "makeChannel":
    case "readFolders":
    case "readBotSettings":
    case "readRemovedBots":
    case "readRemovedBotNotices":
    case "readTasks":
    case "readTask":
    case "readRoutines":
    case "readRoutineRuns":
    case "readMessageFiles":
    case "createRoutine":
      return refused(state, commandId, "unknownReply");
    case "hello":
    case "ping":
    case "readState":
    case "markRead":
    case "dismissAway":
    case "renameBot":
    case "answerAuthorization":
    case "noticeDevice":
    case "makeDeviceLink": // the client asks for another: the code of this one reached no one
    case "noticeBots":
    case "readFolderNotices":
    case "makeSpace":
    case "renameSpace":
    case "removeSpace":
    case "cancelTask":
    case "changeRoutine":
    case "pauseRoutine":
    case "resumeRoutine":
    case "runRoutine":
    case "removeRoutine":
    case "dismissRoutineNotice":
    case "dismissUpdateNotice":
    case "$unknown":
      return next;
    case "editBot": {
      if (state.savings.get(command.botId)?.commandId !== commandId) return next;
      const read = state.settings.get(command.botId);
      const settings = read?.settings == null ? state.settings : withEntry(state.settings, command.botId, { ...read, settings: settingsAfter(read.settings, command), stale: true });
      return { ...next, settings, edit: leftAfter(state, command), savings: withEntry(state.savings, command.botId, { commandId, command, status: "saved" }) };
    }
    case "pauseBot":
    case "resumeBot":
      return state.pauses.has(command.botId) ? { ...next, pauses: withEntry(state.pauses, command.botId, { paused: command.type === "pauseBot", status: "done" }) } : next;
    case "removeBot":
      return state.botRemovals.has(command.botId) ? { ...next, botRemovals: withEntry(state.botRemovals, command.botId, { status: "accepted" }) } : next;
    case "editChannel":
    case "removeChannel":
      return actEnds(next, commandId, command.channelId, { status: "done", channelId: command.channelId });
    case "endDeviceLink":
      return state.link?.step === "open" && state.link.linkId === command.linkId ? { ...next, link: { step: "ended", linkId: command.linkId, ending: { how: "cancelledHere" }, at: null } } : next;
    case "lookForUpdate": // the state has what came of it, or is about to
      return { ...next, update: withAsked(state.update, commandId, () => null) };
    case "startUpdate":
    case "leaveUpdate":
      return { ...next, update: withAsked(state.update, commandId, (asked) => ({ ...asked, status: "accepted" })) };
    case "removeDevice": // the list says when it left, and it may have said so already
      return state.removals.has(command.clientId) ? { ...next, removals: withEntry(state.removals, command.clientId, { status: "accepted" }) } : next;
  }
}

// Frames

/** Applies one frame from the service. An ignored frame returns the same `state`. `clock`: the client's, as the frame arrived. */
export function received(state: ClientState, frame: ServiceFrame, clock = 0): ClientState {
  const next = settled(receivedFrame(state, frame, clock), clock);
  if (next.channelDraft === null || (next.channels === state.channels && next.bots === state.bots)) return next;
  return { ...next, channelDraft: followed(next, next.channelDraft) };
}

function receivedFrame(state: ClientState, frame: ServiceFrame, clock: number): ClientState {
  if ("commandId" in frame) {
    const { commandId, at, reply } = frame;
    const command = state.pending.get(commandId);
    if (command === undefined) return state;
    if (reply.type === "deviceLinkMade" && command.type === "makeDeviceLink") return withLink(state, commandId, reply, clock - milliseconds(at));
    const next = withReply(state, commandId, command, reply);
    return reply.type === "stateRead" && command.type === "readState" ? { ...next, update: withUpdate(next.update, reply.update, at, clock) } : next;
  }
  if (state.position !== null && frame.seq <= state.position) return state;
  const { event, at, seq: position } = frame;
  if (event.type === "updateChanged") return { ...state, position, update: withUpdate(state.update, event.update, at, clock) };
  return withEvent({ ...state, position }, event, at);
}

/** `ahead`: the client's clock less the service's. */
function withLink(state: ClientState, commandId: CommandId, { linkId, code, endsAt, address }: DeviceLinkMade, ahead: number): ClientState {
  const next = { ...state, pending: without(state.pending, commandId) };
  if (!isMaking(state, commandId)) return next;
  const known = new Set(state.devices?.map((d) => d.clientId));
  return { ...next, link: { step: "open", linkId, code, address: address ?? null, endsAt: milliseconds(endsAt) + ahead, known, cancel: null } };
}

/** The time of the open link is over by the client's clock. */
export const linkTimeOver = (state: ClientState): ClientState =>
  state.link?.step === "open" ? { ...state, link: { step: "ended", linkId: state.link.linkId, ending: { how: "timeOver" }, at: null } } : state;

/** The list of devices as the service has it now. `read`: from a state read, before which nothing asked on another connection is still to happen. */
function withDevices(state: ClientState, devices: readonly Device[], read: boolean): ClientState {
  const isIn = (id: ClientId) => devices.some((d) => d.clientId === id);
  const removals = new Map<ClientId, Removal>();
  for (const [id, removal] of state.removals) {
    if (!isIn(id) || (read && removal.status === "accepted")) continue;
    removals.set(id, removal.status === "unsure" && read ? { status: "failed", refusal: "noAnswer" } : removal);
  }
  const goesOn = (id: ClientId) => isIn(id) && removals.has(id) && removals.get(id)?.status !== "failed";
  // One that is still in with no removal under way here may be on its way out by another tab. A state read is where a
  // removal that came to nothing is found out.
  const noted = state.removed.filter(({ clientId }) => !read || goesOn(clientId) || !isIn(clientId));
  return { ...state, devices, removals, removed: keptNotes(devices, noted, state.clientId) };
}

function withReply(state: ClientState, commandId: CommandId, command: Command, reply: Reply): ClientState {
  const answered = () => ({ ...state, pending: without(state.pending, commandId) });
  switch (reply.type) {
    case "welcome":
      return command.type === "hello" ? { ...answered(), clientId: reply.clientId, serviceVersion: reply.contractVersion } : applied(state, commandId, command);
    case "stateRead":
      return command.type === "readState" ? withStateRead(answered(), reply) : applied(state, commandId, command);
    case "messagesRead":
      if (command.type !== "readMessages") return applied(state, commandId, command);
      if (command.channelId !== reply.channelId) return refused(state, commandId, "unknownReply");
      return withPage(answered(), reply, command.before);
    case "endedRequestsRead":
      if (command.type !== "readEndedRequests") return applied(state, commandId, command);
      if (command.channelId !== reply.channelId) return refused(state, commandId, "unknownReply");
      return withEndedPage(answered(), reply, command.before);
    case "requestRead": {
      if (command.type !== "readRequest") return applied(state, commandId, command);
      const { requestId } = command;
      if (reply.request.requestId !== requestId) return refused(state, commandId, "unknownReply");
      if (!state.requests.some((r) => r.requestId === requestId)) return answered(); // it ended meanwhile
      const { request, approvalToken } = reply;
      return { ...answered(), details: withEntry(state.details, requestId, { request, approvalToken }), fadedDetails: without(state.fadedDetails, requestId) };
    }
    case "commandRejected":
      // Only a busy service takes the same command again: it stays pending until the caller gives
      // up. A ping has its answer: the service is there.
      return reply.reason === "busy" && command.type !== "ping"
        ? state
        : refused(state, commandId, reply.reason, {
            ...(reply.folderProblem === undefined ? {} : { folderProblem: reply.folderProblem }),
            ...(reply.botId === undefined ? {} : { botId: reply.botId }),
          });
    case "botMade": {
      if (command.type !== "makeBot") return applied(state, commandId, command);
      const { botId, channelId, folder } = reply;
      return withMade(answered(), commandId, command, { botId, channelId, folder });
    }
    case "channelMade": {
      if (command.type !== "makeChannel") return applied(state, commandId, command);
      const { channelId } = reply;
      const next = actEnds(answered(), commandId, null, { status: "done", channelId });
      // The service said before that it is there. Another device removed it since, or the news was lost: the state says which.
      return state.channels.some((c) => c.channelId === channelId) ? next : owingState(next);
    }
    case "foldersRead":
      if (command.type !== "readFolders") return applied(state, commandId, command);
      return isForgotten(state, command) ? answered() : withFolders(answered(), command.path, reply, command.after !== undefined);
    case "botSettingsRead":
      if (command.type !== "readBotSettings") return applied(state, commandId, command);
      if (reply.botId !== command.botId) return refused(state, commandId, "unknownReply");
      return { ...answered(), draft: following(state, reply.botId, workOf(reply.settings)), settings: withEntry(state.settings, reply.botId, { settings: reply.settings, stale: false, refusal: null }) };
    case "folderNoticesRead": {
      if (command.type !== "readFolderNotices" || reply.botId !== command.botId) return applied(state, commandId, command);
      const asked = state.folderNotices.get(reply.botId)?.asked ?? "";
      return { ...answered(), folderNotices: withEntry(state.folderNotices, reply.botId, { asked, notices: reply.notices }) };
    }
    case "removedBotsRead":
      return command.type === "readRemovedBots" ? withRemovedBots(answered(), reply, command.before) : applied(state, commandId, command);
    case "removedBotNoticesRead": {
      if (command.type !== "readRemovedBotNotices") return applied(state, commandId, command);
      const known = new Set(reply.notices.map((n) => n.bot.botId));
      const next = { ...answered(), removedNotices: [...reply.notices, ...state.removedNotices.filter((n) => !known.has(n.bot.botId))] };
      // A page that was asked for before the last state read says nothing of where the next one starts.
      if (command.before !== state.noticesBefore) return next;
      return { ...next, noticesBefore: reply.hasOlder ? (reply.notices[0]?.bot.botId ?? null) : null };
    }
    // This build asks for no task and no routine, so it holds none.
    case "tasksRead":
      return command.type === "readTasks" ? answered() : applied(state, commandId, command);
    case "taskRead":
      return command.type === "readTask" ? answered() : applied(state, commandId, command);
    case "routinesRead":
      return command.type === "readRoutines" ? answered() : applied(state, commandId, command);
    case "routineRunsRead":
      return command.type === "readRoutineRuns" ? answered() : applied(state, commandId, command);
    // Nor does it draw a file: it says how many a message has, and where they are seen.
    case "messageFilesRead":
      return command.type === "readMessageFiles" ? answered() : applied(state, commandId, command);
    case "routineCreated":
      return command.type === "createRoutine" ? answered() : applied(state, commandId, command);
    case "commandAccepted":
    case "devicesRemoved":
    case "deviceLinkMade":
    case "spaceMade":
    case "$unknown": // answered, and not rejected
      return applied(state, commandId, command);
  }
}

/** The draft, once it is known how the bot it starts from works, or that the service does not say. */
const following = ({ draft }: ClientState, botId: BotId, work: Partial<BotDraft>): BotDraft | null => (draft?.follows === botId ? { ...draft, ...work, follows: null } : draft);

const withMade = (state: ClientState, commandId: CommandId, command: MakeBot, made: Pick<Extract<Making, { status: "made" }>, "botId" | "channelId" | "folder">): ClientState => ({
  ...state,
  hadBots: state.hadBots === null ? null : true,
  draft: null,
  making: { commandId, command, status: "made", ...made },
});

const onFolder = (state: ClientState, path: FolderPath | undefined, change: (list: FolderList) => FolderList): ClientState => {
  const key = path ?? "";
  return { ...state, folders: withEntry(state.folders, key, change(state.folders.get(key) ?? { folders: [], more: true, refused: null })) };
};

/** A page after another, of a list that was forgotten, or begun again, while the page was on its way. */
const isForgotten = ({ folders }: ClientState, { path, after }: Extract<Command, { type: "readFolders" }>): boolean => after !== undefined && folders.get(path ?? "")?.folders.at(-1)?.name !== after;

/** The first page replaces what is held, and one after it goes behind it. */
const withFolders = (state: ClientState, path: FolderPath | undefined, { folders, more }: FoldersRead, after: boolean): ClientState =>
  onFolder(state, path, (list) => ({
    folders: after ? [...list.folders, ...folders] : folders,
    more: more && folders.length > 0, // an empty page moves nothing: asking again would not either
    refused: null,
  }));

/** The newest page replaces what is held. An older one goes in front of the bot it was read with, or nowhere when that one is gone. */
function withRemovedBots(state: ClientState, { removedBots: page, hasOlder }: RemovedBotsRead, before: BotId | undefined): ClientState {
  if (before === undefined) return { ...state, removedBots: page, olderRemoved: hasOlder };
  const at = state.removedBots?.findIndex((b) => b.botId === before) ?? -1;
  if (at < 0) return state;
  // An empty page moves nothing: asking again would not either.
  return { ...state, removedBots: [...page, ...(state.removedBots ?? []).slice(at)], olderRemoved: hasOlder && page.length > 0 };
}

/**
 * What came of the acts on a bot whose answer was lost, by what the service says of it now. What is there was done. What
 * is not there may still be on its way, until the time of the service is over. `clock`: the client's, now.
 */
export function settled(state: ClientState, clock: number): ClientState {
  if (state.status !== "live" || ![state.savings, state.pauses, state.botRemovals].some((acts: ReadonlyMap<BotId, { readonly status: string }>) => [...acts.values()].some((a) => a.status === "unsure"))) return state;
  let next = state;
  for (const [botId, saving] of state.savings) {
    if (saving.status !== "unsure") continue;
    const { commandId, command, until } = saving;
    const isDone = isAsAsked(next, command);
    if (botById(next, botId) === undefined) next = { ...next, savings: without(next.savings, botId) };
    else if (isDone === true) next = { ...next, edit: leftAfter(next, command), savings: withEntry(next.savings, botId, { commandId, command, status: "saved" }) };
    else if (clock >= until && isDone !== "unread") next = { ...next, savings: withEntry(next.savings, botId, { commandId, command, status: "failed", refusal: isDone === false ? "noAnswer" : "neverKnown" }) };
  }
  for (const [botId, { paused, ...asked }] of state.pauses) {
    if (asked.status !== "unsure") continue;
    const bot = botById(next, botId);
    if (bot === undefined) next = { ...next, pauses: without(next.pauses, botId) };
    else if ((bot.paused === true) === paused) next = { ...next, pauses: withEntry(next.pauses, botId, { paused, status: "done" }) };
    else if (clock >= asked.until) next = { ...next, pauses: withEntry(next.pauses, botId, { paused, status: "failed", refusal: "noAnswer" }) };
  }
  for (const [botId, removal] of state.botRemovals) {
    // One that is gone is told as any removal that was done.
    if (removal.status === "unsure" && clock >= removal.until && botById(next, botId) !== undefined) next = { ...next, botRemovals: withEntry(next.botRemovals, botId, { status: "failed", refusal: "noAnswer" }) };
  }
  return next;
}

/** How a bot works is read again for the changes whose time is over: the last read may be older than what the computer did, and no event says so. */
export function lostTimeOver(state: ClientState, clock: number): ClientState {
  const over = new Set([...state.savings].flatMap(([botId, s]) => (s.status === "unsure" && clock >= s.until ? [botId] : [])));
  return over.size === 0 ? state : { ...state, settings: new Map([...state.settings].map(([id, s]) => [id, over.has(id) ? { ...s, stale: true, refusal: null } : s])) };
}

/** When the time of the next lost answer is over, or null when none waits. */
export function nextLostAt({ savings, pauses, botRemovals }: ClientState, clock: number): number | null {
  const ends = [...savings.values(), ...pauses.values(), ...botRemovals.values()].flatMap((act) => (act.status === "unsure" && act.until > clock ? [act.until] : []));
  return ends.length === 0 ? null : Math.min(...ends);
}

/** The notice the service shows of a bot, whether it is still in the space or not. */
export const noticeOf = (state: ClientState, botId: BotId) =>
  (state.bots.find((b) => b.botId === botId) ?? state.removedBots?.find((b) => b.botId === botId))?.folderNotice ?? state.removedNotices.find((n) => n.bot.botId === botId)?.notice;

const milliseconds = (at: Timestamp | undefined): number => (at === undefined ? 0 : Date.parse(at) || 0);

/**
 * The removed bots held that come before those of a state, which has only the last ones: their conversations are still
 * there to be read. Their notices come apart (`removedBotNotices`). None when no bot is in both: what is between is not known.
 */
const olderThan = ([first]: readonly RemovedBot[], held: readonly RemovedBot[]): readonly RemovedBot[] =>
  held.slice(0, Math.max(0, held.findIndex((b) => b.botId === first?.botId))).map((bot) => {
    const older = { ...bot };
    delete older.folderNotice;
    return older;
  });

/** Replaces everything the service owns. What was on screen stays there, faded, until it is read again. */
function withStateRead(state: ClientState, read: StateRead): ClientState {
  const open = new Set(read.requests.map((r) => r.requestId));
  const channels = new Set(read.channels.map((c) => c.channelId));
  const older = olderThan(read.removedBots ?? [], state.removedBots ?? []);
  const removedBots = read.removedBots === undefined ? null : [...older, ...read.removedBots];
  const readable = new Set([...channels, ...(removedBots ?? []).map((b) => b.channelId)]);
  const missed = state.requests.filter((r) => !open.has(r.requestId)).map((request) => endedNow(state, request, null));
  const faded = new Map(state.faded);
  for (const channelId of state.histories.keys()) faded.set(channelId, shownHistory(state, channelId)?.messages ?? []);
  const { link } = state;
  // What the owner's own list says of a link that ended meanwhile is not enough to say that it was used: another tab of
  // this browser is the same client, and the new device may have come in by its link.
  const isOver = link?.step === "open" && link.linkId !== read.openLinkId;
  // Asked on a connection that ended with no answer, and the link is still open.
  const computer: ComputerState = read.computer ?? "reachable";
  const notCancelled = link?.step === "open" && link.cancel === "asked" ? { ...link, cancel: "noAnswer" as const } : link;
  const isHeldBack = (channelId: ChannelId) => {
    const botIds = read.channels.find((c) => c.channelId === channelId)?.botIds;
    return botIds !== undefined && (computer === "unreachable" || read.bots.some((b) => botIds.includes(b.botId) && holdsMessages(b)));
  };
  return {
    ...(read.devices === undefined ? { ...state, devices: null } : withDevices(state, read.devices, true)),
    link: isOver ? { step: "ended", linkId: link.linkId, ending: { how: "over" }, at: null } : notCancelled,
    status: "live",
    closed: null,
    position: read.position,
    owed: { state: false, pages: new Set() },
    space: read.space,
    spaceFull: read.spaceFull ?? null,
    abilities: new Set(read.abilities?.filter((a) => typeof a === "string")),
    hadBots: read.hadBots ?? null,
    spaces: read.spaces ?? [],
    computerAway: computer === "unreachable",
    owner: read.owner,
    bots: read.bots,
    channels: read.channels,
    removedBots,
    removedNotices: read.removedBotNotices ?? [],
    noticesBefore: read.olderRemovedBotNotices === true ? (read.removedBotNotices?.[0]?.bot.botId ?? null) : null,
    recent: [...read.channels].sort((a, b) => milliseconds(b.lastMessage?.sentAt) - milliseconds(a.lastMessage?.sentAt)).map((c) => c.channelId),
    histories: new Map(),
    faded: only(faded, (id) => readable.has(id)),
    requests: read.requests,
    details: new Map(),
    fadedDetails: only(new Map([...state.fadedDetails, ...state.details]), (id) => open.has(id)),
    ended: [...state.ended, ...missed].slice(-ENDED_HELD),
    endedPages: new Map([...state.endedPages].filter(([id]) => channels.has(id)).map(([id, page]) => [id, { ...page, stale: true }])),
    away: read.away,
    answers: only(state.answers, (id) => open.has(id)),
    pageRefusals: new Map(),
    requestRefusals: new Map(),
    olderRemoved: older.length > 0 ? state.olderRemoved : read.olderRemovedBots === true,
    // The bots are as they were after all that was accepted.
    pauses: only(state.pauses, (id) => read.bots.some((b) => b.botId === id)),
    botRemovals: only(state.botRemovals, (id, { status }) => status !== "accepted" || !read.bots.some((b) => b.botId === id)),
    edit: state.edit !== null && read.bots.some((b) => b.botId === state.edit?.botId) ? state.edit : null,
    settings: new Map([...state.settings].map(([id, s]) => [id, { ...s, stale: true, refusal: null }])),
    waitingFull: new Set([...state.waitingFull].filter(isHeldBack)),
    channelActs: new Map([...state.channelActs].map(([of, act]) => [of, foundOut(state, read.channels, act)])),
  };
}

/** A removal that was asked for on a connection that ended with no answer: the list of channels says what came of it. */
function foundOut({ pending }: ClientState, channels: readonly Channel[], act: ChannelAct): ChannelAct {
  if (act.status !== "sending" || act.command.type !== "removeChannel" || (act.commandId !== null && pending.has(act.commandId))) return act;
  const { commandId, command, name } = act;
  const { channelId } = command;
  const over: Over = channels.some((c) => c.channelId === channelId) ? { status: "failed", refusal: "noAnswer" } : { status: "done", channelId };
  return { commandId, command, name, ...over };
}

function withPage(was: ClientState, { channelId, messages, hasOlder, removedBots = [] }: MessagesRead, before: MessageId | undefined): ClientState {
  const state = removedBots.length === 0 ? was : { ...was, faces: new Map([...was.faces, ...removedBots.map((face) => [face.botId, face] as const)]) };
  // The conversation of a removed bot is left to read, and is no channel of the space.
  if (!state.channels.some((c) => c.channelId === channelId) && !state.removedBots?.some((b) => b.channelId === channelId)) return state;
  const mine = new Set(messages.flatMap((m) => m.commandId ?? []));
  if (before === undefined) {
    const pages = new Set(state.owed.pages);
    pages.delete(channelId);
    const shown = shownHistory(state, channelId)?.messages;
    const newest = messages.at(-1)?.messageId ?? null;
    return settleFaded(
      {
        ...state,
        owed: { ...state.owed, pages },
        histories: withEntry(state.histories, channelId, { messages, hasOlder }),
        faded: shown === undefined ? state.faded : withEntry(state.faded, channelId, shown),
        // The service took an accepted message in before it made this page: the page holds it, or messages newer than it.
        outgoing: state.outgoing.filter((o) => o.channelId !== channelId || (o.status !== "accepted" && !mine.has(o.commandId))),
        // A request that ended before any message was held goes after the ones just read.
        ended: shown === undefined ? state.ended.map((e) => (e.request.channelId === channelId && e.after === null ? { ...e, after: newest } : e)) : state.ended,
      },
      channelId,
    );
  }
  const history = state.histories.get(channelId);
  const at = history?.messages.findIndex((m) => m.messageId === before) ?? -1;
  if (history === undefined || at < 0) return state; // the page's place is gone
  return settleFaded(
    {
      ...state,
      histories: withEntry(state.histories, channelId, {
        messages: [...messages, ...history.messages.slice(at)],
        hasOlder: hasOlder && messages.length > 0, // an empty page moves nothing: asking again would not either
      }),
      outgoing: state.outgoing.filter((o) => !mine.has(o.commandId)),
    },
    channelId,
  );
}

/** The newest page replaces what is held. An older one goes in front of the request it was read with, or nowhere when that one is gone. */
function withEndedPage(state: ClientState, { channelId, requests, hasOlder }: EndedRequestsRead, before: BotRequestId | undefined): ClientState {
  if (channelById(state, channelId) === undefined) return state;
  if (before === undefined) return { ...state, endedPages: withEntry(state.endedPages, channelId, { requests, hasOlder, stale: false }) };
  const page = state.endedPages.get(channelId);
  const at = page?.requests.findIndex((e) => e.request.requestId === before) ?? -1;
  if (page === undefined || page.stale || at < 0) return state;
  const held = page.requests.slice(at);
  const known = new Set(held.map((e) => e.request.requestId));
  const older = requests.filter((e) => !known.has(e.request.requestId));
  // A page that brings nothing moves nothing: asking again would not either.
  return { ...state, endedPages: withEntry(state.endedPages, channelId, { requests: [...older, ...held], hasOlder: hasOlder && older.length > 0, stale: false }) };
}

/**
 * A request that ended takes its place among those held, by when it was opened. One older than
 * all of them stays out while older ones are still to be read: it comes with their page, and the
 * next read goes back from where the page starts.
 */
function withEnded(page: EndedPage, ended: EndedAsRead): EndedPage {
  const opened = milliseconds(ended.request.openedAt);
  const others = page.requests.filter((e) => e.request.requestId !== ended.request.requestId);
  const at = others.findIndex((e) => milliseconds(e.request.openedAt) > opened);
  if (at === 0 && page.hasOlder) return page;
  const requests = at < 0 ? [...others, ended] : [...others.slice(0, at), ended, ...others.slice(at)];
  const extra = Math.max(0, requests.length - Math.max(MESSAGES_HELD, page.requests.length));
  return { ...page, requests: requests.slice(extra), hasOlder: page.hasOlder || extra > 0 };
}

/** Drops the faded messages of a channel once its history reaches past them, or does not meet them. */
function settleFaded(state: ClientState, channelId: ChannelId): ClientState {
  return fadedBefore(state, channelId).length > 0 ? state : { ...state, faded: without(state.faded, channelId) };
}

/** The faded messages older than the history held. */
function fadedBefore(state: ClientState, channelId: ChannelId): readonly Message[] {
  const faded = state.faded.get(channelId) ?? [];
  const history = state.histories.get(channelId);
  if (history === undefined) return faded;
  const first = history.messages[0]?.messageId;
  return history.hasOlder ? faded.slice(0, Math.max(0, faded.findIndex((m) => m.messageId === first))) : [];
}

// Events

const owingState = (state: ClientState): ClientState => (state.owed.state ? state : { ...state, owed: { ...state.owed, state: true } });
const owingPage = (state: ClientState, channelId: ChannelId): ClientState => ({
  ...state,
  owed: { ...state.owed, pages: new Set(state.owed.pages).add(channelId) },
});

/** `state` with the event applied. An event that names what the client should hold and does not owes a state read. */
function withEvent(state: ClientState, event: Event, at: Timestamp): ClientState {
  switch (event.type) {
    case "messageCreated":
      return withMessage(event.message.author.kind === "bot" ? withSign(state, event.message.author.botId, at) : state, event.message);
    case "messageAppended":
      return onWriting(state, event.channelId, event.messageId, (message) => {
        const length = codePoints(message.text);
        const end = event.offset + codePoints(event.text);
        if (event.offset === length && end <= TEXT_MAX) return { ...message, text: message.text + event.text };
        return end <= length ? message : "lost";
      });
    case "messageFinished":
      return onWriting(state, event.channelId, event.messageId, (message) => (codePoints(message.text) === event.length ? { ...message, state: "complete" } : "lost"));
    case "messageFailed": {
      const failure = event.reason === undefined ? {} : { failure: event.reason };
      return onWriting(state, event.channelId, event.messageId, (message) =>
        codePoints(message.text) === event.length ? { ...message, state: "failed", ...failure } : "lost",
      );
    }
    case "channelPreviewChanged": {
      const { channelId, preview } = event;
      const next = onChannel(state, channelId, (channel) => ({ ...channel, lastMessage: preview }));
      return next.channels === state.channels ? next : { ...next, recent: [channelId, ...state.recent.filter((id) => id !== channelId)] };
    }
    case "unreadChanged":
      return onChannel(state, event.channelId, (channel) => ({ ...channel, unread: event.unread, readUpTo: event.readUpTo }));
    case "botChanged": {
      const { bot } = event;
      const known = botById(state, bot.botId) !== undefined;
      const read = state.settings.get(bot.botId);
      return {
        ...state,
        hadBots: state.hadBots === null ? null : true,
        settings: read === undefined ? state.settings : withEntry(state.settings, bot.botId, { ...read, stale: true }), // no event says how it works
        waitingFull: holdsMessages(bot) || state.computerAway ? state.waitingFull : new Set([...state.waitingFull].filter((id) => channelById(state, id)?.botIds.includes(bot.botId) !== true)),
        bots: known ? state.bots.map((b) => (b.botId === bot.botId ? bot : b)) : [...state.bots, bot],
      };
    }
    case "botActivityChanged":
      if (botById(state, event.botId) === undefined) return owingState(state);
      return { ...(event.activity === "idle" || event.activity === "paused" ? state : withSign(state, event.botId, at)), bots: state.bots.map((b) => (b.botId === event.botId ? { ...b, activity: event.activity } : b)) };
    case "botRequestOpened": {
      const { request } = event;
      const known = botById(state, request.botId) !== undefined && channelById(state, request.channelId) !== undefined;
      const next = known ? state : owingState(state);
      return state.requests.some((r) => r.requestId === request.requestId) ? next : { ...next, requests: [...state.requests, request] };
    }
    case "botRequestResolved": {
      const { requestId, resolution } = event;
      const request = state.requests.find((r) => r.requestId === requestId);
      if (request === undefined) return owingState(state);
      const page = state.endedPages.get(request.channelId);
      return {
        ...state,
        endedPages: page === undefined ? state.endedPages : withEntry(state.endedPages, request.channelId, withEnded(page, { request, resolution })),
        requests: state.requests.filter((r) => r !== request),
        details: without(state.details, requestId),
        fadedDetails: without(state.fadedDetails, requestId),
        requestRefusals: without(state.requestRefusals, requestId),
        answers: without(state.answers, requestId),
        ended: [...state.ended, endedNow(state, request, resolution)].slice(-ENDED_HELD),
      };
    }
    case "awayDismissed":
      return state.away?.since === event.since ? { ...state, away: { ...state.away, dismissed: true } } : state;
    case "spaceFullChanged":
      return state.spaceFull === event.full ? state : { ...state, spaceFull: event.full };
    case "devicesChanged":
      return withDevices(state, event.devices, false);
    case "deviceLinkEnded": {
      const { link } = state;
      if (link === null || !("linkId" in link) || link.linkId !== event.linkId) return state;
      const asked = link.step === "open" ? link.cancel === "asked" : link.ending.how === "cancelledHere";
      const ending = asked && event.ending.how === "cancelled" ? { how: "cancelledHere" as const } : endingOf(event.ending, link.step === "open" ? link.known : null);
      return { ...state, link: { step: "ended", linkId: link.linkId, ending, at } };
    }
    case "channelChanged": {
      const { channel } = event;
      const known = channelById(state, channel.channelId) !== undefined;
      if (known) return { ...state, channels: state.channels.map((c) => (c.channelId === channel.channelId ? channel : c)) };
      // At its place in `recent` by what a state read gives: one with no message yet is the last.
      const recent = channel.lastMessage === null ? [...state.recent, channel.channelId] : [channel.channelId, ...state.recent];
      return { ...state, channels: [...state.channels, channel], recent };
    }
    case "channelRemoved": {
      const { channelId } = event;
      return {
        ...withoutChannel(state, channelId),
        histories: without(state.histories, channelId),
        faded: without(state.faded, channelId),
        endedPages: without(state.endedPages, channelId),
        pageRefusals: without(state.pageRefusals, channelId),
        outgoing: state.outgoing.filter((o) => o.channelId !== channelId),
      };
    }
    case "botRemoved":
      return withBotRemoved(state, event.bot);
    case "spacesChanged":
      return { ...state, spaces: event.spaces };
    case "computerChanged":
      return { ...state, computerAway: event.computer === "unreachable", waitingFull: event.computer === "unreachable" ? state.waitingFull : new Set() };
    // An update, which `received` takes. A task or a routine, of which this build shows none. Version 1 kinds, which a service from version 2 on does not send, and kinds this build
    // does not know.
    case "updateChanged":
    case "taskChanged":
    case "routineChanged":
    case "routineRemoved":
    case "routineRunChanged":
    case "messageFilesChanged":
    case "messageAdded":
    case "messageDelta":
    case "taskStateChanged":
    case "authorizationPending":
    case "$unknown":
      return state;
  }
}

const withSign = (state: ClientState, botId: BotId, at: Timestamp): ClientState => ({ ...state, signs: withEntry(state.signs, botId, milliseconds(at)) });

const withoutChannel = (state: ClientState, channelId: ChannelId): ClientState => ({
  ...state,
  channels: state.channels.filter((c) => c.channelId !== channelId),
  recent: state.recent.filter((id) => id !== channelId),
});

/**
 * The bot left the space, or a notice of one that had left was dismissed. One that this client does not hold was removed
 * before those it does, and comes with their page.
 */
function withBotRemoved(state: ClientState, bot: RemovedBot): ClientState {
  const removed = state.removedBots ?? [];
  const isHeld = removed.some((b) => b.botId === bot.botId);
  const leaves = !isHeld && botById(state, bot.botId) !== undefined;
  const removedBots = isHeld ? removed.map((b) => (b.botId === bot.botId ? bot : b)) : leaves ? [...removed, bot] : state.removedBots;
  const removedNotices = state.removedNotices.flatMap((n) => (n.bot.botId !== bot.botId ? [n] : bot.folderNotice === undefined ? [] : [{ ...n, notice: bot.folderNotice }]));
  return withoutChannel(
    {
      ...state,
      removedBots,
      removedNotices,
      bots: state.bots.filter((b) => b.botId !== bot.botId),
      edit: state.edit?.botId === bot.botId ? null : state.edit,
      settings: without(state.settings, bot.botId),
      pauses: without(state.pauses, bot.botId),
    },
    bot.channelId,
  );
}

function endingOf(ending: DeviceLinkEnding, known: ReadonlySet<ClientId> | null): LinkEnding {
  switch (ending.how) {
    case "used":
      return { how: "used", clientId: ending.clientId, again: known?.has(ending.clientId) === true };
    case "expired":
    case "cancelled":
    case "replaced":
      return { how: ending.how };
    case "$unknown":
      return { how: "over" };
  }
}

function withMessage(state: ClientState, message: Message): ClientState {
  const { channelId, messageId, author, commandId } = message;
  if (channelById(state, channelId) === undefined) return owingState(state);
  let next = state;
  if (author.kind === "bot" && botById(state, author.botId) === undefined) next = owingState(next);
  if (commandId !== undefined && state.outgoing.some((o) => o.commandId === commandId)) {
    next = { ...next, outgoing: state.outgoing.filter((o) => o.commandId !== commandId) };
  }
  const history = state.histories.get(channelId);
  if (history === undefined) return next;
  const messages = [...history.messages.filter((m) => m.messageId !== messageId), message];
  const extra = Math.max(0, messages.length - Math.max(MESSAGES_HELD, history.messages.length));
  return { ...next, histories: withEntry(state.histories, channelId, { messages: messages.slice(extra), hasOlder: history.hasOlder || extra > 0 }) };
}

function onChannel(state: ClientState, channelId: ChannelId, change: (channel: Channel) => Channel): ClientState {
  if (channelById(state, channelId) === undefined) return owingState(state);
  return { ...state, channels: state.channels.map((c) => (c.channelId === channelId ? change(c) : c)) };
}

/** Changes a message being written. `lost`: a piece before this event never arrived, so its page is owed. */
function onWriting(state: ClientState, channelId: ChannelId, messageId: MessageId, change: (message: Message) => Message | "lost"): ClientState {
  if (channelById(state, channelId) === undefined) return owingState(state);
  const history = state.histories.get(channelId);
  const message = history?.messages.find((m) => m.messageId === messageId);
  // Not held: an older message, or a page not read yet. Not being written: a second end.
  if (history === undefined || message?.state !== "writing") return state;
  const changed = change(message);
  if (changed === "lost") return owingPage(state, channelId);
  if (changed === message) return state;
  return { ...state, histories: withEntry(state.histories, channelId, { ...history, messages: history.messages.map((m) => (m === message ? changed : m)) }) };
}

const endedNow = (state: ClientState, request: RequestSummary, resolution: Resolution | null): EndedRequest => ({
  request,
  resolution,
  after: shownHistory(state, request.channelId)?.messages.at(-1)?.messageId ?? null,
});

function fadeDetail(state: ClientState, requestId: BotRequestId): ClientState {
  const detail = state.details.get(requestId);
  if (detail === undefined) return state;
  return { ...state, details: without(state.details, requestId), fadedDetails: withEntry(state.fadedDetails, requestId, detail) };
}

// Answers

type Known<T> = Exclude<T, { readonly raw: string }>;

/** A part of version 5 that a service does or does not do yet, and that this build knows. */
export type KnownAbility = Known<Ability>;

/** An answer that lets the bot go on. */
export type Approving = Known<Approval>;
/** An answer that stops or skips what the bot asks. */
export type Refusing = Known<ContractRefusal>;

/**
 * The answers a client may offer for a request it read: every refusal it knows, and the approvals
 * only when it knows the kind of the detail, so it can show all of it. `reply` answers questions
 * and nothing else.
 */
export function offeredAnswers({ detail, approvals, refusals }: BotRequest): { approvals: readonly Approving[]; refusals: readonly Refusing[] } {
  const fits = (a: Approving) => detail.kind !== "$unknown" && (a === "reply") === (detail.kind === "questions");
  return {
    approvals: approvals.filter((a) => typeof a === "string").filter(fits),
    refusals: refusals.filter((r) => typeof r === "string"),
  };
}

// Selectors

/** The owner asked for something, and the service did not answer yet. */
export const awaitsAnswer = ({ pending }: ClientState): boolean => [...pending.values()].some((command) => !isRead(command));

export const botById = (state: ClientState, botId: BotId): Bot | undefined => state.bots.find((b) => b.botId === botId);

export const channelById = (state: ClientState, channelId: ChannelId): Channel | undefined => state.channels.find((c) => c.channelId === channelId);

/** The first contract version with the notices of folders, and the abilities. */
export const ABILITIES_SINCE = 5;

/** The service does this part of version 5. One of version 4 names no part, and does none. */
export const offers = (state: ClientState, ability: KnownAbility): boolean => (state.serviceVersion ?? 0) >= ABILITIES_SINCE && state.abilities.has(ability);

/** The devices that came in and that the owner did not dismiss yet, the one that came first first. */
export function newcomers({ devices, clientId, pending }: ClientState): readonly Device[] {
  const dismissed = new Set([...pending.values()].flatMap((c) => (c.type === "noticeDevice" ? [c.clientId] : [])));
  return (devices ?? []).filter((d) => !d.noticed && d.clientId !== clientId && !dismissed.has(d.clientId));
}

/** The owner's texts on their way to a channel, oldest first. One part that stopped is the state of its text. */
export function outgoingTexts(state: ClientState, channelId: ChannelId): OutgoingText[] {
  const texts = new Map<CommandId, OutgoingText>();
  for (const part of state.outgoing) {
    if (part.channelId !== channelId) continue;
    const { textId: id } = part;
    const before = texts.get(id);
    const text = (before?.text ?? "") + part.text;
    if (part.status === "failed") texts.set(id, before?.status === "failed" ? { ...before, text } : { id, text, status: "failed", refusal: part.refusal });
    else texts.set(id, before === undefined || before.status === "accepted" ? { id, text, status: part.status } : { ...before, text });
  }
  return [...texts.values()];
}

/**
 * Whether the owner made a message or an answer of their own that the service did not take, as far as this client
 * knows. To approve or refuse with nothing more is a press, and not a text.
 */
export const hasUnsentText = ({ outgoing, answers }: ClientState): boolean =>
  outgoing.some(({ status }) => status !== "accepted") ||
  [...answers.values()].some(({ status, reply }) => status !== "accepted" && (reply.answer === "reply" || reply.answer === "denyWithNote"));

/** The messages to show for a channel: the history held, under what is still being read again. */
export function shownHistory(state: ClientState, channelId: ChannelId): History | undefined {
  const history = state.histories.get(channelId);
  const faded = fadedBefore(state, channelId);
  if (history === undefined) return state.faded.has(channelId) ? { messages: faded, hasOlder: false } : undefined;
  return faded.length === 0 ? history : { messages: [...faded, ...history.messages], hasOlder: history.hasOlder };
}

const newestBefore = (messages: readonly Message[], opened: number): MessageId | null => messages.findLast((m) => milliseconds(m.sentAt) <= opened)?.messageId ?? null;

/**
 * The requests of a channel that ended, by the message each one's line goes after; null: before
 * every message shown. The line goes where the bot asked, which the service says. When it does
 * not, the line goes where this client saw the request end, and else by the times. One whose
 * place is older than what is held is left out until the page with its message is read.
 */
export function endedLines(state: ClientState, channelId: ChannelId): ReadonlyMap<MessageId | null, readonly EndedHere[]> {
  const { messages, hasOlder } = shownHistory(state, channelId) ?? { messages: [], hasOlder: true };
  const held = new Set(messages.map((m) => m.messageId));
  const watched = new Map(state.ended.filter((e) => e.request.channelId === channelId).map((e) => [e.request.requestId, e]));
  const kept = state.endedPages.get(channelId)?.requests ?? [];
  const known = new Set(kept.map((e) => e.request.requestId));
  const all: readonly Omit<EndedRequest, "after">[] = [...kept, ...[...watched.values()].filter((e) => !known.has(e.request.requestId))];
  const lines = new Map<MessageId | null, EndedHere[]>();
  for (const { request, resolution } of [...all].sort((a, b) => milliseconds(a.request.openedAt) - milliseconds(b.request.openedAt))) {
    const seen = watched.get(request.requestId);
    let after: MessageId | null;
    if (request.place === undefined && seen !== undefined) after = seen.after;
    else {
      after = request.place === undefined ? newestBefore(messages, milliseconds(request.openedAt)) : request.place.after;
      if (after === null || !held.has(after)) {
        if (hasOlder) continue;
        after = null;
      }
    }
    lines.set(after, [...(lines.get(after) ?? []), { request, resolution, watched: seen !== undefined }]);
  }
  return lines;
}

/** How a request ended, as far as this client knows. */
export function endedRequest(state: ClientState, { requestId, channelId }: RequestSummary): Omit<EndedRequest, "after"> | undefined {
  return state.endedPages.get(channelId)?.requests.find((e) => e.request.requestId === requestId) ?? state.ended.find((e) => e.request.requestId === requestId);
}

/**
 * The oldest ended request held of a channel, when older ones may belong among the messages held:
 * with every message of the channel held, all of them do.
 */
export function endedBefore(state: ClientState, channelId: ChannelId): BotRequestId | undefined {
  const page = state.endedPages.get(channelId);
  const first = page?.requests[0]?.request;
  const history = state.histories.get(channelId);
  if (!page?.hasOlder || page.stale || first === undefined || history === undefined) return undefined;
  const message = history.hasOlder ? history.messages[0] : undefined;
  return message === undefined || milliseconds(first.openedAt) >= milliseconds(message.sentAt) ? first.requestId : undefined;
}
