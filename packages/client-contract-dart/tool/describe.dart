// The kinds a decoded envelope holds, as one line. Mirrors label.rs in crates/client-contract:
// every union tag and enum value on the way down, with `?` in front of an unknown one.
//
// Every switch is exhaustive with no wildcard, so a new kind in the contract stops this file
// from compiling. `client-contract-check` proves it by analyzing it against a grown schema.

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

String describeCommand(CommandEnvelope envelope) => switch (envelope.command) {
  PostMessage() => 'postMessage',
  AnswerAuthorization(:final decision) =>
    'answerAuthorization ${_decision(decision)}',
  RenameBot() => 'renameBot',
  ReadMessages() => 'readMessages',
  MarkRead() => 'markRead',
  AnswerBotRequest(:final reply) => 'answerBotRequest ${_reply(reply)}',
  Hello() => 'hello',
  CommandReadState() => 'readState',
  ReadRequest() => 'readRequest',
  DismissAway() => 'dismissAway',
  CommandPing() => 'ping',
  ReadEndedRequests() => 'readEndedRequests',
  RemoveDevice() => 'removeDevice',
  NoticeDevice() => 'noticeDevice',
  CommandMakeDeviceLink() => 'makeDeviceLink',
  EndDeviceLink() => 'endDeviceLink',
  ReadFolders() => 'readFolders',
  ReadBotSettings() => 'readBotSettings',
  NoticeBots() => 'noticeBots',
  ReadFolderNotices() => 'readFolderNotices',
  PauseBot() => 'pauseBot',
  ResumeBot() => 'resumeBot',
  RemoveBot() => 'removeBot',
  ReadRemovedBots() => 'readRemovedBots',
  ReadRemovedBotNotices() => 'readRemovedBotNotices',
  MakeChannel() => 'makeChannel',
  EditChannel() => 'editChannel',
  RemoveChannel() => 'removeChannel',
  MakeSpace() => 'makeSpace',
  RenameSpace() => 'renameSpace',
  RemoveSpace() => 'removeSpace',
  CommandLookForUpdate() => 'lookForUpdate',
  StartUpdate() => 'startUpdate',
  LeaveUpdate() => 'leaveUpdate',
  DismissUpdateNotice() => 'dismissUpdateNotice',
  ReadTasks() => 'readTasks',
  ReadTask() => 'readTask',
  CancelTask() => 'cancelTask',
  CreateRoutine(:final plan) => 'createRoutine ${_schedule(plan.schedule)}',
  ChangeRoutine(:final plan) => 'changeRoutine ${_schedule(plan.schedule)}',
  ReadRoutines() => 'readRoutines',
  ReadRoutineRuns() => 'readRoutineRuns',
  ReadMessageFiles() => 'readMessageFiles',
  PauseRoutine() => 'pauseRoutine',
  ResumeRoutine() => 'resumeRoutine',
  RunRoutine() => 'runRoutine',
  RemoveRoutine() => 'removeRoutine',
  DismissRoutineNotice() => 'dismissRoutineNotice',
  MakeBot(
    :final look,
    :final folder,
    :final acts,
    :final publishes,
    :final strength,
  ) =>
    'makeBot ${_look(look)} ${_folderChoice(folder)} ${_settings(acts, publishes, strength)}',
  EditBot(
    :final look,
    :final folder,
    :final acts,
    :final publishes,
    :final strength,
  ) =>
    [
      'editBot',
      if (look case final look?) _look(look),
      if (folder case final folder?) _folderChoice(folder),
      _settings(acts, publishes, strength),
    ].join(' '),
  CommandUnknown(:final raw) => _unknown(raw, 'type'),
};

String describeEvent(EventEnvelope envelope) => switch (envelope.event) {
  MessageAdded(:final author) => 'messageAdded ${_author(author)}',
  MessageDelta() => 'messageDelta',
  TaskStateChanged(:final state) => 'taskStateChanged ${_taskState(state)}',
  AuthorizationPending() => 'authorizationPending',
  MessageCreated(:final message) => 'messageCreated ${_message(message)}',
  MessageAppended() => 'messageAppended',
  MessageFinished() => 'messageFinished',
  MessageFailed(:final reason) => _withFailure('messageFailed', reason),
  ChannelPreviewChanged(:final preview) =>
    'channelPreviewChanged ${_author(preview.author)}',
  UnreadChanged() => 'unreadChanged',
  BotChanged(:final bot) => 'botChanged ${_bot(bot)}',
  BotActivityChanged(:final activity) =>
    'botActivityChanged ${_activity(activity)}',
  BotRequestOpened(:final request) => _withKind('botRequestOpened', request),
  BotRequestResolved(:final resolution) =>
    'botRequestResolved ${_resolution(resolution)}',
  AwayDismissed() => 'awayDismissed',
  SpaceFullChanged() => 'spaceFullChanged',
  DevicesChanged(:final devices) => [
    'devicesChanged',
    ...devices.map(_device),
  ].join(' '),
  ChannelChanged(:final channel) => 'channelChanged ${_channel(channel)}',
  ChannelRemoved() => 'channelRemoved',
  BotRemoved(:final bot) => 'botRemoved ${_removedBot(bot)}',
  SpacesChanged() => 'spacesChanged',
  ComputerChanged(:final computer) =>
    'computerChanged ${_computer(computer)}',
  UpdateChanged(:final update) => 'updateChanged ${_update(update)}',
  TaskChanged(:final task) => 'taskChanged ${_task(task)}',
  RoutineChanged(:final routine) => 'routineChanged ${_routine(routine)}',
  RoutineRemoved() => 'routineRemoved',
  RoutineRunChanged(:final run) => 'routineRunChanged ${_run(run)}',
  MessageFilesChanged(:final files) => [
    'messageFilesChanged',
    ...files.map(_file),
  ].join(' '),
  DeviceLinkEnded(:final ending) => 'deviceLinkEnded ${_ending(ending)}',
  EventUnknown(:final raw) => _unknown(raw, 'type'),
};

String describeReply(ReplyEnvelope envelope) => switch (envelope.reply) {
  Welcome() => 'welcome',
  StateRead(
    :final bots,
    :final channels,
    :final requests,
    :final away,
    :final devices,
    :final removedBots,
    :final removedBotNotices,
    :final computer,
    :final abilities,
    :final update,
  ) =>
    [
    'stateRead',
    ...bots.map(_bot),
    ...channels.map(_channel),
    ...requests.map((r) => _withKind('request', r)),
    _away(away),
    ...?devices?.map(_device),
    ...?removedBots?.map(_removedBot),
    ...?removedBotNotices?.map(_removedBotNotice),
    if (computer case final computer?) _computer(computer),
    ...?abilities?.map(_ability),
    if (update case final update?) _update(update),
  ].join(' '),
  MessagesRead(:final messages, :final removedBots) => [
    'messagesRead',
    ...messages.map(_message),
    ...?removedBots?.map((b) => 'by ${_look(b.look)}'),
  ].join(' '),
  EndedRequestsRead(:final requests, :final removedBots) => [
    'endedRequestsRead',
    ...requests.map(
      (r) => '${_withKind('request', r.request)} ${_resolution(r.resolution)}',
    ),
    ...?removedBots?.map((b) => 'by ${_look(b.look)}'),
  ].join(' '),
  RequestRead(:final approvalToken, :final request) =>
    'requestRead ${approvalToken.value} ${_request(request)}',
  DevicesRemoved() => 'devicesRemoved',
  DeviceLinkMade() => 'deviceLinkMade', // never the code
  CommandAccepted() => 'commandAccepted',
  CommandRejected(:final reason, :final folderProblem) => [
    'commandRejected',
    _rejection(reason),
    if (folderProblem case final problem?) _folderProblem(problem),
  ].join(' '),
  FoldersRead(:final folders) => [
    'foldersRead',
    ...folders.map(_folder),
  ].join(' '),
  BotMade() => 'botMade', // never the name of a folder
  BotSettingsRead(:final settings) =>
    'botSettingsRead ${_settings(settings.acts, settings.publishes, settings.strength)}',
  RemovedBotsRead(:final removedBots) => [
    'removedBotsRead',
    ...removedBots.map(_removedBot),
  ].join(' '),
  FolderNoticesRead() => 'folderNoticesRead', // never the name of a folder
  RemovedBotNoticesRead(:final notices) => [
    'removedBotNoticesRead',
    ...notices.map(_removedBotNotice),
  ].join(' '),
  ChannelMade() => 'channelMade',
  SpaceMade() => 'spaceMade',
  TasksRead(:final tasks, :final removedBots) => [
    'tasksRead',
    ...tasks.map(_task),
    ...?removedBots?.map((b) => 'by ${_look(b.look)}'),
  ].join(' '),
  RoutinesRead(:final routines, :final removedBots) => [
    'routinesRead',
    ...routines.map(_routine),
    ...?removedBots?.map((b) => 'by ${_look(b.look)}'),
  ].join(' '),
  MessageFilesRead(:final files) => [
    'messageFilesRead',
    ...files.map(_file),
  ].join(' '),
  RoutineRunsRead(:final runs, :final removedBots) => [
    'routineRunsRead',
    ...runs.map(_run),
    ...?removedBots?.map((b) => 'by ${_look(b.look)}'),
  ].join(' '),
  RoutineCreated() => 'routineCreated',
  TaskRead(:final task, :final removedBots) => [
    'taskRead',
    _task(task),
    ...?removedBots?.map((b) => 'by ${_look(b.look)}'),
  ].join(' '),
  ReplyUnknown(:final raw) => _unknown(raw, 'type'),
};

String describeEntryRefused(EntryRefused refused) =>
    'entryRefused ${switch (refused.reason) {
      EntryRefusalKnown.linkUnknown => 'linkUnknown',
      EntryRefusalKnown.linkUsed => 'linkUsed',
      EntryRefusalKnown.linkExpired => 'linkExpired',
      EntryRefusalKnown.tooManyDevices => 'tooManyDevices',
      EntryRefusalKnown.tooManyAttempts => 'tooManyAttempts',
      EntryRefusalKnown.invalid => 'invalid',
      EntryRefusalKnown.notPaired => 'notPaired',
      EntryRefusalKnown.deviceRemoved => 'deviceRemoved',
      EntryRefusalKnown.deviceExpired => 'deviceExpired',
      EntryRefusalUnknown(:final raw) => '?$raw',
    }}';

String _device(Device device) => switch (device.way) {
  DeviceWayKnown.thisComputer => 'device thisComputer',
  DeviceWayKnown.network => 'device network',
  DeviceWayUnknown(:final raw) => 'device ?$raw',
};

String _ending(DeviceLinkEnding ending) => switch (ending) {
  UsedLink() => 'used',
  DeviceLinkEndingExpired() => 'expired',
  DeviceLinkEndingCancelled() => 'cancelled',
  DeviceLinkEndingReplaced() => 'replaced',
  DeviceLinkEndingUnknown(:final raw) => _unknown(raw, 'how'),
};

// The words, and the reason after them when there is one: version 2 had none.
String _withFailure(String words, FailureReason? reason) => switch (reason) {
  null => words,
  FailureReasonKnown.stopped => '$words stopped',
  FailureReasonKnown.spaceFull => '$words spaceFull',
  FailureReasonKnown.tooLong => '$words tooLong',
  FailureReasonKnown.unreadable => '$words unreadable',
  FailureReasonKnown.silent => '$words silent',
  FailureReasonKnown.serviceRestarted => '$words serviceRestarted',
  FailureReasonUnknown(:final raw) => '$words ?$raw',
};

// The words, and the request's kind after them when there is one: version 2 had none.
String _withKind(String words, RequestSummary request) =>
    switch (request.kind) {
      null => words,
      RequestKindKnown.runCommand => '$words runCommand',
      RequestKindKnown.readFiles => '$words readFiles',
      RequestKindKnown.changeFiles => '$words changeFiles',
      RequestKindKnown.appPermission => '$words appPermission',
      RequestKindKnown.appAccess => '$words appAccess',
      RequestKindKnown.questions => '$words questions',
      RequestKindUnknown(:final raw) => '$words ?$raw',
    };

String _bot(Bot bot) => [
  'bot ${_look(bot.look)} ${_activity(bot.activity)}',
  if (bot.job case final job?) 'for $job',
  if (bot.trouble case final trouble?) _trouble(trouble),
].join(' ');

String _removedBot(RemovedBot bot) =>
    'removed ${_look(bot.look)} ${switch (bot.lastMessage) {
      null => '-',
      final last => _author(last.author),
    }}';

String _removedBotNotice(RemovedBotNotice of) => 'notice ${_look(of.bot.look)}';

String _folderChoice(FolderChoice choice) => switch (choice) {
  FreshFolder() => 'fresh',
  MakeFolder() => 'make',
  UseFolder() => 'use',
  FolderChoiceUnknown(:final raw) => _unknown(raw, 'kind'),
};

// How a bot works, `-` for what an edit leaves as it is.
String _settings(Acts? acts, Publishes? publishes, Strength? strength) => [
  switch (acts) {
    null => '-',
    ActsKnown.directly => 'directly',
    ActsKnown.asksFirst => 'asksFirst',
    ActsUnknown(:final raw) => '?$raw',
  },
  switch (publishes) {
    null => '-',
    PublishesKnown.asksAlways => 'asksAlways',
    PublishesKnown.asksToSend => 'asksToSend',
    PublishesKnown.onItsOwn => 'onItsOwn',
    PublishesUnknown(:final raw) => '?$raw',
  },
  switch (strength) {
    null => '-',
    StrengthKnown.strongest => 'strongest',
    StrengthKnown.fastest => 'fastest',
    StrengthUnknown(:final raw) => '?$raw',
  },
].join(' ');

// Its state, with `+git` after it for a git project.
String _folder(FolderEntry folder) => [
  switch (folder.state) {
    FolderStateKnown.free => 'free',
    FolderStateKnown.holdsBot => 'holdsBot',
    FolderStateKnown.openOnly => 'openOnly',
    FolderStateKnown.takenByBot => 'takenByBot',
    FolderStateUnknown(:final raw) => '?$raw',
  },
  if (folder.git) '+git',
].join();

String _trouble(BotTrouble value) => switch (value) {
  BotTroubleKnown.folderGone => 'folderGone',
  BotTroubleKnown.cannotStart => 'cannotStart',
  BotTroubleUnknown(:final raw) => '?$raw',
};

String _folderProblem(FolderProblem value) => switch (value) {
  FolderProblemKnown.missing => 'missing',
  FolderProblemKnown.exists => 'exists',
  FolderProblemKnown.topFolder => 'topFolder',
  FolderProblemKnown.takenByBot => 'takenByBot',
  FolderProblemKnown.notAllowed => 'notAllowed',
  FolderProblemKnown.othersCanWrite => 'othersCanWrite',
  FolderProblemKnown.cannotWork => 'cannotWork',
  FolderProblemUnknown(:final raw) => '?$raw',
};

String _computer(ComputerState value) => switch (value) {
  ComputerStateKnown.reachable => 'reachable',
  ComputerStateKnown.unreachable => 'unreachable',
  ComputerStateUnknown(:final raw) => '?$raw',
};

String _ability(Ability value) => switch (value) {
  AbilityKnown.makeBots => 'makeBots',
  AbilityKnown.existingFolders => 'existingFolders',
  AbilityKnown.editBots => 'editBots',
  AbilityKnown.changeFolder => 'changeFolder',
  AbilityKnown.pauseBots => 'pauseBots',
  AbilityKnown.removeBots => 'removeBots',
  AbilityKnown.channels => 'channels',
  AbilityKnown.spaces => 'spaces',
  AbilityKnown.asksFirst => 'asksFirst',
  AbilityKnown.publishOnItsOwn => 'publishOnItsOwn',
  AbilityKnown.updates => 'updates',
  AbilityKnown.tasks => 'tasks',
  AbilityKnown.routines => 'routines',
  AbilityKnown.attachments => 'attachments',
  AbilityUnknown(:final raw) => '?$raw',
};

String _update(Update update) => [
  'update',
  switch (update.phase) {
    UpdatePhaseKnown.idle => 'idle',
    UpdatePhaseKnown.looking => 'looking',
    UpdatePhaseKnown.fetching => 'fetching',
    UpdatePhaseKnown.building => 'building',
    UpdatePhaseKnown.leaving => 'leaving',
    UpdatePhaseKnown.changing => 'changing',
    UpdatePhaseUnknown(:final raw) => '?$raw',
  },
  if (update.offer?.needsComputer case final why?)
    switch (why) {
      NeedsComputerKnown.failedThreeTimes => 'failedThreeTimes',
      NeedsComputerKnown.needsAnswer => 'needsAnswer',
      NeedsComputerKnown.historyChanged => 'historyChanged',
      NeedsComputerUnknown(:final raw) => '?$raw',
    },
  if (update.last case final last?) ...[
    switch (last.result) {
      UpdateResultKnown.updated => 'updated',
      UpdateResultKnown.failed => 'failed',
      UpdateResultKnown.wentBack => 'wentBack',
      UpdateResultUnknown(:final raw) => '?$raw',
    },
    if (last.problem case final problem?)
      switch (problem) {
        UpdateProblemKnown.noRoom => 'noRoom',
        UpdateProblemKnown.networkLost => 'networkLost',
        UpdateProblemKnown.cannotBuild => 'cannotBuild',
        UpdateProblemKnown.interrupted => 'interrupted',
        UpdateProblemKnown.historyChanged => 'historyChanged',
        UpdateProblemKnown.needsComputer => 'needsComputer',
        UpdateProblemUnknown(:final raw) => '?$raw',
      },
  ],
].join(' ');

String _look(Look look) => [
  switch (look.shape) {
    ShapeKnown.sprout => 'sprout',
    ShapeKnown.cat => 'cat',
    ShapeKnown.wave => 'wave',
    ShapeKnown.flame => 'flame',
    ShapeKnown.clover => 'clover',
    ShapeKnown.bolt => 'bolt',
    ShapeKnown.curl => 'curl',
    ShapeKnown.sheet => 'sheet',
    ShapeKnown.pebble => 'pebble',
    ShapeKnown.arch => 'arch',
    ShapeKnown.tent => 'tent',
    ShapeKnown.kite => 'kite',
    ShapeKnown.ears => 'ears',
    ShapeKnown.drop => 'drop',
    ShapeKnown.loaf => 'loaf',
    ShapeUnknown(:final raw) => '?$raw',
  },
  switch (look.color) {
    BotColorKnown.iris => 'iris',
    BotColorKnown.peach => 'peach',
    BotColorKnown.mint => 'mint',
    BotColorKnown.sky => 'sky',
    BotColorKnown.leaf => 'leaf',
    BotColorKnown.sun => 'sun',
    BotColorKnown.pitanga => 'pitanga',
    BotColorKnown.sand => 'sand',
    BotColorKnown.grape => 'grape',
    BotColorKnown.ice => 'ice',
    BotColorUnknown(:final raw) => '?$raw',
  },
  switch (look.eyes) {
    EyesKnown.sparkle => 'sparkle',
    EyesKnown.moon => 'moon',
    EyesKnown.star => 'star',
    EyesKnown.seed => 'seed',
    EyesKnown.round => 'round',
    EyesKnown.oval => 'oval',
    EyesKnown.line => 'line',
    EyesKnown.block => 'block',
    EyesKnown.wide => 'wide',
    EyesUnknown(:final raw) => '?$raw',
  },
  switch (look.mouth) {
    MouthKnown.smile => 'smile',
    MouthKnown.double => 'double',
    MouthKnown.dot => 'dot',
    MouthKnown.none => 'none',
    MouthKnown.straight => 'straight',
    MouthKnown.smirk => 'smirk',
    MouthKnown.frown => 'frown',
    MouthUnknown(:final raw) => '?$raw',
  },
  switch (look.cheek) {
    CheekKnown.dashes => 'dashes',
    CheekKnown.freckles => 'freckles',
    CheekKnown.spot => 'spot',
    CheekKnown.heart => 'heart',
    CheekKnown.plain => 'plain',
    CheekKnown.glasses => 'glasses',
    CheekKnown.brows => 'brows',
    CheekKnown.crease => 'crease',
    CheekKnown.band => 'band',
    CheekUnknown(:final raw) => '?$raw',
  },
  switch (look.temperament) {
    TemperamentKnown.calm => 'calm',
    TemperamentKnown.shy => 'shy',
    TemperamentKnown.lively => 'lively',
    TemperamentKnown.curious => 'curious',
    TemperamentUnknown(:final raw) => '?$raw',
  },
].join(' ');

String _activity(BotActivity activity) => switch (activity) {
  BotActivityKnown.idle => 'idle',
  BotActivityKnown.thinking => 'thinking',
  BotActivityKnown.working => 'working',
  BotActivityKnown.writing => 'writing',
  BotActivityKnown.awaitingApproval => 'awaitingApproval',
  BotActivityKnown.asking => 'asking',
  BotActivityKnown.done => 'done',
  BotActivityKnown.paused => 'paused',
  BotActivityKnown.error => 'error',
  BotActivityKnown.rateLimited => 'rateLimited',
  BotActivityUnknown(:final raw) => '?$raw',
};

String _channel(Channel channel) => switch (channel.lastMessage) {
  null => 'channel -',
  final last => 'channel ${_author(last.author)}',
};

String _file(MessageFile file) => [
  'file',
  switch (file.state) {
    FileStateKnown.coming => 'coming',
    FileStateKnown.ready => 'ready',
    FileStateKnown.missing => 'missing',
    FileStateUnknown(:final raw) => '?$raw',
  },
  if (file.picture != null) 'picture',
  if (file.missing case final missing?)
    switch (missing) {
      FileMissingKnown.notFound => 'notFound',
      FileMissingKnown.outside => 'outside',
      FileMissingKnown.notShown => 'notShown',
      FileMissingKnown.tooLarge => 'tooLarge',
      FileMissingKnown.noRoom => 'noRoom',
      FileMissingKnown.removed => 'removed',
      FileMissingKnown.unavailable => 'unavailable',
      FileMissingUnknown(:final raw) => '?$raw',
    },
].join(' ');

String _message(Message message) => _withFailure(
  'message ${_author(message.author)} ${switch (message.state) {
    MessageStateKnown.writing => 'writing',
    MessageStateKnown.complete => 'complete',
    MessageStateKnown.failed => 'failed',
    MessageStateUnknown(:final raw) => '?$raw',
  }}${switch (message.routine?.lateWhy) {
    null => '',
    final why => ' ${_late(why)}',
  }}',
  message.failure,
);

String _request(BotRequest request) => [
  'request',
  switch (request.detail) {
    RunCommand() => 'runCommand',
    ReadFiles() => 'readFiles',
    ChangeFiles() => 'changeFiles',
    AppPermission() => 'appPermission',
    AppAccess() => 'appAccess',
    Questions() => 'questions',
    RequestDetailUnknown(:final raw) => _unknown(raw, 'kind'),
  },
  ...request.approvals.map(_approval),
  ...request.refusals.map(_refusal),
  if (request.recommended case final r?)
    'recommends ${r.question} ${r.option}',
].join(' ');

String _approval(Approval approval) => switch (approval) {
  ApprovalKnown.approveOnce => 'approveOnce',
  ApprovalKnown.approveForSession => 'approveForSession',
  ApprovalKnown.reply => 'reply',
  ApprovalUnknown(:final raw) => '?$raw',
};

String _refusal(Refusal refusal) => switch (refusal) {
  RefusalKnown.deny => 'deny',
  RefusalKnown.denyWithNote => 'denyWithNote',
  RefusalKnown.cancelTask => 'cancelTask',
  RefusalKnown.dismiss => 'dismiss',
  RefusalUnknown(:final raw) => '?$raw',
};

String _answer(RequestAnswer answer) => switch (answer) {
  RequestAnswerKnown.approveOnce => 'approveOnce',
  RequestAnswerKnown.approveForSession => 'approveForSession',
  RequestAnswerKnown.deny => 'deny',
  RequestAnswerKnown.denyWithNote => 'denyWithNote',
  RequestAnswerKnown.cancelTask => 'cancelTask',
  RequestAnswerKnown.reply => 'reply',
  RequestAnswerKnown.dismiss => 'dismiss',
  RequestAnswerUnknown(:final raw) => '?$raw',
};

String _reply(RequestReply reply) => switch (reply) {
  OnceApproval(:final approvalToken) => 'approveOnce ${approvalToken.value}',
  SessionApproval(:final approvalToken) =>
    'approveForSession ${approvalToken.value}',
  RequestReplyDeny() => 'deny',
  DenialNote() => 'denyWithNote',
  RequestReplyCancelTask() => 'cancelTask',
  Replies(:final approvalToken) => 'reply ${approvalToken.value}',
  RequestReplyDismiss() => 'dismiss',
  RequestReplyUnknown(:final raw) => _unknown(raw, 'answer'),
};

String _resolution(Resolution resolution) => switch (resolution) {
  ClientAnswer(:final answer) => 'client ${_answer(answer)}',
  EngineAnswer(:final answer) => 'engine ${_answer(answer)}',
  ResolutionExpired() => 'expired',
  ResolutionWithdrawn() => 'withdrawn',
  ResolutionTaskCancelled() => 'taskCancelled',
  ResolutionUnknown(:final raw) => _unknown(raw, 'by'),
};

String _away(AwayNotice? away) => switch (away) {
  null => 'away -',
  AwayNotice(:final counts) => [
    'away',
    for (final count in counts)
      switch (count.kind) {
        AwayKindKnown.messages => 'messages',
        AwayKindKnown.requests => 'requests',
        AwayKindKnown.tasksFinished => 'tasksFinished',
        AwayKindKnown.failures => 'failures',
        AwayKindUnknown(:final raw) => '?$raw',
      },
  ].join(' '),
};

String _rejection(CommandRejection reason) => switch (reason) {
  CommandRejectionKnown.unknownCommand => 'unknownCommand',
  CommandRejectionKnown.unsupportedVersion => 'unsupportedVersion',
  CommandRejectionKnown.helloFirst => 'helloFirst',
  CommandRejectionKnown.notFound => 'notFound',
  CommandRejectionKnown.notOffered => 'notOffered',
  CommandRejectionKnown.requestEnded => 'requestEnded',
  CommandRejectionKnown.notShown => 'notShown',
  CommandRejectionKnown.idReused => 'idReused',
  CommandRejectionKnown.invalid => 'invalid',
  CommandRejectionKnown.tooManyDevices => 'tooManyDevices',
  CommandRejectionKnown.spaceFull => 'spaceFull',
  CommandRejectionKnown.busy => 'busy',
  CommandRejectionKnown.nameTaken => 'nameTaken',
  CommandRejectionKnown.folderRefused => 'folderRefused',
  CommandRejectionKnown.computerUnreachable => 'computerUnreachable',
  CommandRejectionKnown.computerFull => 'computerFull',
  CommandRejectionKnown.botWorking => 'botWorking',
  CommandRejectionKnown.loginMayNotPublish => 'loginMayNotPublish',
  CommandRejectionKnown.madeInFile => 'madeInFile',
  CommandRejectionKnown.tooMany => 'tooMany',
  CommandRejectionKnown.waitingFull => 'waitingFull',
  CommandRejectionKnown.noticesFull => 'noticesFull',
  CommandRejectionKnown.spaceNotEmpty => 'spaceNotEmpty',
  CommandRejectionKnown.offerGone => 'offerGone',
  CommandRejectionKnown.updateOpen => 'updateOpen',
  CommandRejectionKnown.updateChanging => 'updateChanging',
  CommandRejectionKnown.needsComputer => 'needsComputer',
  CommandRejectionKnown.taskNotFound => 'taskNotFound',
  CommandRejectionKnown.taskEnded => 'taskEnded',
  CommandRejectionKnown.routineNotFound => 'routineNotFound',
  CommandRejectionKnown.routineChangedMeanwhile => 'routineChangedMeanwhile',
  CommandRejectionKnown.routineRunOpen => 'routineRunOpen',
  CommandRejectionKnown.tooManyRoutines => 'tooManyRoutines',
  CommandRejectionKnown.unknownZone => 'unknownZone',
  CommandRejectionKnown.noDays => 'noDays',
  CommandRejectionKnown.botNotInChannel => 'botNotInChannel',
  CommandRejectionUnknown(:final raw) => '?$raw',
};

String _author(Author author) => switch (author) {
  PersonAuthor() => 'person',
  BotAuthor() => 'bot',
  RoutineAuthor() => 'routine',
  AuthorUnknown(:final raw) => _unknown(raw, 'kind'),
};

/// What it came from, its state, and how it ended when it did.
String _task(Task task) => [
  'task',
  switch (task.origin) {
    TaskOriginMessage() => 'message',
    RoutineOrigin() => 'routine',
    TaskOriginUnknown(:final raw) => _unknown(raw, 'kind'),
  },
  _taskState(task.state),
  if (task.outcome case final outcome?) _taskOutcome(outcome),
].join(' ');

String _taskOutcome(TaskOutcome outcome) => switch (outcome) {
  TaskOutcomeDone() => 'done',
  FailedTask(:final why) => 'failed ${_taskFailure(why)}',
  TaskOutcomeCancelled() => 'cancelled',
  TaskOutcomeUnknown(:final raw) => _unknown(raw, 'how'),
};

/// Its days or kind, its state, its last run, and what its notices tell.
String _routine(Routine routine) => [
  'routine',
  _schedule(routine.plan.schedule),
  switch (routine.state) {
    RoutineStateActive() => 'active',
    RoutinePause(:final why) => 'paused ${_pauseReason(why)}',
    RoutineStateUnknown(:final raw) => _unknown(raw, 'state'),
  },
  if (routine.lastRun case final last?) _run(last),
  if (routine.openRun case final open?) 'open ${_run(open)}',
  ...routine.notices.map((n) => 'notice ${_routineWriting(n.what)}'),
].join(' ');

String _schedule(RoutineSchedule schedule) => switch (schedule) {
  WeeklySchedule(:final days) => ['weekly', ...days.map(_weekday)].join(' '),
  RoutineScheduleUnknown(:final raw) => _unknown(raw, 'kind'),
};

/// What made it, how far it came, and what kept it from its time.
String _run(RoutineRun run) => [
  'run',
  _runCause(run.cause),
  ...switch (run.progress) {
    RunProgressWaiting() => ['waiting'],
    RunWork(:final state, :final outcome, :final lateWhy) => [
      'began',
      _taskState(state),
      if (outcome != null) _taskOutcome(outcome),
      if (lateWhy != null) _late(lateWhy),
    ],
    MissedRun(:final why) => ['didNotRun', _runObstacle(why)],
    RunProgressUnknown(:final raw) => [_unknown(raw, 'kind')],
  },
].join(' ');

String _late(RunObstacle why) => 'late ${_runObstacle(why)}';

String _weekday(Weekday value) => switch (value) {
  WeekdayKnown.monday => 'monday',
  WeekdayKnown.tuesday => 'tuesday',
  WeekdayKnown.wednesday => 'wednesday',
  WeekdayKnown.thursday => 'thursday',
  WeekdayKnown.friday => 'friday',
  WeekdayKnown.saturday => 'saturday',
  WeekdayKnown.sunday => 'sunday',
  WeekdayUnknown(:final raw) => '?$raw',
};

String _pauseReason(PauseReason value) => switch (value) {
  PauseReasonKnown.owner => 'owner',
  PauseReasonKnown.failures => 'failures',
  PauseReasonKnown.botLeftChannel => 'botLeftChannel',
  PauseReasonKnown.channelRemoved => 'channelRemoved',
  PauseReasonUnknown(:final raw) => '?$raw',
};

String _routineWriting(RoutineWriting value) => switch (value) {
  RoutineWritingKnown.created => 'created',
  RoutineWritingKnown.changed => 'changed',
  RoutineWritingUnknown(:final raw) => '?$raw',
};

String _runCause(RunCause value) => switch (value) {
  RunCauseKnown.schedule => 'schedule',
  RunCauseKnown.owner => 'owner',
  RunCauseUnknown(:final raw) => '?$raw',
};

String _runObstacle(RunObstacle value) => switch (value) {
  RunObstacleKnown.computerOff => 'computerOff',
  RunObstacleKnown.botPaused => 'botPaused',
  RunObstacleKnown.botBusy => 'botBusy',
  RunObstacleKnown.lastRunAwaitsOwner => 'lastRunAwaitsOwner',
  RunObstacleKnown.lastRunOpen => 'lastRunOpen',
  RunObstacleKnown.othersRunning => 'othersRunning',
  RunObstacleKnown.usageLimit => 'usageLimit',
  RunObstacleKnown.spaceFull => 'spaceFull',
  RunObstacleKnown.routinePaused => 'routinePaused',
  RunObstacleKnown.botLeftChannel => 'botLeftChannel',
  RunObstacleKnown.channelRemoved => 'channelRemoved',
  RunObstacleKnown.planChanged => 'planChanged',
  RunObstacleUnknown(:final raw) => '?$raw',
};

String _taskFailure(TaskFailure why) => switch (why) {
  TaskFailureKnown.botFailed => 'botFailed',
  TaskFailureKnown.interrupted => 'interrupted',
  TaskFailureKnown.tookTooLong => 'tookTooLong',
  TaskFailureUnknown(:final raw) => '?$raw',
};

String _taskState(TaskState state) => switch (state) {
  TaskStateWaiting() => 'waiting',
  TaskStateRunning() => 'running',
  Suspension(:final reason) => 'suspended ${_reason(reason)}',
  TaskStateFinished() => 'finished',
  TaskStateUnknown(:final raw) => _unknown(raw, 'state'),
};

String _decision(Decision decision) => switch (decision) {
  DecisionKnown.approve => 'approve',
  DecisionKnown.deny => 'deny',
  DecisionUnknown(:final raw) => '?$raw',
};

String _reason(SuspendReason reason) => switch (reason) {
  SuspendReasonKnown.awaitingAuthorization => 'awaitingAuthorization',
  SuspendReasonKnown.rateLimited => 'rateLimited',
  SuspendReasonKnown.serverOffline => 'serverOffline',
  SuspendReasonKnown.botPaused => 'botPaused',
  SuspendReasonKnown.stepsLeft => 'stepsLeft',
  SuspendReasonUnknown(:final raw) => '?$raw',
};

String _unknown(Map<String, Object?> raw, String tag) => '?${raw[tag] ?? ''}';
