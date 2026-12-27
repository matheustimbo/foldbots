import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../store/select.dart';

/// What the faces of the bots react to: `reactions.ts`. One bot may show several faces at once, in its row, at the top
/// of its conversation and in the panel; each plays what is meant for its bot.
///
/// ```dart
/// BotReactions.of(context).hold(botId, FoldieModifier.typing, on: true);
/// ```
final class BotReactions {
  final _faces = <BotId, Set<BotFaceListener>>{};
  final _held = <BotId, Set<FoldieModifier>>{};

  static BotReactions of(BuildContext context) => context.getInheritedWidgetOfExactType<_Scope>()?.reactions ?? _none;

  /// Outside the space nobody plays anything.
  static final _none = BotReactions();

  /// Plays a reaction once, on every face of the bot.
  void play(BotId botId, FoldieReaction reaction) {
    for (final face in [...?_faces[botId]]) {
      face.react(reaction);
    }
  }

  /// Holds or drops a condition, such as the owner typing to the bot, on every face of the bot.
  void hold(BotId botId, FoldieModifier modifier, {required bool on}) {
    final was = held(botId);
    if (was.contains(modifier) == on) return;
    final now = on ? {...was, modifier} : was.difference({modifier});
    now.isEmpty ? _held.remove(botId) : _held[botId] = now;
    for (final face in [...?_faces[botId]]) {
      face.changed();
    }
  }

  /// What is held for the bot. The same set until it changes.
  Set<FoldieModifier> held(BotId botId) => _held[botId] ?? const {};

  void listen(BotId botId, BotFaceListener face) => (_faces[botId] ??= {}).add(face);
  void leave(BotId botId, BotFaceListener face) {
    final faces = _faces[botId];
    if (faces == null) return;
    faces.remove(face);
    if (faces.isEmpty) _faces.remove(botId);
  }
}

abstract interface class BotFaceListener {
  void react(FoldieReaction reaction);

  /// The conditions held for the bot changed.
  void changed();
}

/// Gives the reactions to what is under it, and plays on the faces what each new state of the client brings.
class PlaysReactions extends StatefulWidget {
  const PlaysReactions({required this.child, super.key});
  final Widget child;

  @override
  State<PlaysReactions> createState() => _PlaysReactionsState();
}

class _PlaysReactionsState extends State<PlaysReactions> {
  final _reactions = BotReactions();
  late final _client = ClientScope.of(context).client;
  late ClientState _before;
  late final Cancel _stop;

  @override
  void initState() {
    super.initState();
    _before = _client.state;
    _stop = _client.listen(_changed);
  }

  @override
  void dispose() {
    _stop();
    super.dispose();
  }

  void _changed() {
    final now = _client.state;
    for (final (:botId, :reaction) in reactionsBetween(_before, now)) {
      _reactions.play(botId, reaction);
    }
    _before = now;
  }

  @override
  Widget build(BuildContext context) => _Scope(reactions: _reactions, child: widget.child);
}

class _Scope extends InheritedWidget {
  const _Scope({required this.reactions, required super.child});
  final BotReactions reactions;

  @override
  bool updateShouldNotify(_Scope old) => old.reactions != reactions;
}

/// What the faces react to between two states: a new message of a bot as the newest of its conversation (`hasNews`),
/// the service taking the owner's message to the bot (`received`, or `thanked` when it thanks), and a request of the
/// bot that ended with the owner's answer, given here, on another device or on the computer (`approved`, `declined`).
/// A bot reacts once to each, however many come together. The first state brings nothing new.
Set<({BotId botId, FoldieReaction reaction})> reactionsBetween(ClientState before, ClientState after) {
  if (before.space == null) return const {};
  final out = <({BotId botId, FoldieReaction reaction})>{};

  if (!identical(before.channels, after.channels)) {
    final was = {for (final channel in before.channels) channel.channelId: channel};
    for (final Channel(:channelId, :lastMessage) in after.channels) {
      final there = was[channelId];
      if (lastMessage?.author case BotAuthor(:final botId)
          when there != null && there.lastMessage?.messageId != lastMessage!.messageId) {
        out.add((botId: botId, reaction: FoldieReaction.hasNews));
      }
    }
  }

  // A message leaves "sending" for "accepted", or for the service's own copy of it. Refused, it stays as failed.
  if (!identical(before.outgoing, after.outgoing)) {
    for (final sent in before.outgoing) {
      if (sent.status is! Sending) continue;
      final now = after.outgoing.where((each) => each.commandId == sent.commandId).firstOrNull;
      if (now != null && now.status is! Accepted) continue;
      final reaction = isThanks(sent.text) ? FoldieReaction.thanked : FoldieReaction.received;
      for (final botId in sent.to ?? channelById(after, sent.channelId)?.botIds ?? const <BotId>[]) {
        out.add((botId: botId, reaction: reaction));
      }
    }
  }

  if (!identical(before.ended, after.ended)) {
    for (final ended in after.ended) {
      final requestId = ended.request.requestId;
      if (before.ended.any((e) => e.request.requestId == requestId && identical(e.resolution, ended.resolution))) {
        continue;
      }
      final reaction = switch (ended.resolution) {
        ClientAnswer(:final answer) || EngineAnswer(:final answer) => _toAnswer(answer),
        _ => null,
      };
      if (reaction != null) out.add((botId: ended.request.botId, reaction: reaction));
    }
  }
  return out;
}

/// Null: an answer this build does not know, and neither is claimed.
FoldieReaction? _toAnswer(RequestAnswer answer) => switch (answer) {
  RequestAnswerKnown.approveOnce ||
  RequestAnswerKnown.approveForSession ||
  RequestAnswerKnown.reply => FoldieReaction.approved,
  RequestAnswerKnown.deny ||
  RequestAnswerKnown.denyWithNote ||
  RequestAnswerKnown.cancelTask ||
  RequestAnswerKnown.dismiss => FoldieReaction.declined,
  RequestAnswerUnknown() => null,
};
