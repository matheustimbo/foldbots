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
