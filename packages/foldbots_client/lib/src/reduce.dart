// The pure functions that change the state. No I/O here: `client.dart` feeds them every command it
// sends and every frame it receives, in order.
import 'dart:math';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'bots.dart';
import 'channels.dart';
import 'collections.dart';
import 'devices.dart';
import 'edit_bot.dart';
import 'history.dart';
import 'notices.dart';
import 'read.dart';
import 'routines.dart';
import 'state.dart';
import 'status.dart';
import 'tasks.dart';
import 'text.dart';
import 'update.dart';

/// The messages a channel's history grows to on its own. Only the owner reading older ones passes it.
const messagesHeld = 400;

/// The ended requests remembered of those this client saw end.
const endedHeld = 30;

const _busy = Rejected(CommandRejectionKnown.busy);
const _notFound = Rejected(CommandRejectionKnown.notFound);
const _noTask = Rejected(CommandRejectionKnown.taskNotFound);

// Commands

/// The client made a command: shows the owner's message, a part of the text [textId], or answer as
/// being sent.
ClientState sent(
  ClientState state,
  CommandEnvelope envelope, [
  CommandId? textId,
]) {
  final CommandEnvelope(:commandId, :command) = envelope;
  final next = state.copyWith(pending: state.pending.plus(commandId, command));
  switch (command) {
    case PostMessage(:final channelId, :final text, :final to):
      final echo = Outgoing(
        attachments: command.attachments,
        commandId: commandId,
        textId: textId ?? commandId,
        channelId: channelId,
        text: text,
        to: to,
        status: const Sending(),
      );
      final again = state.outgoing.any((o) => o.commandId == commandId);
      return next.copyWith(
        outgoing: again
            ? [
                for (final o in state.outgoing)
                  o.commandId == commandId ? echo : o,
              ]
            : [...state.outgoing, echo],
      );
    case AnswerBotRequest(:final requestId, :final reply):
      return next.copyWith(
        answers: state.answers.plus(
          requestId,
          Answer(commandId: commandId, reply: reply, status: const Sending()),
        ),
      );
    case NoticeBots(:final notices):
      final again = {for (final n in notices) n.noticeId};
      return next.copyWith(
        noticesRefused: state.noticesRefused.difference(again),
      );
    case ReadMessages(:final channelId):
      return next.copyWith(pageRefusals: state.pageRefusals.minus(channelId));
    case ReadRequest(:final requestId):
      return next.copyWith(
        requestRefusals: state.requestRefusals.minus(requestId),
      );
    case EditBot(:final botId):
      return next.copyWith(
        savings: state.savings.plus(
          botId,
          Saving(
            commandId: commandId,
            command: command,
            status: const Sending(),
          ),
        ),
      );
    case PauseBot(:final botId):
      return _withPause(next, botId, true, const Sending());
    case ResumeBot(:final botId):
      return _withPause(next, botId, false, const Sending());
    case RemoveBot(:final botId):
      return next.copyWith(
        botRemovals: state.botRemovals.plus(botId, const Sending()),
      );
    case RemoveDevice(:final clientId):
      final devices = state.devices ?? const <Device>[];
      final note = RemovedDevice(
        clientId: clientId,
        name: devices.find((d) => d.clientId == clientId)?.name ?? '',
        letIn: [
          for (final d in letInBy(devices, clientId, state.removed)) d.clientId,
        ],
        looked: false,
      );
      return next.copyWith(
        removals: state.removals.plus(clientId, const Sending()),
        removed: [
          for (final r in state.removed)
            if (r.clientId != clientId) r,
          note,
        ],
      );
    case MakeBot():
      return next.copyWith(
        making: (
          Making(
            commandId: commandId,
            command: command,
            status: const Sending(),
          ),
        ),
      );
    case MakeChannel(:final name):
      return _withAct(next, null, _acting(envelope, name));
    case EditChannel(:final channelId) || RemoveChannel(:final channelId):
      final name = channelById(state, channelId)?.name ?? '';
      return _withAct(next, channelId, _acting(envelope, name));
    case ReadFolderNotices(:final botId):
      final shown = noticeOf(state, botId);
      if (shown == null) return next;
      return next.copyWith(
        folderNotices: state.folderNotices.plus(
          botId,
          NoticesRead(asked: noticeKey(shown), notices: null),
        ),
      );
    case CommandMakeDeviceLink():
      return next.copyWith(link: (LinkMaking(commandId),));
    case EndDeviceLink(:final linkId):
      return withCancel(next, linkId, const Sending());
    case CommandLookForUpdate() || StartUpdate() || LeaveUpdate():
      final asked = UpdateAsked(
        commandId: commandId,
        command: command,
        known: runsOf(state.update.now),
        status: const Sending(),
      );
      return next.copyWith(update: state.update.copyWith(asked: (asked,)));
    case final ReadTasks read:
      return next.copyWith(tasks: withPageRefusal(state.tasks, read, null));
    case ReadTask(:final taskId):
      return next.copyWith(
        tasks: state.tasks.copyWith(
          refusals: state.tasks.refusals.minus(taskId),
        ),
      );
    case CancelTask(:final taskId):
      return next.copyWith(
        tasks: withCancelOf(state.tasks, taskId, const Sending()),
      );
    case ReadRoutines():
      return next.copyWith(
        routines: state.routines.copyWith(
          pages: state.routines.pages.refused(null),
        ),
      );
    case ReadRoutineRuns(:final routineId):
      return next.copyWith(
        routines: withRunsRefusal(state.routines, routineId, null),
      );
    case CreateRoutine() ||
        ChangeRoutine() ||
        PauseRoutine() ||
        ResumeRoutine() ||
        RunRoutine() ||
        RemoveRoutine():
      return next.copyWith(
        routines: withRoutineAsked(state.routines, commandId, command),
      );
    case Hello() ||
        DismissUpdateNotice() ||
        CommandPing() ||
        CommandReadState() ||
        ReadEndedRequests() ||
        MarkRead() ||
        DismissAway() ||
        RenameBot() ||
        AnswerAuthorization() ||
        NoticeDevice() ||
        ReadFolders() ||
        ReadBotSettings() ||
        ReadRemovedBots() ||
        ReadRemovedBotNotices() ||
        ReadMessageFiles() ||
        MakeSpace() ||
        RenameSpace() ||
        RemoveSpace() ||
        DismissRoutineNotice() ||
        CommandUnknown():
      return next;
  }
}

ChannelAct _acting(CommandEnvelope envelope, String name) => ChannelAct(
  commandId: envelope.commandId,
  command: envelope.command,
  name: name,
  status: const Sending(),
);

ClientState _withPause(
  ClientState state,
  BotId botId,
  bool paused,
  ActStatus status,
) => state.copyWith(
  pauses: state.pauses.plus(botId, Pausing(paused: paused, status: status)),
);

/// The answer of a read, or of a ping, matters only on the connection that asked.
bool isRead(Command command) => switch (command) {
  Hello() ||
  CommandPing() ||
  CommandReadState() ||
  ReadMessages() ||
  ReadEndedRequests() ||
  ReadRequest() ||
  ReadMessageFiles() ||
  ReadFolders() ||
  ReadBotSettings() ||
  ReadRemovedBots() ||
  ReadFolderNotices() ||
  ReadRemovedBotNotices() ||
  ReadTasks() ||
  ReadTask() ||
  ReadRoutines() ||
  ReadRoutineRuns() => true,
  _ => false,
};

/// What is not sent again on the next connection. A removal that waited would happen long after the
/// owner asked, out of their sight, and so would a change of folder, or a pause that they ended
/// since on another device. The answer with a link's code comes once. A link that is to be cancelled
/// lets a device in while that waits. A look for a newer version is asked again by the page that
/// wants it.
bool _isNowOrNever(Command command) => switch (command) {
  RemoveDevice() ||
  RemoveChannel() ||
  CommandMakeDeviceLink() ||
  EndDeviceLink() ||
  CommandLookForUpdate() ||
  EditBot() ||
  PauseBot() ||
  ResumeBot() ||
  RemoveBot() ||
  CancelTask() ||
  ChangeRoutine() ||
  PauseRoutine() ||
  ResumeRoutine() ||
  RunRoutine() ||
  RemoveRoutine() => true,
  _ => false,
};

/// The connection ended. The owner's other commands stay pending: the next connection sends them
/// again. The whole requests read stay on screen, but an approval needs one read on the connection
/// it goes on. [clock]: the client's, now.
ClientState disconnected(
  ClientState state, {
  CloseReason? closed,
  int clock = 0,
}) {
  final lost = Unsure(clock + lostAnswerMs);
  // The answer of one that was on its way is lost.
  ActStatus unsure(ActStatus status, Unsure lost) =>
      status is Sending ? lost : status;
  return state.copyWith(
    closed: (closed,),
    details: const {},
    fadedDetails: {...state.fadedDetails, ...state.details},
    status: state.status == ConnectionStatus.outdated
        ? ConnectionStatus.outdated
        : ConnectionStatus.offline,
    pending: state.pending.only(
      (_, command) => !isRead(command) && !_isNowOrNever(command),
    ),
    folderNotices: state.folderNotices.only((_, read) => read.notices != null),
    removals: state.removals.map(
      (id, s) => MapEntry(id, unsure(s, const Unsure())),
    ),
    botRemovals: state.botRemovals.map(
      (id, s) => MapEntry(id, unsure(s, lost)),
    ),
    pauses: state.pauses.map(
      (id, p) => MapEntry(
        id,
        Pausing(paused: p.paused, status: unsure(p.status, lost)),
      ),
    ),
    savings: state.savings.map(
      (id, s) => MapEntry(id, s.now(unsure(s.status, lost))),
    ),
    tasks: state.tasks.copyWith(
      cancels: state.tasks.cancels.map(
        (id, s) => MapEntry(id, unsure(s, lost)),
      ),
    ),
    routines: state.routines.copyWith(
      acts: state.routines.acts.map(
        // A new one waits for the next connection.
        (id, a) => MapEntry(id, id == null ? a : a.now(unsure(a.status, lost))),
      ),
    ),
    link: state.link is LinkMaking
        ? (const LinkFailed(Unheard.noAnswer),)
        : null,
    update: state.update.asked?.command is CommandLookForUpdate
        ? state.update.copyWith(asked: (null,))
        : null,
  );
}

/// This device is not authorised: nothing of the space stays.
ClientState shutOut(Barred why, {required bool lostText, bool? others}) =>
    ClientState(
      status: ConnectionStatus.offline,
      entry: EntryBarred(why, lostText: lostText, others: others),
    );

/// A command is over, with no effect.
ClientState refused(ClientState state, CommandId commandId, Failed failed) {
  final command = state.pending[commandId];
  if (command == null) return state;
  final reason = failed.reason;
  final next = state.copyWith(pending: state.pending.minus(commandId));
  switch (command) {
    case PostMessage(:final channelId):
      // The parts after it stop with it: a text never arrives with a hole, or out of order.
      final from = state.outgoing.indexWhere((o) => o.commandId == commandId);
      final stopped = {
        if (from >= 0)
          for (final o in state.outgoing.skip(from))
            if (o.textId == state.outgoing[from].textId) o.commandId,
      };
      final isFull =
          reason == const Rejected(CommandRejectionKnown.waitingFull);
      return next.copyWith(
        waitingFull: isFull ? {...state.waitingFull, channelId} : null,
        pending: next.pending.only((id, _) => !stopped.contains(id)),
        outgoing: [
          for (final o in state.outgoing)
            stopped.contains(o.commandId) ? o.now(Failed(reason)) : o,
        ],
      );
    case AnswerBotRequest(:final requestId):
      final answer = state.answers[requestId];
      if (answer?.commandId != commandId) return next;
      final after = _withAnswer(next, requestId, answer!, Failed(reason));
      // The service cannot tie the approval to a read: the request must be read, and shown, again.
      return reason == const Rejected(CommandRejectionKnown.notShown)
          ? _fadeDetail(after, requestId)
          : after;
    case NoticeBots(:final notices):
      return next.copyWith(
        noticesRefused: {
          ...state.noticesRefused,
          for (final n in notices) n.noticeId,
        },
      );
    case ReadMessages(:final channelId):
      return next.copyWith(
        pageRefusals: state.pageRefusals.plus(channelId, reason),
      );
    case ReadRequest(:final requestId):
      return next.copyWith(
        requestRefusals: state.requestRefusals.plus(requestId, reason),
      );
    // The words of the message are there. Its files are read again after the next state.
    case ReadMessageFiles(:final messageId):
      return next.copyWith(files: state.files.withRefusal(messageId));
    case ReadEndedRequests(:final channelId):
      // The lines of the ended requests are missed, and nothing else: no more of them is asked for
      // until the next state read.
      return next.copyWith(
        endedPages: state.endedPages.plus(
          channelId,
          EndedPage(
            requests: state.endedPages[channelId]?.requests ?? const [],
            hasOlder: false,
            isStale: false,
          ),
        ),
      );
    case Hello():
      return reason == const Rejected(CommandRejectionKnown.unsupportedVersion)
          ? next.copyWith(
              status: ConnectionStatus.outdated,
              // The service is back, so a change of version is over. What it says of updates from
              // now on, this app cannot know.
              update: state.update.copyWith(now: (null,), isLate: false),
            )
          : next;
    case MakeBot():
      if (state.making?.commandId != commandId) return next;
      final made = madeBy(state, command);
      if (made != null) {
        return _withMade(next, commandId, command, (
          botId: made.botId,
          channelId: made.channelId,
          folder: null,
        ));
      }
      // The guided page goes to the question that the refusal is about.
      final about = switch (reason) {
        Rejected(rejection: CommandRejectionKnown.nameTaken) => MakeStep.name,
        Rejected(rejection: CommandRejectionKnown.folderRefused) =>
          MakeStep.folder,
        _ => null,
      };
      final draft = state.draft;
      return next.copyWith(
        draft: about != null && draft?.page == MakePage.guided
            ? (draft!.copyWith(at: about),)
            : null,
        making: (
          Making(commandId: commandId, command: command, status: failed),
        ),
      );
    case MakeChannel():
      final made = channelMadeBy(state, command);
      return made == null
          ? _actEnds(next, commandId, null, Failed(reason))
          : _actEnds(next, commandId, null, const Accepted(), made);
    case EditChannel(:final channelId):
      return _actEnds(next, commandId, channelId, Failed(reason));
    case RemoveChannel(:final channelId): // one that is not there is gone
      return reason == _notFound
          ? _applied(state, commandId, command)
          : _actEnds(next, commandId, channelId, Failed(reason));
    case ReadFolders(:final path):
      if (_isForgotten(state, command)) return next;
      return _onFolder(
        next,
        path,
        (list) =>
            FolderList(folders: list.folders, more: list.more, failed: failed),
      );
    case ReadBotSettings(:final botId):
      return next.copyWith(
        draft: (_following(state, botId, null),),
        settings: state.settings.plus(
          botId,
          SettingsRead(
            settings: state.settings[botId]?.settings,
            isStale: true,
            reason: reason,
          ),
        ),
      );
    case EditBot(:final botId):
      final saving = state.savings[botId];
      if (saving?.commandId != commandId) return next;
      return next.copyWith(
        savings: state.savings.plus(botId, saving!.now(failed)),
      );
    case PauseBot(:final botId):
      return _withPause(next, botId, true, Failed(reason));
    case ResumeBot(:final botId):
      return _withPause(next, botId, false, Failed(reason));
    case RemoveBot(:final botId):
      return next.copyWith(
        botRemovals: state.botRemovals.plus(botId, Failed(reason)),
      );
    case ReadRemovedBots(): // no more of them is offered until the next state read
      return next.copyWith(olderRemoved: reason == _busy && state.olderRemoved);
    case ReadRemovedBotNotices(:final before):
      // No more of them is asked for until the next state read.
      return state.noticesBefore == before
          ? next.copyWith(noticesBefore: (null,))
          : next;
    case EndDeviceLink(:final linkId):
      return withCancel(next, linkId, Failed(reason));
    case RemoveDevice(:final clientId):
      return reason == _notFound
          ? _applied(state, commandId, command)
          : removalFailed(next, clientId, reason);
    case CommandMakeDeviceLink():
      return isMakingLink(state, commandId)
          ? next.copyWith(link: (LinkFailed(reason),))
          : next;
    case CommandLookForUpdate() || StartUpdate() || LeaveUpdate():
      return next.copyWith(
        update: withUpdateRefused(state.update, commandId, failed),
      );
    case final ReadTasks read:
      return next.copyWith(tasks: withPageRefusal(state.tasks, read, reason));
    case ReadTask(:final taskId):
      final held = reason == _noTask
          ? withoutTask(state.tasks, taskId)
          : state.tasks;
      return next.copyWith(
        tasks: held.copyWith(refusals: held.refusals.plus(taskId, reason)),
      );
    case CancelTask(:final taskId):
      final held = reason == _noTask
          ? withoutTask(state.tasks, taskId)
          : state.tasks;
      return held.cancels.containsKey(taskId)
          ? next.copyWith(tasks: withCancelOf(held, taskId, failed))
          : next;
    case final ReadRoutines read:
      return next.copyWith(routines: withoutPage(state.routines, read, reason));
    case ReadRoutineRuns(:final routineId):
      return next.copyWith(
        routines: withRunsRefusal(state.routines, routineId, reason),
      );
    case CreateRoutine() ||
        ChangeRoutine() ||
        PauseRoutine() ||
        ResumeRoutine() ||
        RunRoutine() ||
        RemoveRoutine():
      return next.copyWith(
        routines: withRoutineAnswer(state.routines, commandId, command, failed),
      );
    case DismissUpdateNotice() ||
        CommandPing() ||
        CommandReadState() ||
        MarkRead() ||
        DismissAway() ||
        RenameBot() ||
        AnswerAuthorization() ||
        NoticeDevice() ||
        ReadFolderNotices() ||
        MakeSpace() ||
        RenameSpace() ||
        RemoveSpace() ||
        DismissRoutineNotice() ||
        CommandUnknown():
      return next;
  }
}

ClientState _withAnswer(
  ClientState state,
  BotRequestId requestId,
  Answer answer,
  Delivery status,
) => state.copyWith(
  answers: state.answers.plus(
    requestId,
    Answer(commandId: answer.commandId, reply: answer.reply, status: status),
  ),
);

ClientState _withAct(ClientState state, ChannelId? of, ChannelAct act) =>
    state.copyWith(channelActs: state.channelActs.plus(of, act));

/// What came of the command, when it is still the last one about that channel.
ClientState _actEnds(
  ClientState state,
  CommandId commandId,
  ChannelId? of,
  Delivery status, [
  ChannelId? channelId,
]) {
  final act = state.channelActs[of];
  return act == null || act.commandId != commandId
      ? state
      : _withAct(state, of, act.now(status, channelId));
}

/// The channel was not removed: nothing waits for a connection to do it.
ClientState channelStays(ClientState state, RemoveChannel command) => _withAct(
  state,
  command.channelId,
  ChannelAct(
    commandId: null,
    command: command,
    name: channelById(state, command.channelId)?.name ?? '',
    status: const Failed(Unheard.noAnswer),
  ),
);

/// The device is still in: what was noted of it is of no use.
ClientState removalFailed(
  ClientState state,
  ClientId clientId,
  Reason reason,
) => state.copyWith(
  removals: state.removals.plus(clientId, Failed(reason)),
  removed: [
    for (final r in state.removed)
      if (r.clientId != clientId) r,
  ],
);

/// What came of cancelling the open link. The service does not find one that is over: how it ended
/// comes by itself, or with the next state.
ClientState withCancel(
  ClientState state,
  DeviceLinkId linkId,
  Delivery? cancel,
) {
  final link = state.link;
  if (link is! LinkOpen || link.linkId != linkId) return state;
  return state.copyWith(
    link: (
      cancel == const Failed(_notFound)
          ? LinkEnded(linkId, LinkOver.over)
          : link.cancelled(cancel),
    ),
  );
}

/// The owner still waits for the link this command asked for.
bool isMakingLink(ClientState state, CommandId commandId) =>
    switch (state.link) {
      LinkMaking(commandId: final asked) => asked == commandId,
      _ => false,
    };

/// A command took effect, now or when it was first sent.
ClientState _applied(ClientState state, CommandId commandId, Command command) {
  final next = state.copyWith(pending: state.pending.minus(commandId));
  switch (command) {
    case PostMessage(:final channelId):
      return next.copyWith(
        waitingFull: state.waitingFull.minus(channelId),
        outgoing: [
          for (final o in state.outgoing)
            o.commandId == commandId ? o.now(const Accepted()) : o,
        ],
      );
    case AnswerBotRequest(:final requestId, :final reply):
      final answer = state.answers[requestId];
      if (answer != null && answer.commandId == commandId) {
        return _withAnswer(next, requestId, answer, const Accepted());
      }
      // A state read already said the request ended, not how: this says how.
      final clientId = state.clientId;
      final said = _answerOf(reply);
      if (clientId == null || said == null) return next;
      final resolution = ClientAnswer(clientId: clientId, answer: said);
      return next.copyWith(
        ended: [
          for (final e in state.ended)
            e.request.requestId == requestId && e.resolution == null
                ? WatchedEnd(
                    request: e.request,
                    resolution: resolution,
                    after: e.after,
                  )
                : e,
        ],
      );
    // A read answered with no data: this build cannot use the answer, and asking again gets the same.
    case ReadMessages() ||
        ReadEndedRequests() ||
        ReadRequest() ||
        ReadMessageFiles() ||
        MakeBot() ||
        MakeChannel() ||
        ReadFolders() ||
        ReadBotSettings() ||
        ReadRemovedBots() ||
        ReadRemovedBotNotices() ||
        ReadTasks() ||
        ReadTask() ||
        ReadRoutines() ||
        ReadRoutineRuns() ||
        CreateRoutine():
      return refused(state, commandId, const Failed(Unheard.unknownReply));
    case EditBot(:final botId):
      final saving = state.savings[botId];
      if (saving?.commandId != commandId) return next;
      final settings = state.settings[botId]?.settings;
      return next.copyWith(
        settings: settings == null
            ? null
            : state.settings.plus(
                botId,
                SettingsRead(
                  settings: settingsAfter(settings, command),
                  isStale: true,
                  reason: state.settings[botId]?.reason,
                ),
              ),
        edit: (leftAfter(state, command),),
        savings: state.savings.plus(botId, saving!.now(const Accepted())),
      );
    case PauseBot(:final botId):
      return state.pauses.containsKey(botId)
          ? _withPause(next, botId, true, const Accepted())
          : next;
    case ResumeBot(:final botId):
      return state.pauses.containsKey(botId)
          ? _withPause(next, botId, false, const Accepted())
          : next;
    case RemoveBot(:final botId):
      return state.botRemovals.containsKey(botId)
          ? next.copyWith(
              botRemovals: state.botRemovals.plus(botId, const Accepted()),
            )
          : next;
    case EditChannel(:final channelId) || RemoveChannel(:final channelId):
      return _actEnds(next, commandId, channelId, const Accepted(), channelId);
    case EndDeviceLink(:final linkId):
      final link = state.link;
      return link is LinkOpen && link.linkId == linkId
          ? next.copyWith(link: (LinkEnded(linkId, LinkOver.cancelledHere),))
          : next;
    case RemoveDevice(:final clientId):
      // The list says when it left, and it may have said so already.
      return state.removals.containsKey(clientId)
          ? next.copyWith(
              removals: state.removals.plus(clientId, const Accepted()),
            )
          : next;
    case CommandLookForUpdate():
      // The state has what came of it, or is about to.
      return next.copyWith(
        update: withAsked(state.update, commandId, (_) => null),
      );
    case StartUpdate() || LeaveUpdate():
      return next.copyWith(
        update: withAsked(
          state.update,
          commandId,
          (asked) => asked.now(const Accepted()),
        ),
      );
    case CancelTask(:final taskId):
      return state.tasks.cancels.containsKey(taskId)
          ? next.copyWith(
              tasks: withCancelOf(state.tasks, taskId, const Accepted()),
            )
          : next;
    case ChangeRoutine() ||
        PauseRoutine() ||
        ResumeRoutine() ||
        RunRoutine() ||
        RemoveRoutine():
      return next.copyWith(
        routines: withRoutineAnswer(
          state.routines,
          commandId,
          command,
          const Accepted(),
        ),
      );
    case Hello() ||
        DismissUpdateNotice() ||
        CommandPing() ||
        CommandReadState() ||
        MarkRead() ||
        DismissAway() ||
        RenameBot() ||
        AnswerAuthorization() ||
        NoticeDevice() ||
        // The client asks for another: the code of this one reached no one.
        CommandMakeDeviceLink() ||
        NoticeBots() ||
        ReadFolderNotices() ||
        MakeSpace() ||
        RenameSpace() ||
        RemoveSpace() ||
        DismissRoutineNotice() ||
        CommandUnknown():
      return next;
  }
}

RequestAnswer? _answerOf(RequestReply reply) => switch (reply) {
  OnceApproval() => RequestAnswerKnown.approveOnce,
  SessionApproval() => RequestAnswerKnown.approveForSession,
  Replies() => RequestAnswerKnown.reply,
  RequestReplyDeny() => RequestAnswerKnown.deny,
  DenialNote() => RequestAnswerKnown.denyWithNote,
  RequestReplyCancelTask() => RequestAnswerKnown.cancelTask,
  RequestReplyDismiss() => RequestAnswerKnown.dismiss,
  RequestReplyUnknown() => null,
};

// Frames

/// Applies one frame from the service. An ignored frame returns the same [state]. [clock]: the
/// client's, as the frame arrived.
ClientState received(ClientState state, ServiceFrame frame, [int clock = 0]) {
  final next = settled(_receivedFrame(state, frame, clock), clock);
  final draft = next.channelDraft;
  if (draft == null ||
      (identical(next.channels, state.channels) &&
          identical(next.bots, state.bots))) {
    return next;
  }
  return next.copyWith(channelDraft: (followed(next, draft),));
}

ClientState _receivedFrame(ClientState state, ServiceFrame frame, int clock) {
  switch (frame) {
    case ReplyEnvelope(:final commandId, :final at, :final reply):
      final command = state.pending[commandId];
      if (command == null) return state;
      if (reply is DeviceLinkMade && command is CommandMakeDeviceLink) {
        return _withLink(state, commandId, reply, clock - milliseconds(at));
      }
      final next = _withReply(state, commandId, command, reply);
      return reply is StateRead && command is CommandReadState
          ? next.copyWith(
              update: withUpdate(next.update, reply.update, at, clock),
            )
          : next;
    case EventEnvelope(:final seq, :final at, :final event):
      final position = state.position;
      if (position != null && seq <= position) return state;
      final next = state.copyWith(position: (seq,));
      return event is UpdateChanged
          ? next.copyWith(
              update: withUpdate(next.update, event.update, at, clock),
            )
          : _withEvent(next, event, at);
  }
}

/// [ahead]: the client's clock less the service's.
ClientState _withLink(
  ClientState state,
  CommandId commandId,
  DeviceLinkMade made,
  int ahead,
) {
  final next = state.copyWith(pending: state.pending.minus(commandId));
  if (!isMakingLink(state, commandId)) return next;
  return next.copyWith(
    link: (
      LinkOpen(
        linkId: made.linkId,
        code: made.code,
        address: made.address,
        endsAt: milliseconds(made.endsAt) + ahead,
        known: {for (final d in state.devices ?? const <Device>[]) d.clientId},
      ),
    ),
  );
}

/// The time of the open link is over by the client's clock.
ClientState linkTimeOver(ClientState state) => switch (state.link) {
  LinkOpen(:final linkId) => state.copyWith(
    link: (LinkEnded(linkId, LinkOver.timeOver),),
  ),
  _ => state,
};

/// The list of devices as the service has it now. [read]: from a state read, before which nothing
/// asked on another connection is still to happen.
ClientState _withDevices(
  ClientState state,
  List<Device> devices, {
  required bool read,
}) {
  final ids = {for (final d in devices) d.clientId};
  final removals = <ClientId, ActStatus>{
    for (final MapEntry(key: id, value: status) in state.removals.entries)
      if (ids.contains(id) && !(read && status is Accepted))
        id: status is Unsure && read ? const Failed(Unheard.noAnswer) : status,
  };
  bool goesOn(ClientId id) =>
      ids.contains(id) && removals.containsKey(id) && removals[id] is! Failed;
  // One that is still in with no removal under way here may be on its way out by another tab. A
  // state read is where a removal that came to nothing is found out.
  final noted = [
    for (final note in state.removed)
      if (!read || goesOn(note.clientId) || !ids.contains(note.clientId)) note,
  ];
  return state.copyWith(
    devices: (devices,),
    removals: removals,
    removed: keptNotes(devices, noted, state.clientId),
  );
}

ClientState _withReply(
  ClientState state,
  CommandId commandId,
  Command command,
  Reply reply,
) {
  ClientState answered() =>
      state.copyWith(pending: state.pending.minus(commandId));
  ClientState unknown() =>
      refused(state, commandId, const Failed(Unheard.unknownReply));
  switch ((command, reply)) {
    case (Hello(), Welcome(:final clientId, contractVersion: final version)):
      return answered().copyWith(
        clientId: (clientId,),
        serviceVersion: (version,),
      );
    case (CommandReadState(), final StateRead read):
      return _withStateRead(answered(), read);
    case (
      ReadMessages(:final channelId, :final before),
      final MessagesRead read,
    ):
      return channelId == read.channelId
          ? _withPage(answered(), read, before)
          : unknown();
    case (
      ReadEndedRequests(:final channelId, :final before),
      final EndedRequestsRead read,
    ):
      return channelId == read.channelId
          ? _withEndedPage(answered(), read, before)
          : unknown();
    case (
      ReadRequest(:final requestId),
      RequestRead(:final request, :final approvalToken),
    ):
      if (request.requestId != requestId) return unknown();
      if (!state.requests.any((r) => r.requestId == requestId)) {
        return answered(); // it ended meanwhile
      }
      return answered().copyWith(
        details: state.details.plus(
          requestId,
          RequestDetailRead(request: request, approvalToken: approvalToken),
        ),
        fadedDetails: state.fadedDetails.minus(requestId),
      );
    case (
      ReadMessageFiles(:final channelId, :final messageId),
      final MessageFilesRead read,
    ):
      return channelId == read.channelId && messageId == read.messageId
          ? _withFiles(answered(), channelId, messageId, read.files)
          : unknown();
    case (
      _,
      CommandRejected(:final reason, :final folderProblem, :final botId),
    ):
      // Only a busy service takes the same command again: it stays pending until the caller gives
      // up. A ping has its answer: the service is there.
      if (reason == CommandRejectionKnown.busy && command is! CommandPing) {
        return state;
      }
      return refused(
        state,
        commandId,
        Failed(Rejected(reason), folderProblem: folderProblem, botId: botId),
      );
    case (
      final MakeBot command,
      BotMade(:final botId, :final channelId, :final folder),
    ):
      return _withMade(answered(), commandId, command, (
        botId: botId,
        channelId: channelId,
        folder: folder,
      ));
    case (MakeChannel(), ChannelMade(:final channelId)):
      final next = _actEnds(
        answered(),
        commandId,
        null,
        const Accepted(),
        channelId,
      );
      // The service said before that it is there. Another device removed it since, or the news was
      // lost: the state says which.
      return channelById(state, channelId) != null ? next : _owingState(next);
    case (final ReadFolders command, final FoldersRead read):
      return _isForgotten(state, command)
          ? answered()
          : _withFolders(answered(), command, read);
    case (
      ReadBotSettings(botId: final asked),
      BotSettingsRead(:final botId, :final settings),
    ):
      if (asked != botId) return unknown();
      return answered().copyWith(
        draft: (_following(state, botId, workOf(settings)),),
        settings: state.settings.plus(
          botId,
          SettingsRead(settings: settings, isStale: false),
        ),
      );
    case (
          ReadFolderNotices(botId: final asked),
          FolderNoticesRead(:final botId, :final notices),
        )
        when asked == botId:
      return answered().copyWith(
        folderNotices: state.folderNotices.plus(
          botId,
          NoticesRead(
            asked: state.folderNotices[botId]?.asked ?? '',
            notices: notices,
          ),
        ),
      );
    case (ReadRemovedBots(:final before), final RemovedBotsRead read):
      return _withRemovedBots(answered(), read, before);
    case (
      ReadRemovedBotNotices(:final before),
      RemovedBotNoticesRead(:final notices, :final hasOlder),
    ):
      final known = {for (final n in notices) n.bot.botId};
      final next = answered().copyWith(
        removedNotices: [
          ...notices,
          for (final n in state.removedNotices)
            if (!known.contains(n.bot.botId)) n,
        ],
      );
      // A page that was asked for before the last state read says nothing of where the next one starts.
      return before != state.noticesBefore
          ? next
          : next.copyWith(
              noticesBefore: (
                hasOlder ? notices.firstOrNull?.bot.botId : null,
              ),
            );
    case (final ReadTasks command, final TasksRead read):
      return _withFaces(
        answered(),
        read.removedBots,
      ).copyWith(tasks: withTasksRead(state.tasks, command, read));
    case (
      ReadTask(:final taskId),
      TaskRead(:final task, :final request, :final removedBots),
    ):
      if (task.taskId != taskId) return unknown();
      final held = withTask(state.tasks, task);
      return _withFaces(answered(), removedBots).copyWith(
        tasks: held.copyWith(requests: held.requests.plus(taskId, request)),
      );
    case (final ReadRoutines command, final RoutinesRead read):
      return _withFaces(
        answered(),
        read.removedBots,
      ).copyWith(routines: withRoutinesRead(state.routines, command, read));
    case (final ReadRoutineRuns command, final RoutineRunsRead read):
      if (command.routineId != read.routineId) return unknown();
      return _withFaces(
        answered(),
        read.removedBots,
      ).copyWith(routines: withRunsRead(state.routines, command, read));
    case (CreateRoutine(), RoutineCreated(:final routineId)):
      return answered().copyWith(
        routines: withRoutineAnswer(
          state.routines,
          commandId,
          command,
          const Accepted(),
          routineId,
        ),
      );
    default: // answered, and not rejected
      return _applied(state, commandId, command);
  }
}

/// The draft, once it is known how the bot it starts from works, or that the service does not say.
BotDraft? _following(ClientState state, BotId botId, Work? work) {
  final draft = state.draft;
  return draft?.follows == botId
      ? draft!.copyWith(work: work, follows: (null,))
      : draft;
}

ClientState _withMade(
  ClientState state,
  CommandId commandId,
  MakeBot command,
  MadeBot made,
) => state.copyWith(
  hadBots: (state.hadBots == null ? null : true,),
  draft: (null,),
  making: (
    Making(
      commandId: commandId,
      command: command,
      status: const Accepted(),
      made: made,
    ),
  ),
);

ClientState _onFolder(
  ClientState state,
  FolderPath? path,
  FolderList Function(FolderList list) change,
) {
  final key = path ?? homeFolder;
  return state.copyWith(
    folders: state.folders.plus(
      key,
      change(state.folders[key] ?? const FolderList()),
    ),
  );
}

/// A page after another, of a list that was forgotten, or begun again, while the page was on its way.
bool _isForgotten(ClientState state, ReadFolders command) =>
    command.after != null &&
    state.folders[command.path ?? homeFolder]?.folders.lastOrNull?.name !=
        command.after;

/// The first page replaces what is held, and one after it goes behind it.
ClientState _withFolders(
  ClientState state,
  ReadFolders command,
  FoldersRead read,
) => _onFolder(
  state,
  command.path,
  (list) => FolderList(
    folders: command.after == null
        ? read.folders
        : [...list.folders, ...read.folders],
    // An empty page moves nothing: asking again would not either.
    more: read.more && read.folders.isNotEmpty,
  ),
);

/// The newest page replaces what is held. An older one goes in front of the bot it was read with, or
/// nowhere when that one is gone.
ClientState _withRemovedBots(
  ClientState state,
  RemovedBotsRead read,
  BotId? before,
) {
  final RemovedBotsRead(removedBots: page, :hasOlder) = read;
  if (before == null) {
    return state.copyWith(removedBots: (page,), olderRemoved: hasOlder);
  }
  final held = state.removedBots ?? const <RemovedBot>[];
  final at = held.indexWhere((b) => b.botId == before);
  if (at < 0) return state;
  // An empty page moves nothing: asking again would not either.
  return state.copyWith(
    removedBots: ([...page, ...held.skip(at)],),
    olderRemoved: hasOlder && page.isNotEmpty,
  );
}

/// What came of the acts on a bot whose answer was lost, by what the service says of it now. What is
/// there was done. What is not there may still be on its way, until the time of the service is over.
/// [clock]: the client's, now.
ClientState settled(ClientState state, int clock) {
  if (state.status != ConnectionStatus.live) return state;
  final cancels = settledCancels(state.tasks, clock);
  final routines = settledRoutines(state.routines, clock);
  var next =
      identical(cancels, state.tasks) && identical(routines, state.routines)
      ? state
      : state.copyWith(tasks: cancels, routines: routines);
  for (final MapEntry(key: botId, value: saving) in state.savings.entries) {
    if (saving.status case Unsure(:final until)) {
      final isDone = isAsAsked(next, saving.command);
      if (botById(next, botId) == null) {
        next = next.copyWith(savings: next.savings.minus(botId));
      } else if (isDone == AsAsked.yes) {
        next = next.copyWith(
          edit: (leftAfter(next, saving.command),),
          savings: next.savings.plus(botId, saving.now(const Accepted())),
        );
      } else if (clock >= (until ?? 0) && isDone != AsAsked.unread) {
        final reason = isDone == AsAsked.no
            ? Unheard.noAnswer
            : Unheard.neverKnown;
        next = next.copyWith(
          savings: next.savings.plus(botId, saving.now(Failed(reason))),
        );
      }
    }
  }
  for (final MapEntry(key: botId, value: pause) in state.pauses.entries) {
    if (pause.status case Unsure(:final until)) {
      final bot = botById(next, botId);
      if (bot == null) {
        next = next.copyWith(pauses: next.pauses.minus(botId));
      } else if ((bot.paused == true) == pause.paused) {
        next = _withPause(next, botId, pause.paused, const Accepted());
      } else if (clock >= (until ?? 0)) {
        next = _withPause(
          next,
          botId,
          pause.paused,
          const Failed(Unheard.noAnswer),
        );
      }
    }
  }
  for (final MapEntry(key: botId, value: status) in state.botRemovals.entries) {
    // One that is gone is told as any removal that was done.
    if (status case Unsure(:final until)
        when clock >= (until ?? 0) && botById(next, botId) != null) {
      next = next.copyWith(
        botRemovals: next.botRemovals.plus(
          botId,
          const Failed(Unheard.noAnswer),
        ),
      );
    }
  }
  return next;
}

/// How a bot works is read again for the changes whose time is over: the last read may be older than
/// what the computer did, and no event says so.
ClientState lostTimeOver(ClientState state, int clock) {
  final over = {
    for (final MapEntry(key: botId, value: saving) in state.savings.entries)
      if (saving.status case Unsure(:final until) when clock >= (until ?? 0))
        botId,
  };
  if (over.isEmpty) return state;
  return state.copyWith(
    settings: state.settings.map(
      (id, read) => MapEntry(id, over.contains(id) ? read.wanted : read),
    ),
  );
}

/// When the time of the next lost answer is over, or null when none waits.
int? nextLostAt(ClientState state, int clock) {
  int? next;
  void see(ActStatus status) {
    if (status case Unsure(:final until?) when until > clock) {
      next = min(next ?? until, until);
    }
  }

  for (final saving in state.savings.values) {
    see(saving.status);
  }
  for (final pause in state.pauses.values) {
    see(pause.status);
  }
  state.botRemovals.values.forEach(see);
  state.tasks.cancels.values.forEach(see);
  for (final act in state.routines.acts.values) {
    see(act.status);
  }
  return next;
}

/// The removed bots held that come before those of a state, which has only the last ones: their
/// conversations are still there to be read. Their notices come apart (`removedBotNotices`). None
/// when no bot is in both: what is between is not known.
List<RemovedBot> _olderThan(List<RemovedBot> read, List<RemovedBot> held) {
  final first = read.firstOrNull;
  if (first == null) return const [];
  final at = held.indexWhere((b) => b.botId == first.botId);
  return [
    for (final bot in held.take(max(0, at)))
      bot.folderNotice == null
          ? bot
          : RemovedBot(
              botId: bot.botId,
              name: bot.name,
              job: bot.job,
              look: bot.look,
              spaceId: bot.spaceId,
              channelId: bot.channelId,
              removedAt: bot.removedAt,
              lastMessage: bot.lastMessage,
            ),
  ];
}

/// Replaces everything the service owns. What was on screen stays there, faded, until it is read
/// again.
ClientState _withStateRead(ClientState state, StateRead read) {
  final open = {for (final r in read.requests) r.requestId};
  final channels = {for (final c in read.channels) c.channelId: c};
  final bots = {for (final b in read.bots) b.botId: b};
  final told = read.removedBots;
  final older = _olderThan(told ?? const [], state.removedBots ?? const []);
  final removedBots = told == null ? null : [...older, ...told];
  final readable = {
    ...channels.keys,
    for (final bot in removedBots ?? const <RemovedBot>[]) bot.channelId,
  };
  final faded = {
    ...state.faded,
    for (final channelId in state.histories.keys)
      channelId: shownHistory(state, channelId)?.messages ?? const <Message>[],
  };
  final link = state.link;
  final isAway = read.computer == ComputerStateKnown.unreachable;
  bool isHeldBack(ChannelId channelId) =>
      channels[channelId]?.botIds.any(
        (id) => isAway || (bots[id] != null && holdsMessages(bots[id]!)),
      ) ??
      false;
  final devices = read.devices;
  final base = devices == null
      ? state.copyWith(devices: (null,))
      : _withDevices(state, devices, read: true);
  return base.copyWith(
    link: switch (link) {
      // What the owner's own list says of a link that ended meanwhile is not enough to say that it
      // was used: the new device may have come in by another.
      LinkOpen(:final linkId) when linkId != read.openLinkId => (
        LinkEnded(linkId, LinkOver.over),
      ),
      // Asked on a connection that ended with no answer, and the link is still open.
      LinkOpen(cancel: Sending()) => (
        link.cancelled(const Failed(Unheard.noAnswer)),
      ),
      _ => null,
    },
    status: ConnectionStatus.live,
    closed: (null,),
    position: (read.position,),
    owed: const Owed(),
    space: (read.space,),
    spaceFull: (read.spaceFull,),
    abilities: {...?read.abilities?.whereType<AbilityKnown>()},
    hadBots: (read.hadBots,),
    spaces: read.spaces ?? const [],
    computerAway: isAway,
    owner: (read.owner,),
    bots: read.bots,
    channels: read.channels,
    removedBots: (removedBots,),
    olderRemoved: older.isNotEmpty
        ? state.olderRemoved
        : read.olderRemovedBots == true,
    removedNotices: read.removedBotNotices ?? const [],
    noticesBefore: (
      read.olderRemovedBotNotices == true
          ? read.removedBotNotices?.firstOrNull?.bot.botId
          : null,
    ),
    recent: [
      for (final (id, _) in sortedBy([
        for (final c in read.channels)
          (c.channelId, milliseconds(c.lastMessage?.sentAt)),
      ], (a, b) => b.$2.compareTo(a.$2)))
        id,
    ],
    histories: const {},
    faded: faded.only((id, _) => readable.contains(id)),
    files: state.files.faded(faded.values.expand((messages) => messages)),
    requests: read.requests,
    details: const {},
    fadedDetails: {
      ...state.fadedDetails,
      ...state.details,
    }.only((id, _) => open.contains(id)),
    ended: _lastEnded([
      ...state.ended,
      for (final request in state.requests)
        if (!open.contains(request.requestId)) _endedNow(state, request, null),
    ]),
    endedPages: {
      for (final MapEntry(key: id, value: page) in state.endedPages.entries)
        if (channels.containsKey(id))
          id: EndedPage(
            requests: page.requests,
            hasOlder: page.hasOlder,
            isStale: true,
          ),
    },
    away: (read.away,),
    answers: state.answers.only((id, _) => open.contains(id)),
    pageRefusals: const {},
    requestRefusals: const {},
    // The bots are as they were after all that was accepted.
    pauses: state.pauses.only((id, _) => bots.containsKey(id)),
    botRemovals: state.botRemovals.only(
      (id, status) => status is! Accepted || !bots.containsKey(id),
    ),
    edit: bots.containsKey(state.edit?.botId) ? null : (null,),
    settings: state.settings.map((id, read) => MapEntry(id, read.wanted)),
    waitingFull: {...state.waitingFull.where(isHeldBack)},
    // A page of tasks or routines that was asked for before this state is dropped as it comes.
    pending: base.pending.only(
      (_, c) =>
          c is! ReadTasks &&
          c is! ReadTask &&
          c is! ReadRoutines &&
          c is! ReadRoutineRuns,
    ),
    tasks: read.abilities?.contains(AbilityKnown.tasks) == true
        ? fadedTasks(state.tasks)
        : const HeldTasks(),
    routines: read.abilities?.contains(AbilityKnown.routines) == true
        ? fadedRoutines(state.routines)
        : const HeldRoutines(),
    channelActs: state.channelActs.map(
      (of, act) => MapEntry(of, _foundOut(state, channels, act)),
    ),
  );
}

List<WatchedEnd> _lastEnded(List<WatchedEnd> ended) =>
    ended.length <= endedHeld ? ended : ended.sublist(ended.length - endedHeld);

/// A removal that was asked for on a connection that ended with no answer: the list of channels says
/// what came of it.
ChannelAct _foundOut(
  ClientState state,
  Map<ChannelId, Channel> channels,
  ChannelAct act,
) {
  final command = act.command;
  if (act.status is! Sending ||
      command is! RemoveChannel ||
      state.pending.containsKey(act.commandId)) {
    return act;
  }
  return channels.containsKey(command.channelId)
      ? act.now(const Failed(Unheard.noAnswer))
      : act.now(const Accepted(), command.channelId);
}

/// What a page says of the bots that were removed: their words and their tasks keep a name and a face.
ClientState _withFaces(ClientState state, List<BotFace>? removedBots) =>
    removedBots == null || removedBots.isEmpty
    ? state
    : state.copyWith(
        faces: {
          ...state.faces,
          for (final face in removedBots) face.botId: face,
        },
      );

ClientState _withPage(ClientState was, MessagesRead read, MessageId? before) {
  final MessagesRead(:channelId, :messages, :hasOlder, :removedBots) = read;
  final state = _withFaces(was, removedBots);
  // The conversation of a removed bot is left to read, and is no channel of the space.
  if (channelById(state, channelId) == null &&
      removedIn(state, channelId) == null) {
    return state;
  }
  final mine = {for (final m in messages) ?m.commandId};
  if (before == null) {
    final shown = shownHistory(state, channelId)?.messages;
    return _settleFaded(
      state.copyWith(
        owed: Owed(
          state: state.owed.state,
          pages: state.owed.pages.minus(channelId),
        ),
        histories: state.histories.plus(
          channelId,
          History(messages, hasOlder: hasOlder),
        ),
        faded: shown == null ? null : state.faded.plus(channelId, shown),
        // The service took an accepted message in before it made this page: the page holds it, or
        // messages newer than it.
        outgoing: [
          for (final o in state.outgoing)
            if (o.channelId != channelId ||
                (o.status is! Accepted && !mine.contains(o.commandId)))
              o,
        ],
        // A request that ended before any message was held goes after the ones just read.
        ended: shown != null
            ? null
            : [
                for (final e in state.ended)
                  e.request.channelId == channelId && e.after == null
                      ? WatchedEnd(
                          request: e.request,
                          resolution: e.resolution,
                          after: messages.lastOrNull?.messageId,
                        )
                      : e,
              ],
      ),
      channelId,
    );
  }
  final history = state.histories[channelId];
  final at = history?.order.placeOf(before);
  if (history == null || at == null) return state; // the page's place is gone
  return _settleFaded(
    state.copyWith(
      histories: state.histories.plus(
        channelId,
        History(
          [...messages, ...history.messages.skip(at)],
          // An empty page moves nothing: asking again would not either.
          hasOlder: hasOlder && messages.isNotEmpty,
        ),
      ),
      outgoing: [
        for (final o in state.outgoing)
          if (!mine.contains(o.commandId)) o,
      ],
    ),
    channelId,
  );
}

/// The newest page replaces what is held. An older one goes in front of the request it was read
/// with, or nowhere when that one is gone.
ClientState _withEndedPage(
  ClientState state,
  EndedRequestsRead read,
  BotRequestId? before,
) {
  final EndedRequestsRead(:channelId, :requests, :hasOlder) = read;
  if (channelById(state, channelId) == null) return state;
  ClientState holding(List<EndedRequest> requests, bool hasOlder) =>
      state.copyWith(
        endedPages: state.endedPages.plus(
          channelId,
          EndedPage(requests: requests, hasOlder: hasOlder, isStale: false),
        ),
      );
  if (before == null) return holding(requests, hasOlder);
  final page = state.endedPages[channelId];
  if (page == null || page.isStale) return state;
  final at = page.requests.indexWhere((e) => e.request.requestId == before);
  if (at < 0) return state;
  final held = page.requests.sublist(at);
  final known = {for (final e in held) e.request.requestId};
  final older = [
    for (final e in requests)
      if (!known.contains(e.request.requestId)) e,
  ];
  // A page that brings nothing moves nothing: asking again would not either.
  return holding([...older, ...held], hasOlder && older.isNotEmpty);
}

/// A request that ended takes its place among those held, by when it was opened. One older than all
/// of them stays out while older ones are still to be read: it comes with their page, and the next
/// read goes back from where the page starts.
EndedPage _withEnded(EndedPage page, EndedRequest ended) {
  final opened = milliseconds(ended.request.openedAt);
  final requests = [
    for (final e in page.requests)
      if (e.request.requestId != ended.request.requestId) e,
  ];
  final at = requests.indexWhere(
    (e) => milliseconds(e.request.openedAt) > opened,
  );
  if (at == 0 && page.hasOlder) return page;
  requests.insert(at < 0 ? requests.length : at, ended);
  final extra = max<int>(
    0,
    requests.length - max(messagesHeld, page.requests.length),
  );
  return EndedPage(
    requests: requests.sublist(extra),
    hasOlder: page.hasOlder || extra > 0,
    isStale: page.isStale,
  );
}

/// Drops the faded messages of a channel once its history reaches past them, or does not meet them.
ClientState _settleFaded(ClientState state, ChannelId channelId) =>
    fadedBefore(state, channelId).isNotEmpty
    ? state
    : state.copyWith(faded: state.faded.minus(channelId));

// Events

ClientState _owingState(ClientState state) => state.owed.state
    ? state
    : state.copyWith(owed: Owed(state: true, pages: state.owed.pages));

ClientState _owingPage(ClientState state, ChannelId channelId) =>
    state.copyWith(
      owed: Owed(
        state: state.owed.state,
        pages: {...state.owed.pages, channelId},
      ),
    );

/// [state] with the event applied. An event that names what the client should hold and does not owes
/// a state read.
ClientState _withEvent(ClientState state, Event event, Timestamp at) {
  switch (event) {
    case MessageCreated(:final message):
      final author = message.author;
      return _withMessage(
        author is BotAuthor ? _withSign(state, author.botId, at) : state,
        message,
      );
    case MessageAppended(
      :final channelId,
      :final messageId,
      :final offset,
      :final text,
    ):
      return _onWriting(state, channelId, messageId, (message) {
        final length = codePoints(message.text);
        final end = offset + codePoints(text);
        if (offset == length && end <= textMax) {
          return message.changed(text: message.text + text);
        }
        return end <= length ? message : null;
      });
    case MessageFilesChanged(:final channelId, :final messageId, :final files):
      return _withFiles(state, channelId, messageId, files);
    case MessageFinished(:final channelId, :final messageId, :final length):
      return _onWriting(
        state,
        channelId,
        messageId,
        (message) => codePoints(message.text) == length
            ? message.changed(state: MessageStateKnown.complete)
            : null,
      );
    case MessageFailed(
      :final channelId,
      :final messageId,
      :final length,
      :final reason,
    ):
      return _onWriting(
        state,
        channelId,
        messageId,
        (message) => codePoints(message.text) == length
            ? message.changed(state: MessageStateKnown.failed, failure: reason)
            : null,
      );
    case ChannelPreviewChanged(:final channelId, :final preview):
      if (channelById(state, channelId) == null) return _owingState(state);
      final next = _onChannel(state, channelId, lastMessage: preview);
      return state.recent.firstOrNull == channelId
          ? next
          : next.copyWith(
              recent: [
                channelId,
                for (final id in state.recent)
                  if (id != channelId) id,
              ],
            );
    case UnreadChanged(:final channelId, :final unread, :final readUpTo):
      if (channelById(state, channelId) == null) return _owingState(state);
      return _onChannel(state, channelId, read: (unread, readUpTo));
    case BotChanged(:final bot):
      final read = state.settings[bot.botId];
      final waits = holdsMessages(bot) || state.computerAway;
      return state.copyWith(
        hadBots: (state.hadBots == null ? null : true,),
        // No event says how it works.
        settings: read == null
            ? null
            : state.settings.plus(bot.botId, read.aged),
        waitingFull: waits || state.waitingFull.isEmpty
            ? null
            : {
                for (final id in state.waitingFull)
                  if (channelById(state, id)?.botIds.contains(bot.botId) !=
                      true)
                    id,
              },
        bots: _withBot(state.bots, bot),
      );
    case BotActivityChanged(:final botId, :final activity):
      final bot = botById(state, botId);
      if (bot == null) return _owingState(state);
      final isSign =
          activity != BotActivityKnown.idle &&
          activity != BotActivityKnown.paused;
      return (isSign ? _withSign(state, botId, at) : state).copyWith(
        bots: _withBot(state.bots, _doing(bot, activity)),
      );
    case BotRequestOpened(:final request):
      final isKnown =
          botById(state, request.botId) != null &&
          channelById(state, request.channelId) != null;
      final next = isKnown ? state : _owingState(state);
      return state.requests.any((r) => r.requestId == request.requestId)
          ? next
          : next.copyWith(requests: [...state.requests, request]);
    case BotRequestResolved(:final requestId, :final resolution):
      final request = state.requests.find((r) => r.requestId == requestId);
      if (request == null) return _owingState(state);
      final page = state.endedPages[request.channelId];
      return state.copyWith(
        endedPages: page == null
            ? null
            : state.endedPages.plus(
                request.channelId,
                _withEnded(
                  page,
                  EndedRequest(request: request, resolution: resolution),
                ),
              ),
        requests: [
          for (final r in state.requests)
            if (r.requestId != requestId) r,
        ],
        details: state.details.minus(requestId),
        fadedDetails: state.fadedDetails.minus(requestId),
        requestRefusals: state.requestRefusals.minus(requestId),
        answers: state.answers.minus(requestId),
        ended: _lastEnded([
          ...state.ended,
          _endedNow(state, request, resolution),
        ]),
      );
    case AwayDismissed(:final since):
      final away = state.away;
      return away == null || away.since != since
          ? state
          : state.copyWith(
              away: (
                AwayNotice(
                  since: away.since,
                  counts: away.counts,
                  dismissed: true,
                ),
              ),
            );
    case SpaceFullChanged(:final full):
      return state.spaceFull == full
          ? state
          : state.copyWith(spaceFull: (full,));
    case DevicesChanged(:final devices):
      return _withDevices(state, devices, read: false);
    case DeviceLinkEnded(:final linkId, :final ending):
      final (isOurs, isAsked, known) = switch (state.link) {
        LinkOpen(linkId: final own, :final cancel, :final known) => (
          own == linkId,
          cancel is Sending,
          known,
        ),
        LinkEnded(linkId: final own, ending: final ended) => (
          own == linkId,
          ended == LinkOver.cancelledHere,
          null,
        ),
        _ => (false, false, null),
      };
      if (!isOurs) return state;
      final how = switch (ending) {
        UsedLink(:final clientId) => LinkUsed(
          clientId,
          again: known?.contains(clientId) == true,
        ),
        DeviceLinkEndingCancelled() =>
          isAsked ? LinkOver.cancelledHere : LinkOver.cancelled,
        DeviceLinkEndingExpired() => LinkOver.expired,
        DeviceLinkEndingReplaced() => LinkOver.replaced,
        DeviceLinkEndingUnknown() => LinkOver.over,
      };
      return state.copyWith(link: (LinkEnded(linkId, how, at: at),));
    case ChannelChanged(:final channel):
      final id = channel.channelId;
      if (channelById(state, id) != null) {
        return state.copyWith(
          channels: [
            for (final c in state.channels) c.channelId == id ? channel : c,
          ],
        );
      }
      // At its place in `recent` by what a state read gives: one with no message yet is the last.
      return state.copyWith(
        channels: [...state.channels, channel],
        recent: channel.lastMessage == null
            ? [...state.recent, id]
            : [id, ...state.recent],
      );
    case ChannelRemoved(:final channelId):
      return _withoutChannel(state, channelId).copyWith(
        histories: state.histories.minus(channelId),
        faded: state.faded.minus(channelId),
        endedPages: state.endedPages.minus(channelId),
        pageRefusals: state.pageRefusals.minus(channelId),
        tasks: withoutTasksOf(state.tasks, channelId),
        outgoing: [
          for (final o in state.outgoing)
            if (o.channelId != channelId) o,
        ],
      );
    case BotRemoved(:final bot):
      return _withBotRemoved(state, bot);
    case SpacesChanged(:final spaces):
      return state.copyWith(spaces: spaces);
    case ComputerChanged(:final computer):
      final isAway = computer == ComputerStateKnown.unreachable;
      return state.copyWith(
        computerAway: isAway,
        waitingFull: isAway ? null : const {},
      );
    case TaskChanged(:final task):
      return hasTasks(state)
          ? state.copyWith(tasks: withTask(state.tasks, task))
          : state;
    case RoutineChanged(:final routine):
      return hasRoutines(state)
          ? state.copyWith(routines: withRoutine(state.routines, routine))
          : state;
    case RoutineRemoved(:final routineId):
      return state.copyWith(
        routines: withoutRoutine(state.routines, routineId),
      );
    case RoutineRunChanged(:final run):
      return state.copyWith(routines: withRun(state.routines, run));
    // An update, which `_receivedFrame` takes. Version 1 kinds, which a service from version 2 on
    // does not send, and kinds this build does not know.
    case UpdateChanged() ||
        MessageAdded() ||
        MessageDelta() ||
        TaskStateChanged() ||
        AuthorizationPending() ||
        EventUnknown():
      return state;
  }
}

ClientState _withSign(ClientState state, BotId botId, Timestamp at) =>
    state.copyWith(signs: state.signs.plus(botId, milliseconds(at)));

List<Bot> _withBot(List<Bot> bots, Bot bot) {
  final at = bots.indexWhere((b) => b.botId == bot.botId);
  return at < 0 ? [...bots, bot] : ([...bots]..[at] = bot);
}

Bot _doing(Bot bot, BotActivity activity) => Bot(
  botId: bot.botId,
  name: bot.name,
  role: bot.role,
  job: bot.job,
  look: bot.look,
  pinned: bot.pinned,
  activity: activity,
  spaceId: bot.spaceId,
  paused: bot.paused,
  madeInFile: bot.madeInFile,
  trouble: bot.trouble,
  folderNotice: bot.folderNotice,
);

ClientState _onChannel(
  ClientState state,
  ChannelId channelId, {
  MessagePreview? lastMessage,
  (int unread, MessageId? upTo)? read,
}) => state.copyWith(
  channels: [
    for (final c in state.channels)
      c.channelId != channelId
          ? c
          : Channel(
              channelId: c.channelId,
              name: c.name,
              botIds: c.botIds,
              unread: read == null ? c.unread : read.$1,
              readUpTo: read == null ? c.readUpTo : read.$2,
              lastMessage: lastMessage ?? c.lastMessage,
              spaceId: c.spaceId,
            ),
  ],
);

ClientState _withoutChannel(ClientState state, ChannelId channelId) =>
    state.copyWith(
      channels: [
        for (final c in state.channels)
          if (c.channelId != channelId) c,
      ],
      recent: [
        for (final id in state.recent)
          if (id != channelId) id,
      ],
    );

/// The bot left the space, or a notice of one that had left was dismissed. One that this client does
/// not hold was removed before those it does, and comes with their page.
ClientState _withBotRemoved(ClientState state, RemovedBot bot) {
  final botId = bot.botId;
  final removed = state.removedBots ?? const <RemovedBot>[];
  final isHeld = removed.any((b) => b.botId == botId);
  final leaves = !isHeld && botById(state, botId) != null;
  final notice = bot.folderNotice;
  return _withoutChannel(
    state.copyWith(
      removedBots: isHeld
          ? ([for (final b in removed) b.botId == botId ? bot : b],)
          : leaves
          ? ([...removed, bot],)
          : null,
      removedNotices: [
        for (final n in state.removedNotices)
          if (n.bot.botId != botId)
            n
          else if (notice != null)
            RemovedBotNotice(bot: n.bot, notice: notice),
      ],
      bots: [
        for (final b in state.bots)
          if (b.botId != botId) b,
      ],
      edit: state.edit?.botId == botId ? (null,) : null,
      settings: state.settings.minus(botId),
      pauses: state.pauses.minus(botId),
    ),
    bot.channelId,
  );
}

ClientState _withMessage(ClientState state, Message message) {
  final Message(:channelId, :messageId, :author, :commandId) = message;
  if (channelById(state, channelId) == null) return _owingState(state);
  var next = state;
  if (author is BotAuthor && botById(state, author.botId) == null) {
    next = _owingState(next);
  }
  if (commandId != null &&
      state.outgoing.any((o) => o.commandId == commandId)) {
    next = next.copyWith(
      outgoing: [
        for (final o in state.outgoing)
          if (o.commandId != commandId) o,
      ],
    );
  }
  final history = state.histories[channelId];
  if (history == null) return next;
  final isNew = history.order.placeOf(messageId) == null;
  final messages = [
    ...isNew
        ? history.messages
        : history.messages.where((m) => m.messageId != messageId),
    message,
  ];
  final extra = max<int>(
    0,
    messages.length - max(messagesHeld, history.messages.length),
  );
  return next.copyWith(
    histories: state.histories.plus(
      channelId,
      History(
        extra == 0 ? messages : messages.sublist(extra),
        hasOlder: history.hasOlder || extra > 0,
      ),
    ),
  );
}

/// Changes a message being written. [change] gives null when a piece before this event never arrived,
/// so its page is owed.
ClientState _onWriting(
  ClientState state,
  ChannelId channelId,
  MessageId messageId,
  Message? Function(Message message) change,
) {
  if (channelById(state, channelId) == null) return _owingState(state);
  final history = state.histories[channelId];
  final message = history?[messageId];
  // Not held: an older message, or a page not read yet. Not being written: a second end.
  if (history == null || message?.state != MessageStateKnown.writing) {
    return state;
  }
  final changed = change(message!);
  if (changed == null) return _owingPage(state, channelId);
  if (identical(changed, message)) return state;
  return state.copyWith(
    histories: state.histories.plus(channelId, history.withChanged(changed)),
  );
}

/// All files of a message, in place of those held. Of one that is not held nothing is kept: its page says that it has
/// some, and they are read then.
ClientState _withFiles(
  ClientState state,
  ChannelId channelId,
  MessageId messageId,
  List<MessageFile> files,
) {
  final history = state.histories[channelId];
  final message = history?[messageId];
  if (history == null || message == null) return state;
  return state.copyWith(
    files: state.files.withFiles(messageId, files),
    histories: message.fileCount == files.length
        ? null
        : state.histories.plus(
            channelId,
            history.withChanged(message.changed(fileCount: files.length)),
          ),
  );
}

WatchedEnd _endedNow(
  ClientState state,
  RequestSummary request,
  Resolution? resolution,
) => WatchedEnd(
  request: request,
  resolution: resolution,
  after: shownHistory(state, request.channelId)?.messages.lastOrNull?.messageId,
);

ClientState _fadeDetail(ClientState state, BotRequestId requestId) {
  final detail = state.details[requestId];
  return detail == null
      ? state
      : state.copyWith(
          details: state.details.minus(requestId),
          fadedDetails: state.fadedDetails.plus(requestId, detail),
        );
}
