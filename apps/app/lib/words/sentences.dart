import 'package:foldbots_client/foldbots_client.dart';

import '../text/names.dart';
import 'words.dart';

/// The app's words for what the contract leaves open: a value this build does not know has its own sentence, and never
/// borrows another's.

String activityText(BotActivity activity) => activity is BotActivityKnown ? t.activity(activity) : t.unknownActivity;

/// What a bot does now, at the top of its own page.
String situationText(Bot bot) => isWithoutFolder(bot) ? t.noFolder.situation : activityText(bot.activity);

String refusalText(CommandRejection refusal) =>
    refusal is CommandRejectionKnown ? t.refusal(refusal) : t.unknownRefusal;

/// Why something the owner asked for did not happen.
String whyNot(Reason reason) => switch (reason) {
  Rejected(:final rejection) => refusalText(rejection),
  Unheard.undecodable => t.refusalUndecodable,
  Unheard.unknownReply => t.refusalUnknownReply,
  // Of an answer that was lost a page may know more to say.
  Unheard.noAnswer || Unheard.neverKnown => t.devices.noAnswer,
};

/// Why a message was not sent.
String notSentText(Reason reason) => t.conversation.notSent(
  reason == const Rejected(CommandRejectionKnown.spaceFull) ? t.conversation.noRoom : whyNot(reason),
);

/// Why the service keeps closing the connection, when the owner can do something about it.
String? closedText(CloseReason? reason) =>
    reason == CloseReasonKnown.tooManyConnections ? t.app.tooManyConnections : null;

/// What a message that stopped before its end says under it.
String failedText(Message message) => switch (message.failure) {
  final FailureReasonKnown why => '${t.conversation.failed} ${t.conversation.failedWhy(why)}',
  _ => t.conversation.failed,
};

/// A request's question, when only its summary is known. The app words an approval; a bot words what it wants to know.
/// A service older than version 3 says no kind: its own heading is in English, so the general words stand for it, as for
/// a kind this build does not know.
String questionOf(RequestSummary request) => switch (request.kind) {
  RequestKindKnown.questions => inFull(request.summary.value),
  final RequestKindKnown kind => t.request.heading(kind),
  _ => t.request.unknownHeading,
};

/// "4 mensagens, 1 falha": each kind this build knows, then the others together.
String awayText(AwayNotice away) {
  final parts = <String>[];
  var others = 0;
  for (final AwayCount(:kind, :count) in away.counts) {
    if (kind is AwayKindKnown) {
      parts.add(t.away.counts(kind, count));
    } else {
      others += count;
    }
  }
  if (others > 0) parts.add(t.away.others(others));
  return parts.join(', ');
}

/// What the owner answered, in their words when they wrote any. Null when there is nothing to show of it.
String? replyText(RequestReply reply) => switch (reply) {
  Replies(:final replies) => switch ([
    for (final QuestionReply(:chosen, :ownWords) in replies) [...chosen.map(inFull), ?ownWords].join(', '),
  ].where((said) => said.isNotEmpty).join('\n')) {
    '' => null,
    final said => said,
  },
  DenialNote(:final note) => '${t.ended.answer(RequestAnswerKnown.deny)}\n$note',
  OnceApproval() => t.ended.answer(RequestAnswerKnown.approveOnce),
  SessionApproval() => t.ended.answer(RequestAnswerKnown.approveForSession),
  RequestReplyDeny() => t.ended.answer(RequestAnswerKnown.deny),
  RequestReplyCancelTask() => t.ended.answer(RequestAnswerKnown.cancelTask),
  RequestReplyDismiss() => t.ended.answer(RequestAnswerKnown.dismiss),
  RequestReplyUnknown() => null,
};

/// How a request ended: the head of its letter, and the answer, when the owner gave one. A null [resolution]: it ended
/// while this device had no connection. [me]: this device.
({String head, bool answered, String? words}) endedText(Resolution? resolution, ClientId? me) {
  ({String head, bool answered, String? words}) by(String head, RequestAnswer answer) =>
      (head: head, answered: true, words: answer is RequestAnswerKnown ? t.ended.answer(answer) : null);
  ({String head, bool answered, String? words}) unanswered(String head) => (head: head, answered: false, words: null);
  return switch (resolution) {
    null => unanswered(t.ended.missed),
    ClientAnswer(:final clientId, :final answer) => by(clientId == me ? t.ended.here : t.ended.elsewhere, answer),
    EngineAnswer(:final answer) => by(t.ended.outside, answer),
    ResolutionExpired() => unanswered(t.ended.expired),
    ResolutionWithdrawn() => unanswered(t.ended.withdrawn),
    ResolutionTaskCancelled() => unanswered(t.ended.taskCancelled),
    ResolutionUnknown() => unanswered(t.ended.unknown),
  };
}
