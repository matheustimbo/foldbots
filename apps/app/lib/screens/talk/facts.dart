import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';
import '../routines/routine_facts.dart' show calledRoutine;
import 'draft.dart';
import 'filled.dart';

// What a conversation reads in the state, and nothing it draws.

/// The request as last read: also while it is read again.
BotRequest? readOf(ClientState state, BotRequestId id) => (state.details[id] ?? state.fadedDetails[id])?.request;

List<RequestSummary> requestsIn(ClientState state, ChannelId channelId) => [
  for (final request in state.requests)
    if (request.channelId == channelId) request,
];

/// The service said that the request ended, so no other answer will do.
bool _isOver(Reason reason) =>
    reason == const Rejected(CommandRejectionKnown.requestEnded) ||
    reason == const Rejected(CommandRejectionKnown.notFound);

/// The owner can answer: they did not, or the service did not take it.
bool takesAnswer(Answer? answer) => switch (answer?.status) {
  null => true,
  Failed(:final reason) => !_isOver(reason),
  _ => false,
};

bool isOpenIn(ClientState state, BotRequestId requestId) => takesAnswer(state.answers[requestId]);

AnswerTo answerTo(Bot bot, Question question, BotRequestId requestId) =>
    AnswerTo(requestId, question: inFull(question.prompt), bot: isolate(calledBy(bot)));

/// The request as a place for the owner's words, when it takes them.
AnswerTo? offeredAnswer(ClientState state, RequestSummary? request) {
  if (request == null || !isOpenIn(state, request.requestId)) return null;
  final question = onlyQuestion(readOf(state, request.requestId));
  final bot = botById(state, request.botId);
  return question?.ownWords == true && bot != null ? answerTo(bot, question!, request.requestId) : null;
}

typedef EndedLines = Map<MessageId?, List<EndedLine>>;

EndedLine? _lineOf(EndedLines ended, BotRequestId requestId) {
  for (final lines in ended.values) {
    for (final line in lines) {
      if (line.request.requestId == requestId) return line;
    }
  }
  return null;
}

bool isMine(Resolution? resolution, ClientId? me) =>
    resolution is ClientAnswer && me != null && resolution.clientId == me;

/// The owner answered it on this device.
bool answeredHere(ClientState state, EndedLines ended, BotRequestId requestId) =>
    isMine(_lineOf(ended, requestId)?.resolution, state.clientId) ||
    state.requests.any((request) => request.requestId == requestId) && !isOpenIn(state, requestId);

/// Why a text cannot answer what it was written for, or null when it can.
String? whyGone(ClientState state, EndedLines ended, ChannelId channelId, AnswerTo to) {
  final waits = requestsIn(state, channelId).where((request) => request.requestId == to.requestId).firstOrNull;
  if (waits != null && isOpenIn(state, to.requestId)) {
    final changed = readOf(state, to.requestId) != null && offeredAnswer(state, waits)?.question != to.question;
    return changed ? t.conversation.questionChanged : null;
  }
  final line = _lineOf(ended, to.requestId);
  if (line != null) return endedText(line.resolution, state.clientId).head;
  return answeredHere(state, ended, to.requestId) ? t.ended.here : t.conversation.noLongerWaits;
}

typedef HeldBack = ({bool isFull, bool isPaused, String says});

/// Why what the owner writes waits, when they can do something about it, or no more of it can.
HeldBack? heldBack(ClientState state, Bot? bot, ChannelId channelId) {
  if (bot == null || removedIn(state, channelId) != null) return null;
  final paused = bot.paused == true && mayPause(state);
  final lost = isWithoutFolder(bot);
  final full = state.waitingFull.contains(channelId) && (paused || state.computerAway || lost);
  if (!paused && !full) return null;
  final held = t.held;
  final says = !full
      ? held.paused
      : state.computerAway
      ? (paused ? held.fullPausedAndAway : held.fullAndAway)
      : (lost ? held.fullNoFolder : held.full);
  return (isFull: full, isPaused: paused, says: says);
}

/// The bot whose conversation it is.
Bot? botOf(ClientState state, ChannelId channelId) => switch (talkIn(state, channelId)) {
  null => null,
  final channel => directBot(state, channel),
};

/// The first bot of all: the owner has still to see how it goes.
bool isFirstBot(ClientState state, Bot? bot) =>
    bot != null &&
    canMakeBots(state) &&
    state.bots.length == 1 &&
    state.bots.single.botId == bot.botId &&
    (state.removedBots ?? const []).isEmpty;

/// The owner asked for one thing, and its answer is still on its way.
bool isFirstRequest(ClientState state, History history, List<OutgoingText> outgoing) {
  // A conversation with more than a few messages is past its first, and is not read whole at each event.
  if (history.messages.length > 20) return false;
  final asked = history.messages.where((message) => message.author is PersonAuthor).length;
  return asked + outgoing.where((text) => text.status is! Failed).length == 1 &&
      history.messages.every(
        (message) => message.state == MessageStateKnown.writing || message.author is PersonAuthor,
      ) &&
      state.bots.every((bot) => bot.activity != BotActivityKnown.error && bot.activity != BotActivityKnown.paused);
}

/// Who wrote a message, as the owner may trust it. Two that are equal draw the same.
sealed class Writer {
  const Writer();
}

final class OwnerWrote extends Writer {
  const OwnerWrote();
}

final class BotWrote extends Writer {
  const BotWrote(this.bot);
  final Bot bot;

  /// Its activity is of its face, which only a channel shows here.
  bool drawsAs(BotWrote other, {required bool withFace}) =>
      identical(bot, other.bot) ||
      bot.botId == other.bot.botId &&
          bot.name == other.bot.name &&
          bot.job == other.bot.job &&
          bot.look == other.bot.look &&
          (!withFace || bot.activity == other.bot.activity);
}

final class OtherWrote extends Writer {
  const OtherWrote(this.label);
  final String label;
}

/// A routine of the owner's wrote it, at the time they chose. The name is as it was then.
final class RoutineWrote extends Writer {
  const RoutineWrote(this.mark, {required this.name, required this.opens, required this.bot});
  final RoutineMark? mark;

  /// Isolated.
  final String name;

  /// Null: it is not there any more, or not known here.
  final RoutineId? opens;

  /// The name of the bot it ran, for why it was late.
  final String? bot;

  @override
  bool operator ==(Object other) =>
      other is RoutineWrote &&
      identical(other.mark, mark) &&
      other.name == name &&
      other.opens == opens &&
      other.bot == bot;
  @override
  int get hashCode => Object.hash(mark, name, opens, bot);
}

Writer writerOf(ClientState state, Message message) => switch (message.author) {
  PersonAuthor(:final personId) =>
    personId == state.owner ? const OwnerWrote() : OtherWrote(t.conversation.otherPerson),
  BotAuthor(:final botId) => switch (writerIn(state, botId)) {
    null => OtherWrote(t.conversation.unknownBot),
    final bot => BotWrote(bot),
  },
  RoutineAuthor(:final routineId) => _routineWriter(state, message, routineId),
  _ => OtherWrote(t.conversation.unknownAuthor),
};

Writer _routineWriter(ClientState state, Message message, RoutineId id) {
  final routine = state.routines[id];
  // A channel has more than one, and the routine may be of another now.
  final only = channelById(state, message.channelId)?.botIds;
  final bot = only?.length == 1 ? botById(state, only!.single)?.name : null;
  return RoutineWrote(
    message.routine,
    name: calledRoutine(message.routine?.name ?? routine?.plan.name ?? ''),
    opens: hasRoutines(state) && routine != null ? id : null,
    bot: bot == null ? null : isolate(bot),
  );
}

bool sameWriter(Writer a, Writer b, {required bool withFace}) => switch ((a, b)) {
  (OwnerWrote(), OwnerWrote()) => true,
  (final BotWrote a, final BotWrote b) => a.drawsAs(b, withFace: withFace),
  (OtherWrote(label: final a), OtherWrote(label: final b)) => a == b,
  (final RoutineWrote a, final RoutineWrote b) => a == b,
  _ => false,
};
