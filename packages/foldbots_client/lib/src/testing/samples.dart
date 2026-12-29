// Small made-up things of the contract. Each has what a test did not say.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../bots.dart';
import '../collections.dart';
import '../history.dart';
import '../read.dart';
import '../routines.dart';
import '../state.dart';
import '../tasks.dart';
import '../update.dart';

/// The day of every made-up time.
const sampleAt = Timestamp('2026-12-24T09:00:00.000Z');

/// [seconds] after [sampleAt].
Timestamp sampleTime(int seconds) => Timestamp(
  DateTime.parse(sampleAt.value)
      .add(Duration(seconds: seconds))
      .toUtc()
      .toIso8601String(),
);

const sampleOwner = PersonId('person-owner');

Bot aBot(
  String id, {
  String? name,
  String role = 'Answers what is asked of it',
  String? job,
  Look look = firstLook,
  bool pinned = false,
  BotActivity activity = BotActivityKnown.idle,
  bool? paused,
  BotTrouble? trouble,
}) => Bot(
  botId: BotId(id),
  name: name ?? id,
  role: role,
  job: job,
  look: look,
  pinned: pinned,
  activity: activity,
  paused: paused,
  trouble: trouble,
);

/// The conversation of one bot, or a channel when [name] is given.
Channel aChannel(
  String id, {
  String? name,
  required List<String> bots,
  int unread = 0,
  Message? last,
}) => Channel(
  channelId: ChannelId(id),
  name: name,
  botIds: [for (final bot in bots) BotId(bot)],
  unread: unread,
  readUpTo: null,
  lastMessage: last == null
      ? null
      : MessagePreview(
          messageId: last.messageId,
          author: last.author,
          sentAt: last.sentAt,
          text: last.text,
        ),
);

/// Of the owner, or of [bot] when it is given.
Message aMessage(
  String id, {
  required String channel,
  String? bot,
  String text = 'Hello',
  Timestamp sentAt = sampleAt,
  MessageState state = MessageStateKnown.complete,
  int? fileCount,
}) => Message(
  messageId: MessageId(id),
  channelId: ChannelId(channel),
  author: bot == null
      ? const PersonAuthor(personId: sampleOwner)
      : BotAuthor(botId: BotId(bot)),
  sentAt: sentAt,
  text: text,
  attachments: const [],
  state: state,
  fileCount: fileCount,
);

/// A picture in the text [of], where the [words] stand for it. With [missing], one that cannot be had.
MessageFile aPicture(
  String id, {
  required String of,
  required String words,
  FileState? state,
  FileMissing? missing,
  int width = 640,
  int height = 480,
}) {
  final now =
      state ??
      (missing == null ? FileStateKnown.ready : FileStateKnown.missing);
  return MessageFile(
    fileId: FileId(id),
    at: of.substring(0, of.indexOf(words)).runes.length,
    length: words.runes.length,
    state: now,
    picture: now == FileStateKnown.ready
        ? Picture(
            mediaType: 'image/png',
            sizeBytes: BigInt.from(1000),
            width: width,
            height: height,
          )
        : null,
    missing: missing,
  );
}

/// A bot asks to run a command. [aState] holds it as read.
BotRequest aRequest(
  String id, {
  required String channel,
  required String bot,
  String title = 'Run a command',
  String summary = 'Runs the tests',
  Timestamp openedAt = sampleAt,
  RequestDetail detail = const RunCommand(
    command: CommandLine('make test'),
    directory: ClaimedPath('/work'),
    destination: [],
  ),
  List<Approval> approvals = const [
    ApprovalKnown.approveOnce,
    ApprovalKnown.approveForSession,
  ],
  List<Refusal> refusals = const [RefusalKnown.deny, RefusalKnown.denyWithNote],
}) => BotRequest(
  requestId: BotRequestId(id),
  botId: BotId(bot),
  channelId: ChannelId(channel),
  openedAt: openedAt,
  machine: 'machine',
  title: title,
  summary: ClaimedSummary(summary),
  reason: null,
  detail: detail,
  approvals: approvals,
  refusals: refusals,
);

/// What the lists of a client hold of a request.
RequestSummary summaryOf(BotRequest request) => RequestSummary(
  requestId: request.requestId,
  botId: request.botId,
  channelId: request.channelId,
  openedAt: request.openedAt,
  title: request.title,
  summary: request.summary,
);

/// The token that approves a made-up request.
ApprovalToken sampleTokenOf(BotRequestId id) =>
    ApprovalToken('token-${id.value}'.padRight(32, '0'));

/// A task of [bot], with its first [done] steps done.
Task aTask(
  String id, {
  required String bot,
  required String channel,
  String title = 'Links of the documents',
  TaskState state = const TaskStateRunning(),
  List<String> steps = const ['Read', 'Test', 'Fix', 'Check'],
  int done = 0,
  int attempt = 1,
  Timestamp createdAt = sampleAt,
  Timestamp? since,
  Timestamp? resumedAt,
  TaskOutcome? outcome,
}) => Task(
  taskId: TaskId(id),
  botId: BotId(bot),
  channelId: ChannelId(channel),
  messageId: MessageId('message-of-$id'),
  origin: const TaskOriginMessage(),
  title: title,
  state: outcome == null ? state : const TaskStateFinished(),
  steps: [
    for (final (at, text) in steps.indexed)
      TaskStep(text: text, doneAt: at < done ? createdAt : null),
  ],
  attempt: attempt,
  createdAt: createdAt,
  since: since ?? createdAt,
  resumedAt: resumedAt,
  outcome: outcome,
);

/// [tasks] as a client holds them that read every one. [requests]: the owner's message of some.
HeldTasks readTasks(
  List<Task> tasks, {
  Map<String, String> requests = const {},
}) {
  const all = TaskPages(isRead: true, hasOlder: false);
  return HeldTasks(
    byId: {for (final task in tasks) task.taskId: task},
    open: all,
    ended: {null: all, for (final task in tasks) task.botId: all},
    requests: requests.map((id, text) => MapEntry(TaskId(id), text)),
  );
}

/// A routine of [bot], on the working days at 8:00 unless [schedule] says another time.
Routine aRoutine(
  String id, {
  required String bot,
  required String channel,
  String name = 'Morning summary',
  String text = 'Sum up what changed since yesterday.',
  RoutineSchedule schedule = const WeeklySchedule(
    days: [
      WeekdayKnown.monday,
      WeekdayKnown.tuesday,
      WeekdayKnown.wednesday,
      WeekdayKnown.thursday,
      WeekdayKnown.friday,
    ],
    hour: 8,
    minute: 0,
    zone: ZoneName('America/Sao_Paulo'),
  ),
  RoutineState state = const RoutineStateActive(),
  int revision = 1,
  Timestamp? nextAt,
  RoutineRun? lastRun,
  RoutineRun? openRun,
  List<RoutineNotice> notices = const [],
}) => Routine(
  routineId: RoutineId(id),
  revision: revision,
  plan: RoutinePlan(
    name: name,
    text: text,
    botId: BotId(bot),
    channelId: ChannelId(channel),
    schedule: schedule,
  ),
  state: state,
  nextAt: nextAt,
  lastRun: lastRun,
  openRun: openRun,
  notices: notices,
);

/// [routines] as a client holds them that read every one. [runs]: the history of some.
HeldRoutines readRoutines(
  List<Routine> routines, {
  Map<String, List<RoutineRun>> runs = const {},
}) => HeldRoutines(
  byId: {for (final routine in routines) routine.routineId: routine},
  pages: const RoutinePages(isRead: true, hasOlder: false),
  zone: const ZoneName('America/Sao_Paulo'),
  runs: {
    for (final MapEntry(:key, :value) in runs.entries)
      RoutineId(key): HeldRuns(runs: value, isRead: true),
  },
);

/// The version that runs, and with [offer] a newer one.
Update anUpdate({
  UpdatePhase phase = UpdatePhaseKnown.idle,
  UpdateRun? run,
  UpdateLook? look = const UpdateLook(at: sampleAt, failed: false),
  UpdateOffer? offer,
  EndedUpdate? last,
  LeftUpdate? left,
  List<UpdateNotice> notices = const [],
}) => Update(
  running: const RunningVersion(
    versionId: RunningVersionId('version-1'),
    madeAt: sampleAt,
  ),
  phase: phase,
  since: sampleAt,
  run: run,
  look: look,
  offer: offer,
  last: last,
  left: left,
  notices: notices,
);

/// A newer version, with what the owner notices of it.
UpdateOffer anOffer({
  String id = 'offer-1',
  List<String> changes = const ['A paused bot comes back sooner.'],
  int moreChanges = 0,
  NeedsComputer? needsComputer,
}) => UpdateOffer(
  offerId: UpdateOfferId(id),
  madeAt: sampleAt,
  changes: changes,
  moreChanges: moreChanges,
  needsComputer: needsComputer,
);

/// A client that is connected and read the space. [messages]: the whole history of their channels.
ClientState aState({
  String space = 'Space',
  List<Bot> bots = const [],
  List<Channel> channels = const [],
  List<Message> messages = const [],
  List<BotRequest> requests = const [],
  Set<AbilityKnown>? abilities,
  List<Device>? devices,
  Update? update,
  List<Task> tasks = const [],
  List<Routine> routines = const [],
}) {
  final byChannel = <ChannelId, List<Message>>{
    for (final channel in channels) channel.channelId: [],
  };
  for (final message in messages) {
    byChannel[message.channelId]?.add(message);
  }
  return ClientState(
    status: ConnectionStatus.live,
    clientId: const ClientId('client-this'),
    serviceVersion: contractVersion,
    position: BigInt.zero,
    space: SpaceProfile(name: space),
    owner: sampleOwner,
    abilities: abilities ?? AbilityKnown.values.toSet(),
    hadBots: bots.isNotEmpty,
    bots: bots,
    channels: channels,
    recent: [
      for (final channel in sortedBy(
        channels,
        (a, b) =>
            milliseconds(b.lastMessage?.sentAt)
                .compareTo(milliseconds(a.lastMessage?.sentAt)),
      ))
        channel.channelId,
    ],
    histories: {
      for (final MapEntry(key: id, value: messages) in byChannel.entries)
        id: History(messages, hasOlder: false),
    },
    endedPages: {
      for (final id in byChannel.keys)
        id: const EndedPage(requests: [], hasOlder: false, isStale: false),
    },
    requests: [for (final request in requests) summaryOf(request)],
    details: {
      for (final request in requests)
        request.requestId: RequestDetailRead(
          request: request,
          approvalToken: sampleTokenOf(request.requestId),
        ),
    },
    devices: devices,
    update: withUpdate(const HeldUpdate(), update, sampleAt, 0),
    tasks: readTasks([...tasks]).copyWith(
      ended: {
        for (final botId in [null, for (final bot in bots) bot.botId])
          botId: const TaskPages(isRead: true, hasOlder: false),
      },
    ),
    routines: readRoutines(routines),
  );
}
