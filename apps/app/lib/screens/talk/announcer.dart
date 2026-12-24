import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/marks.dart';
import '../../text/names.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';

/// What is new is read out after this long with nothing newer, so a burst is read once, at its end.
const announceQuiet = Duration(milliseconds: 1000);

/// The most of one message read out, in UTF-16 units. All of it is in the log.
const _announceMax = 500;

/// What a screen reader hears of a conversation. The newest request is read out at once. The newest message that is not
/// the owner's is read out when whole and after [announceQuiet] with nothing newer. Each once, and nothing of what was
/// there when the history first arrived.
final class Announcer extends ValueNotifier<String?> {
  Announcer() : super(null);

  bool _began = false;
  MessageId? _message;
  Set<BotRequestId> _requests = const {};
  Timer? _wait;
  Object? _waited;

  /// What the conversation has now. [isRead]: its history arrived.
  void look(ClientState state, {required bool isRead, Message? last, required List<RequestSummary> requests}) {
    final open = {for (final request in requests) request.requestId};
    if (!_began) {
      if (!isRead) return;
      _began = true;
      _message = last?.messageId;
      _requests = open;
      return;
    }
    final asked = requests.where((request) => !_requests.contains(request.requestId)).lastOrNull;
    if (asked != null) {
      _wait?.cancel();
      _waited = null;
      _requests = open;
      value = _asked(state, asked);
    }
    if (last == null || last.messageId == _message || last.state == MessageStateKnown.writing) return _stop();
    final words = _spoken(state, last);
    if (words == null) return _stop();
    if (_waited == words) return;
    _stop();
    _waited = words;
    _wait = Timer(announceQuiet, () {
      _waited = null;
      _message = last.messageId;
      value = words;
    });
  }

  void _stop() {
    _wait?.cancel();
    _waited = null;
  }

  /// Null for the owner's own words.
  static String? _spoken(ClientState state, Message message) {
    final author = switch (message.author) {
      PersonAuthor(:final personId) => personId == state.owner ? null : t.conversation.otherPerson,
      BotAuthor(:final botId) => switch (writerIn(state, botId)) {
        null => t.conversation.unknownBot,
        final bot => spokenName(bot),
      },
      _ => t.conversation.unknownAuthor,
    };
    if (author == null) return null;
    final words = message.author is BotAuthor ? spokenWords(message.text) : message.text;
    final said = t.conversation.said(author, words.length > _announceMax ? '${_start(words)}…' : words);
    return message.state == MessageStateKnown.failed ? '$said ${failedText(message)}' : said;
  }

  /// No letter of it is cut in two.
  static String _start(String words) {
    final last = words.codeUnitAt(_announceMax - 1);
    return words.substring(0, last >= 0xD800 && last < 0xDC00 ? _announceMax - 1 : _announceMax);
  }

  static String _asked(ClientState state, RequestSummary request) {
    final bot = botById(state, request.botId);
    final name = bot == null ? t.conversation.unknownBot : spokenName(bot);
    final says = t.conversation.said(t.request.says(bot?.name ?? name), inFull(request.summary.value));
    return '${t.request.from} $name. $says';
  }

  @override
  void dispose() {
    _wait?.cancel();
    super.dispose();
  }
}
