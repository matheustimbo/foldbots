import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

/// Where the text in a conversation's field goes.
sealed class Destination {
  const Destination();
}

/// To everyone in the conversation, as a message.
final class ToTalk extends Destination {
  const ToTalk();
}

/// To one request, as its answer. It holds the request as it was when the owner's text was pointed at it: what it asked
/// is still said once it is gone.
final class AnswerTo extends Destination {
  const AnswerTo(this.requestId, {required this.question, required this.bot});
  final BotRequestId requestId;

  /// The question, and the bot that asks it, ready to show.
  final String question;
  final String bot;

  @override
  bool operator ==(Object other) =>
      other is AnswerTo && other.requestId == requestId && other.question == question && other.bot == bot;
  @override
  int get hashCode => Object.hash(requestId, question, bot);
}

/// A picture that the owner chose for a message, and what names it once the service has it: a second try sends only
/// those that did not go.
final class Photo {
  Photo(this.bytes);
  final Uint8List bytes;
  AttachmentRef? _sent;
  DateTime? _at;

  /// The service keeps one for an hour at least. One that waited half of it is sent again.
  AttachmentRef? get sent =>
      _at != null && DateTime.now().difference(_at!) < const Duration(minutes: 30) ? _sent : null;
  set sent(AttachmentRef? sent) {
    _sent = sent;
    _at = DateTime.now();
  }
}

/// What a conversation's field keeps. [to] is null while nothing was written or chosen.
typedef Draft = ({String text, Destination? to});

/// The text in a conversation's field, and where it goes. That is settled when the owner goes to the field, or by them,
/// and nothing that arrives or leaves changes it.
final class TalkDraft extends ChangeNotifier {
  TalkDraft(this._kept, this._channelId, {required this.offered, required this.answered})
    : _draft = _kept[_channelId] ?? (text: '', to: null);

  /// What was not sent yet waits here for the owner to come back to the conversation.
  final Map<ChannelId, Draft> _kept;
  final ChannelId _channelId;

  /// Where a text that starts now goes, when nothing else was chosen.
  final Destination Function() offered;

  /// Whether the owner answered a request some other way: with nothing written, it holds the field no more.
  final bool Function(BotRequestId requestId) answered;

  Draft _draft;

  /// Where it went when the owner came to the empty field: they saw that, and what they write goes there.
  Destination? _seen;

  String get text => _draft.text;

  /// The one place that says where the text goes: what the screen shows is what a new text is kept with.
  Destination get to => switch (_draft.to ?? _seen ?? offered()) {
    AnswerTo(:final requestId) when text.isEmpty && answered(requestId) => const ToTalk(),
    final to => to,
  };

  /// The owner chose it, wrote something, or is in the field.
  bool get isSettled => _draft.to != null || _seen != null;

  void enter() {
    _seen = to;
    notifyListeners();
  }

  /// With nothing written, it goes again where it is offered.
  void leave() {
    _seen = null;
    notifyListeners();
  }

  void write(String text) {
    final to = this.to;
    _set((text: text, to: to), keep: text.isNotEmpty || to is AnswerTo);
  }

  void point(Destination to) => _set((text: text, to: to), keep: true);

  /// It went. What the owner writes next is a message: an answer is one text.
  void sent() => _set((text: '', to: const ToTalk()), keep: false);

  void _set(Draft draft, {required bool keep}) {
    _draft = draft;
    if (keep) {
      _kept[_channelId] = draft;
    } else {
      _kept.remove(_channelId);
    }
    notifyListeners();
  }
}
