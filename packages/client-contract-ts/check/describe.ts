// The kinds a decoded envelope holds, as one line. Mirrors label.rs in crates/client-contract:
// every union tag and enum value on the way down, with `?` in front of an unknown one.
//
// Every switch is exhaustive and ends in `exhaustive`, so a new kind in the contract stops this
// file from compiling. `client-contract-check` proves it by compiling it against a grown schema.

import {
  BotId,
  ChannelId,
  type Ability,
  type Acts,
  type Approval,
  type Author,
  type AwayKind,
  type AwayNotice,
  type Bot,
  type BotActivity,
  type BotColor,
  type BotRequest,
  type BotTrouble,
  type Channel,
  type Cheek,
  type CommandEnvelope,
  type CommandRejection,
  type ComputerState,
  type Decision,
  type Device,
  type DeviceLinkEnding,
  type EntryRefused,
  type EventEnvelope,
  type Eyes,
  type FailureReason,
  type FileMissing,
  type FileState,
  type FolderChoice,
  type FolderEntry,
  type FolderProblem,
  type FolderState,
  type Look,
  type Message,
  type MessageFile,
  type MessageState,
  type Mouth,
  type NeedsComputer,
  type Publishes,
  type Refusal,
  type RemovedBot,
  type RemovedBotNotice,
  type ReplyEnvelope,
  type RequestAnswer,
  type RequestDetail,
  type RequestKind,
  type RequestReply,
  type RequestSummary,
  type Resolution,
  type Shape,
  type Strength,
  type Routine,
  type RoutineRun,
  type RoutineSchedule,
  type RoutineState,
  type RunProgress,
  type Weekday,
  type PauseReason,
  type RoutineWriting,
  type RunCause,
  type RunObstacle,
  type SuspendReason,
  type Task,
  type TaskFailure,
  type TaskOutcome,
  type TaskState,
  type Temperament,
  type Update,
  type UpdatePhase,
  type UpdateProblem,
  type UpdateResult,
} from "../src/index.ts";

const exhaustive = (value: never): never => {
  throw new Error(`unhandled ${JSON.stringify(value)}`);
};

const unknown = (raw: Readonly<Record<string, unknown>>, tag: string): string => `?${String(raw[tag] ?? "")}`;

export function describeCommand(envelope: CommandEnvelope): string {
  const command = envelope.command;
  switch (command.type) {
    case "postMessage":
      return "postMessage";
    case "answerAuthorization":
      return `answerAuthorization ${decision(command.decision)}`;
    case "renameBot":
      return "renameBot";
    case "readMessages":
      return "readMessages";
    case "markRead":
      return "markRead";
    case "answerBotRequest":
      return `answerBotRequest ${reply(command.reply)}`;
    case "hello":
    case "readState":
    case "readRequest":
    case "dismissAway":
    case "ping":
    case "readEndedRequests":
    case "removeDevice":
    case "noticeDevice":
    case "makeDeviceLink":
    case "endDeviceLink":
    case "readFolders":
    case "readBotSettings":
    case "noticeBots":
    case "readFolderNotices":
    case "pauseBot":
    case "resumeBot":
    case "removeBot":
    case "readRemovedBots":
    case "readRemovedBotNotices":
    case "makeChannel":
    case "editChannel":
    case "removeChannel":
    case "makeSpace":
    case "renameSpace":
    case "removeSpace":
    case "lookForUpdate":
    case "startUpdate":
    case "leaveUpdate":
    case "dismissUpdateNotice":
    case "readTasks":
    case "readTask":
    case "cancelTask":
    case "readRoutines":
    case "readMessageFiles":
    case "readRoutineRuns":
    case "pauseRoutine":
    case "resumeRoutine":
    case "runRoutine":
    case "removeRoutine":
    case "dismissRoutineNotice":
      return command.type;
    case "createRoutine":
    case "changeRoutine":
      return `${command.type} ${schedule(command.plan.schedule)}`;
    case "makeBot":
      return `makeBot ${look(command.look)} ${folderChoice(command.folder)} ${settings(command)}`;
    case "editBot":
      return [
        "editBot",
        ...(command.look === undefined ? [] : [look(command.look)]),
        ...(command.folder === undefined ? [] : [folderChoice(command.folder)]),
        settings(command),
      ].join(" ");
    case "$unknown":
      return unknown(command.raw, "type");
    default:
      return exhaustive(command);
  }
}

export function describeEvent(envelope: EventEnvelope): string {
  const event = envelope.event;
  switch (event.type) {
    case "messageAdded":
      return `messageAdded ${author(event.author)}`;
    case "messageDelta":
      return "messageDelta";
    case "taskStateChanged":
      return `taskStateChanged ${taskState(event.state)}`;
    case "authorizationPending":
      return "authorizationPending";
    case "messageCreated":
      return `messageCreated ${message(event.message)}`;
    case "messageAppended":
    case "messageFinished":
    case "unreadChanged":
    case "awayDismissed":
    case "spaceFullChanged":
    case "channelRemoved":
    case "spacesChanged":
      return event.type;
    case "devicesChanged":
      return ["devicesChanged", ...event.devices.map(device)].join(" ");
    case "channelChanged":
      return `channelChanged ${channel(event.channel)}`;
    case "botRemoved":
      return `botRemoved ${removedBot(event.bot)}`;
    case "computerChanged":
      return `computerChanged ${computer(event.computer)}`;
    case "updateChanged":
      return `updateChanged ${update(event.update)}`;
    case "taskChanged":
      return `taskChanged ${task(event.task)}`;
    case "routineChanged":
      return `routineChanged ${routine(event.routine)}`;
    case "routineRemoved":
      return event.type;
    case "routineRunChanged":
      return `routineRunChanged ${run(event.run)}`;
    case "messageFilesChanged":
      return ["messageFilesChanged", ...event.files.map(file)].join(" ");
    case "deviceLinkEnded":
      return `deviceLinkEnded ${ending(event.ending)}`;
    case "messageFailed":
      return withFailure("messageFailed", event.reason);
    case "botRequestOpened":
      return withKind("botRequestOpened", event.request);
    case "channelPreviewChanged":
      return `channelPreviewChanged ${author(event.preview.author)}`;
    case "botChanged":
      return `botChanged ${bot(event.bot)}`;
    case "botActivityChanged":
      return `botActivityChanged ${activity(event.activity)}`;
    case "botRequestResolved":
      return `botRequestResolved ${resolution(event.resolution)}`;
    case "$unknown":
      return unknown(event.raw, "type");
    default:
      return exhaustive(event);
  }
}

export function describeReply(envelope: ReplyEnvelope): string {
  const reply = envelope.reply;
  switch (reply.type) {
    case "welcome":
    case "commandAccepted":
    case "devicesRemoved":
    case "deviceLinkMade": // never the code
    case "botMade": // never the name of a folder
    case "channelMade":
    case "spaceMade":
      return reply.type;
    case "tasksRead":
      return ["tasksRead", ...reply.tasks.map(task), ...(reply.removedBots ?? []).map((b) => `by ${look(b.look)}`)].join(" ");
    case "routinesRead":
      return ["routinesRead", ...reply.routines.map(routine), ...(reply.removedBots ?? []).map((b) => `by ${look(b.look)}`)].join(" ");
    case "messageFilesRead":
      return ["messageFilesRead", ...reply.files.map(file)].join(" ");
    case "routineRunsRead":
      return ["routineRunsRead", ...reply.runs.map(run), ...(reply.removedBots ?? []).map((b) => `by ${look(b.look)}`)].join(" ");
    case "routineCreated":
      return reply.type;
    case "taskRead":
      return ["taskRead", task(reply.task), ...(reply.removedBots ?? []).map((b) => `by ${look(b.look)}`)].join(" ");
    case "stateRead":
      return [
        "stateRead",
        ...reply.bots.map(bot),
        ...reply.channels.map(channel),
        ...reply.requests.map((r) => withKind("request", r)),
        away(reply.away),
        ...(reply.devices ?? []).map(device),
        ...(reply.removedBots ?? []).map(removedBot),
        ...(reply.removedBotNotices ?? []).map(removedBotNotice),
        ...(reply.computer === undefined ? [] : [computer(reply.computer)]),
        ...(reply.abilities ?? []).map(ability),
        ...(reply.update === undefined ? [] : [update(reply.update)]),
      ].join(" ");
    case "messagesRead":
      return ["messagesRead", ...reply.messages.map(message), ...(reply.removedBots ?? []).map((b) => `by ${look(b.look)}`)].join(" ");
    case "foldersRead":
      return ["foldersRead", ...reply.folders.map(folder)].join(" ");
    case "botSettingsRead":
      return `botSettingsRead ${settings(reply.settings)}`;
    case "removedBotsRead":
      return ["removedBotsRead", ...reply.removedBots.map(removedBot)].join(" ");
    case "folderNoticesRead":
      return reply.type; // never the name of a folder
    case "removedBotNoticesRead":
      return ["removedBotNoticesRead", ...reply.notices.map(removedBotNotice)].join(" ");
    case "endedRequestsRead":
      return ["endedRequestsRead", ...reply.requests.map((r) => `${withKind("request", r.request)} ${resolution(r.resolution)}`), ...(reply.removedBots ?? []).map((b) => `by ${look(b.look)}`)].join(" ");
    case "requestRead":
      return `requestRead ${reply.approvalToken} ${request(reply.request)}`;
    case "commandRejected":
      return ["commandRejected", rejection(reply.reason), ...(reply.folderProblem === undefined ? [] : [folderProblem(reply.folderProblem)])].join(" ");
    case "$unknown":
      return unknown(reply.raw, "type");
    default:
      return exhaustive(reply);
  }
}

function file(value: MessageFile): string {
  const words = ["file", fileState(value.state)];
  if (value.picture !== undefined) words.push("picture");
  if (value.missing !== undefined) words.push(fileMissing(value.missing));
  return words.join(" ");
}

function fileState(value: FileState): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "coming":
    case "ready":
    case "missing":
      return value;
    default:
      return exhaustive(value);
  }
}

function fileMissing(value: FileMissing): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "notFound":
    case "outside":
    case "notShown":
    case "tooLarge":
    case "noRoom":
    case "removed":
    case "unavailable":
      return value;
    default:
      return exhaustive(value);
  }
}

// The words, and the reason after them when there is one: version 2 had none.
function withFailure(words: string, reason: FailureReason | undefined): string {
  return reason === undefined ? words : `${words} ${failure(reason)}`;
}

function failure(value: FailureReason): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "stopped":
    case "spaceFull":
    case "tooLong":
    case "unreadable":
    case "silent":
    case "serviceRestarted":
      return value;
    default:
      return exhaustive(value);
  }
}

// The words, and the request's kind after them when there is one: version 2 had none.
function withKind(words: string, request: RequestSummary): string {
  return request.kind === undefined ? words : `${words} ${requestKind(request.kind)}`;
}

function requestKind(value: RequestKind): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "runCommand":
    case "readFiles":
    case "changeFiles":
    case "appPermission":
    case "appAccess":
    case "questions":
      return value;
    default:
      return exhaustive(value);
  }
}

function author(value: Author): string {
  switch (value.kind) {
    case "person":
    case "bot":
    case "routine":
      return value.kind;
    case "$unknown":
      return unknown(value.raw, "kind");
    default:
      return exhaustive(value);
  }
}

/** What it came from, its state, and how it ended when it did. */
function task({ origin, state, outcome }: Task): string {
  return ["task", taskOrigin(origin), taskState(state), ...(outcome === undefined ? [] : [taskOutcome(outcome)])].join(" ");
}

function taskOrigin(origin: Task["origin"]): string {
  switch (origin.kind) {
    case "message":
    case "routine":
      return origin.kind;
    case "$unknown":
      return unknown(origin.raw, "kind");
    default:
      return exhaustive(origin);
  }
}

function taskOutcome(outcome: TaskOutcome): string {
  switch (outcome.how) {
    case "done":
    case "cancelled":
      return outcome.how;
    case "failed":
      return `failed ${taskFailure(outcome.why)}`;
    case "$unknown":
      return unknown(outcome.raw, "how");
    default:
      return exhaustive(outcome);
  }
}

/** Its days or kind, its state, its last run, and what its notices tell. */
function routine({ plan, state, lastRun, openRun, notices }: Routine): string {
  return ["routine", schedule(plan.schedule), routineState(state), ...(lastRun === undefined ? [] : [run(lastRun)]), ...(openRun === undefined ? [] : [`open ${run(openRun)}`]), ...notices.map((n) => `notice ${routineWriting(n.what)}`)].join(" ");
}

function schedule(value: RoutineSchedule): string {
  switch (value.kind) {
    case "weekly":
      return ["weekly", ...value.days.map(weekday)].join(" ");
    case "$unknown":
      return unknown(value.raw, "kind");
    default:
      return exhaustive(value);
  }
}

function routineState(value: RoutineState): string {
  switch (value.state) {
    case "active":
      return value.state;
    case "paused":
      return `paused ${pauseReason(value.why)}`;
    case "$unknown":
      return unknown(value.raw, "state");
    default:
      return exhaustive(value);
  }
}

/** What made it, how far it came, and what kept it from its time. */
function run({ cause, progress }: RoutineRun): string {
  return `run ${runCause(cause)} ${runProgress(progress)}`;
}

function runProgress(value: RunProgress): string {
  switch (value.kind) {
    case "waiting":
      return value.kind;
    case "began":
      return ["began", taskState(value.state), ...(value.outcome === undefined ? [] : [taskOutcome(value.outcome)]), ...(value.lateWhy === undefined ? [] : [late(value.lateWhy)])].join(" ");
    case "didNotRun":
      return `didNotRun ${runObstacle(value.why)}`;
    case "$unknown":
      return unknown(value.raw, "kind");
    default:
      return exhaustive(value);
  }
}

const late = (why: RunObstacle): string => `late ${runObstacle(why)}`;

function weekday(value: Weekday): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "monday":
    case "tuesday":
    case "wednesday":
    case "thursday":
    case "friday":
    case "saturday":
    case "sunday":
      return value;
    default:
      return exhaustive(value);
  }
}

function pauseReason(value: PauseReason): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "owner":
    case "failures":
    case "botLeftChannel":
    case "channelRemoved":
      return value;
    default:
      return exhaustive(value);
  }
}

function routineWriting(value: RoutineWriting): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "created":
    case "changed":
      return value;
    default:
      return exhaustive(value);
  }
}

function runCause(value: RunCause): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "schedule":
    case "owner":
      return value;
    default:
      return exhaustive(value);
  }
}

function runObstacle(value: RunObstacle): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "computerOff":
    case "botPaused":
    case "botBusy":
    case "lastRunAwaitsOwner":
    case "lastRunOpen":
    case "othersRunning":
    case "usageLimit":
    case "spaceFull":
    case "routinePaused":
    case "botLeftChannel":
    case "channelRemoved":
    case "planChanged":
      return value;
    default:
      return exhaustive(value);
  }
}

function taskFailure(why: TaskFailure): string {
  if (typeof why !== "string") return `?${why.raw}`;
  switch (why) {
    case "botFailed":
    case "interrupted":
    case "tookTooLong":
      return why;
    default:
      return exhaustive(why);
  }
}

function taskState(state: TaskState): string {
  switch (state.state) {
    case "waiting":
    case "running":
    case "finished":
      return state.state;
    case "suspended":
      return `suspended ${reason(state.reason)}`;
    case "$unknown":
      return unknown(state.raw, "state");
    default:
      return exhaustive(state);
  }
}

function bot(value: Bot): string {
  return [
    `bot ${look(value.look)} ${activity(value.activity)}`,
    ...(value.job === undefined ? [] : [`for ${value.job}`]),
    ...(value.trouble === undefined ? [] : [trouble(value.trouble)]),
  ].join(" ");
}

function removedBot({ look: face, lastMessage }: RemovedBot): string {
  return `removed ${look(face)} ${lastMessage === null ? "-" : author(lastMessage.author)}`;
}

const removedBotNotice = ({ bot: { look: face } }: RemovedBotNotice): string => `notice ${look(face)}`;

function folderChoice(value: FolderChoice): string {
  switch (value.kind) {
    case "fresh":
    case "make":
    case "use":
      return value.kind;
    case "$unknown":
      return unknown(value.raw, "kind");
    default:
      return exhaustive(value);
  }
}

// How a bot works, `-` for what an edit leaves as it is.
function settings(value: { acts?: Acts; publishes?: Publishes; strength?: Strength }): string {
  return [
    value.acts === undefined ? "-" : actsWord(value.acts),
    value.publishes === undefined ? "-" : publishesWord(value.publishes),
    value.strength === undefined ? "-" : strengthWord(value.strength),
  ].join(" ");
}

// Its state, with `+git` after it for a git project.
function folder({ state, git }: FolderEntry): string {
  return `${folderState(state)}${git ? "+git" : ""}`;
}

function trouble(value: BotTrouble): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "folderGone":
    case "cannotStart":
      return value;
    default:
      return exhaustive(value);
  }
}

function actsWord(value: Acts): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "directly":
    case "asksFirst":
      return value;
    default:
      return exhaustive(value);
  }
}

function publishesWord(value: Publishes): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "asksAlways":
    case "asksToSend":
    case "onItsOwn":
      return value;
    default:
      return exhaustive(value);
  }
}

function strengthWord(value: Strength): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "strongest":
    case "fastest":
      return value;
    default:
      return exhaustive(value);
  }
}

function folderState(value: FolderState): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "free":
    case "holdsBot":
    case "openOnly":
    case "takenByBot":
      return value;
    default:
      return exhaustive(value);
  }
}

function folderProblem(value: FolderProblem): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "missing":
    case "exists":
    case "topFolder":
    case "takenByBot":
    case "notAllowed":
    case "othersCanWrite":
    case "cannotWork":
      return value;
    default:
      return exhaustive(value);
  }
}

function computer(value: ComputerState): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "reachable":
    case "unreachable":
      return value;
    default:
      return exhaustive(value);
  }
}

function ability(value: Ability): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "makeBots":
    case "existingFolders":
    case "editBots":
    case "changeFolder":
    case "pauseBots":
    case "removeBots":
    case "channels":
    case "spaces":
    case "asksFirst":
    case "publishOnItsOwn":
    case "updates":
    case "tasks":
    case "routines":
    case "attachments":
      return value;
    default:
      return exhaustive(value);
  }
}

function update({ phase, offer, last }: Update): string {
  return [
    "update",
    updatePhase(phase),
    ...(offer?.needsComputer === undefined ? [] : [needsComputer(offer.needsComputer)]),
    ...(last === undefined ? [] : [updateResult(last.result)]),
    ...(last?.problem === undefined ? [] : [updateProblem(last.problem)]),
  ].join(" ");
}

function updatePhase(value: UpdatePhase): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "idle":
    case "looking":
    case "fetching":
    case "building":
    case "leaving":
    case "changing":
      return value;
    default:
      return exhaustive(value);
  }
}

function needsComputer(value: NeedsComputer): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "failedThreeTimes":
    case "needsAnswer":
    case "historyChanged":
      return value;
    default:
      return exhaustive(value);
  }
}

function updateResult(value: UpdateResult): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "updated":
    case "failed":
    case "wentBack":
      return value;
    default:
      return exhaustive(value);
  }
}

function updateProblem(value: UpdateProblem): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "noRoom":
    case "networkLost":
    case "cannotBuild":
    case "interrupted":
    case "historyChanged":
    case "needsComputer":
      return value;
    default:
      return exhaustive(value);
  }
}

function look(value: Look): string {
  return [shape(value.shape), color(value.color), eyes(value.eyes), mouth(value.mouth), cheek(value.cheek), temperament(value.temperament)].join(" ");
}

function shape(value: Shape): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "sprout":
    case "cat":
    case "wave":
    case "flame":
    case "clover":
    case "bolt":
    case "curl":
    case "sheet":
    case "pebble":
    case "arch":
    case "tent":
    case "kite":
    case "ears":
    case "drop":
    case "loaf":
      return value;
    default:
      return exhaustive(value);
  }
}

function color(value: BotColor): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "iris":
    case "peach":
    case "mint":
    case "sky":
    case "leaf":
    case "sun":
    case "pitanga":
    case "sand":
    case "grape":
    case "ice":
      return value;
    default:
      return exhaustive(value);
  }
}

function eyes(value: Eyes): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "sparkle":
    case "moon":
    case "star":
    case "seed":
    case "round":
    case "oval":
    case "line":
    case "block":
    case "wide":
      return value;
    default:
      return exhaustive(value);
  }
}

function mouth(value: Mouth): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "smile":
    case "double":
    case "dot":
    case "none":
    case "straight":
    case "smirk":
    case "frown":
      return value;
    default:
      return exhaustive(value);
  }
}

function cheek(value: Cheek): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "dashes":
    case "freckles":
    case "spot":
    case "heart":
    case "plain":
    case "glasses":
    case "brows":
    case "crease":
    case "band":
      return value;
    default:
      return exhaustive(value);
  }
}

function temperament(value: Temperament): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "calm":
    case "shy":
    case "lively":
    case "curious":
      return value;
    default:
      return exhaustive(value);
  }
}

function activity(value: BotActivity): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "idle":
    case "thinking":
    case "working":
    case "writing":
    case "awaitingApproval":
    case "asking":
    case "done":
    case "paused":
    case "error":
    case "rateLimited":
      return value;
    default:
      return exhaustive(value);
  }
}

function channel(value: Channel): string {
  return `channel ${value.lastMessage === null ? "-" : author(value.lastMessage.author)}`;
}

function message(value: Message): string {
  const words = `message ${author(value.author)} ${messageState(value.state)}`;
  return withFailure(value.routine?.lateWhy === undefined ? words : `${words} ${late(value.routine.lateWhy)}`, value.failure);
}

function messageState(value: MessageState): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "writing":
    case "complete":
    case "failed":
      return value;
    default:
      return exhaustive(value);
  }
}

function request(value: BotRequest): string {
  const { recommended: r } = value;
  const mark = r === undefined ? [] : [`recommends ${r.question} ${r.option}`];
  return ["request", detail(value.detail), ...value.approvals.map(approval), ...value.refusals.map(refusal), ...mark].join(" ");
}

function approval(value: Approval): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "approveOnce":
    case "approveForSession":
    case "reply":
      return value;
    default:
      return exhaustive(value);
  }
}

function refusal(value: Refusal): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "deny":
    case "denyWithNote":
    case "cancelTask":
    case "dismiss":
      return value;
    default:
      return exhaustive(value);
  }
}

function detail(value: RequestDetail): string {
  switch (value.kind) {
    case "runCommand":
    case "readFiles":
    case "changeFiles":
    case "appPermission":
    case "appAccess":
    case "questions":
      return value.kind;
    case "$unknown":
      return unknown(value.raw, "kind");
    default:
      return exhaustive(value);
  }
}

function answer(value: RequestAnswer): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "approveOnce":
    case "approveForSession":
    case "deny":
    case "denyWithNote":
    case "cancelTask":
    case "reply":
    case "dismiss":
      return value;
    default:
      return exhaustive(value);
  }
}

function reply(value: RequestReply): string {
  switch (value.answer) {
    case "approveOnce":
    case "approveForSession":
    case "reply":
      return `${value.answer} ${value.approvalToken}`;
    case "deny":
    case "denyWithNote":
    case "cancelTask":
    case "dismiss":
      return value.answer;
    case "$unknown":
      return unknown(value.raw, "answer");
    default:
      return exhaustive(value);
  }
}

function resolution(value: Resolution): string {
  switch (value.by) {
    case "client":
    case "engine":
      return `${value.by} ${answer(value.answer)}`;
    case "expired":
    case "withdrawn":
    case "taskCancelled":
      return value.by;
    case "$unknown":
      return unknown(value.raw, "by");
    default:
      return exhaustive(value);
  }
}

function away(value: AwayNotice | null): string {
  return value === null ? "away -" : ["away", ...value.counts.map((c) => awayKind(c.kind))].join(" ");
}

function awayKind(value: AwayKind): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "messages":
    case "requests":
    case "tasksFinished":
    case "failures":
      return value;
    default:
      return exhaustive(value);
  }
}

function rejection(value: CommandRejection): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "unknownCommand":
    case "unsupportedVersion":
    case "helloFirst":
    case "notFound":
    case "notOffered":
    case "requestEnded":
    case "notShown":
    case "idReused":
    case "invalid":
    case "spaceFull":
    case "tooManyDevices":
    case "busy":
    case "nameTaken":
    case "folderRefused":
    case "computerUnreachable":
    case "computerFull":
    case "botWorking":
    case "loginMayNotPublish":
    case "madeInFile":
    case "tooMany":
    case "waitingFull":
    case "noticesFull":
    case "spaceNotEmpty":
    case "offerGone":
    case "updateOpen":
    case "updateChanging":
    case "needsComputer":
    case "taskNotFound":
    case "taskEnded":
    case "routineNotFound":
    case "routineChangedMeanwhile":
    case "routineRunOpen":
    case "tooManyRoutines":
    case "unknownZone":
    case "noDays":
    case "botNotInChannel":
      return value;
    default:
      return exhaustive(value);
  }
}

export function describeEntryRefused({ reason }: EntryRefused): string {
  if (typeof reason !== "string") return `entryRefused ?${reason.raw}`;
  switch (reason) {
    case "linkUnknown":
    case "linkUsed":
    case "linkExpired":
    case "tooManyDevices":
    case "tooManyAttempts":
    case "invalid":
    case "notPaired":
    case "deviceRemoved":
    case "deviceExpired":
      return `entryRefused ${reason}`;
    default:
      return exhaustive(reason);
  }
}

function device({ way }: Device): string {
  if (typeof way !== "string") return `device ?${way.raw}`;
  switch (way) {
    case "thisComputer":
    case "network":
      return `device ${way}`;
    default:
      return exhaustive(way);
  }
}

function ending(value: DeviceLinkEnding): string {
  switch (value.how) {
    case "used":
    case "expired":
    case "cancelled":
    case "replaced":
      return value.how;
    case "$unknown":
      return unknown(value.raw, "how");
    default:
      return exhaustive(value);
  }
}

function decision(value: Decision): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "approve":
    case "deny":
      return value;
    default:
      return exhaustive(value);
  }
}

function reason(value: SuspendReason): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "awaitingAuthorization":
    case "rateLimited":
    case "serverOffline":
    case "botPaused":
    case "stepsLeft":
      return value;
    default:
      return exhaustive(value);
  }
}

// Ids are distinct types. Each `@ts-expect-error` fails the build if its line compiles.
export function idsAreDistinct(rename: (bot: BotId) => void): void {
  rename(BotId("bot_1"));
  // @ts-expect-error a ChannelId is not a BotId
  rename(ChannelId("ch_1"));
  // @ts-expect-error a plain string is not a BotId
  rename("bot_1");
}
