// Replays every recorded sequence with the generated Dart and compares the state a client
// holds at the end with the one the sequence expects. The client rules of the stream are on
// EventEnvelope in crates/client-contract/src/event.rs. Mirrors check/replay.ts.
//
//   dart run tool/replay.dart <sequences-dir>

import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

void main(List<String> args) {
  if (args.length != 1) {
    stderr.writeln('usage: dart run tool/replay.dart <sequences-dir>');
    exit(2);
  }
  final files =
      Directory(args.single)
          .listSync()
          .whereType<File>()
          .where((f) => f.path.endsWith('.json'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));
  if (files.isEmpty) {
    stderr.writeln('FAIL dart: no sequence in ${args.single}');
    exit(1);
  }
  var failed = 0;
  for (final file in files) {
    final name = file.uri.pathSegments.last;
    final sequence =
        jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
    final got = _canon(replay(sequence['steps'] as List<Object?>));
    final want = _canon(sequence['expected']);
    if (got == want) {
      print('   ok: dart replays $name');
    } else {
      failed++;
      stderr.writeln('FAIL dart $name\n  expected: $want\n  got:      $got');
    }
  }
  if (failed > 0) exit(1);
}

/// JSON with every object's keys in order, so two values compare as text.
String _canon(Object? value) => jsonEncode(_sorted(value));

Object? _sorted(Object? value) => switch (value) {
  Map<String, Object?>() => {
    for (final key in value.keys.toList()..sort()) key: _sorted(value[key]),
  },
  List<Object?>() => value.map(_sorted).toList(),
  _ => value,
};

final class _Held {
  _Held(Message m)
    : messageId = m.messageId.value,
      text = m.text,
      state = m.state.toJson();
  final String messageId;
  String text;
  String state;
  Map<String, Object?> toJson() => {
    'messageId': messageId,
    'text': text,
    'state': state,
  };
}

final class _Channel {
  _Channel(Channel c)
    : unread = c.unread,
      readUpTo = c.readUpTo?.value,
      lastMessageId = c.lastMessage?.messageId.value;
  int unread;
  String? readUpTo;
  String? lastMessageId;

  /// The history the client holds, oldest first. Null until a page arrives.
  List<_Held>? page;
  Map<String, Object?> toJson() => {
    'unread': unread,
    'readUpTo': readUpTo,
    'lastMessageId': lastMessageId,
    'page': page?.map((m) => m.toJson()).toList(),
  };
}

/// The state a client holds after the steps, in the shape of a sequence's `expected`.
Map<String, Object?> replay(List<Object?> steps) {
  var position = BigInt.from(-1);
  var ignored = 0;
  var bots = <String, String>{};
  var channels = <String, _Channel>{};
  var requests = <String>[];
  // The `before` of each readMessages sent, by command id: a page either replaces the newest
  // history or goes in front of what the client holds.
  final reads = <String, MessageId?>{};
  _Held? message(MessageId id) {
    for (final channel in channels.values) {
      for (final m in channel.page ?? const <_Held>[]) {
        if (m.messageId == id.value) return m;
      }
    }
    return null;
  }

  for (final raw in steps) {
    final step = raw as Map<String, Object?>;
    switch (step['step']) {
      case 'send':
        final envelope = CommandEnvelope.fromJson(step['envelope']);
        if (envelope.command case ReadMessages(:final before)) {
          reads[envelope.commandId.value] = before;
        }
        continue;
      case 'receive':
        break;
      default:
        continue; // connect and disconnect change nothing held
    }
    final envelope = EventEnvelope.fromJson(step['envelope']);
    final event = envelope.event;
    if (event is StateRead) {
      position = envelope.seq;
      bots = {for (final b in event.bots) b.botId.value: b.activity.toJson()};
      channels = {
        for (final c in event.channels) c.channelId.value: _Channel(c),
      };
      requests = [for (final r in event.requests) r.requestId.value];
      continue;
    }
    if (envelope.seq <= position) {
      ignored++;
      continue;
    }
    position = envelope.seq;
    switch (event) {
      case MessagesRead(:final commandId, :final channelId, :final messages):
        final channel = channels[channelId.value];
        if (channel == null) break;
        final page = messages.map(_Held.new).toList();
        channel.page = reads[commandId.value] == null
            ? page
            : [...page, ...?channel.page];
      case MessageCreated(message: final m):
        final channel = channels[m.channelId.value];
        if (channel == null) break;
        channel.lastMessageId = m.messageId.value;
        channel.page
          ?..removeWhere((h) => h.messageId == m.messageId.value)
          ..add(_Held(m));
      case MessageDelta(:final messageId, :final delta):
        message(messageId)?.text += delta;
      case MessageFinished(:final messageId):
        message(messageId)?.state = 'complete';
      case MessageFailed(:final messageId):
        message(messageId)?.state = 'failed';
      case UnreadChanged(:final channelId, :final unread, :final readUpTo):
        channels[channelId.value]
          ?..unread = unread
          ..readUpTo = readUpTo?.value;
      case BotChanged(:final bot):
        bots[bot.botId.value] = bot.activity.toJson();
      case BotActivityChanged(:final botId, :final activity):
        bots[botId.value] = activity.toJson();
      case BotRequestOpened(:final request):
        requests.add(request.requestId.value);
      case BotRequestResolved(:final requestId):
        requests.remove(requestId.value);
      default:
        break; // nothing the replayed state holds
    }
  }
  return {
    'position': position.toString(),
    'ignored': ignored,
    'bots': bots,
    'channels': {
      for (final MapEntry(:key, :value) in channels.entries)
        key: value.toJson(),
    },
    'requests': requests,
  };
}
