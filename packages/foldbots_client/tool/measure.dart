// How long the client takes over a long conversation, and what it holds after it.
//
//     dart compile exe tool/measure.dart -o <file> && <file> [messages]
//
// The frames are the text a service sends, so the times have the decoding in them.
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/client.dart' show DrivenClient;
import 'package:foldbots_client/testing.dart';

const _channel = ChannelId('c1');
const _stream = MessageId('stream');

/// The most the contract lets one page hold.
const _page = 16;
const _tokens = 2000;

/// About as long as what a bot says.
final _text = 'The tests pass on this branch, and the build is whole. ' * 6;

double _ms(int us) => us / 1000;
String _mb(int bytes) => (bytes / 1024 / 1024).toStringAsFixed(1);

/// The value under which this part of [all] is, in µs.
int _part(List<int> all, double part) =>
    (all..sort())[((all.length - 1) * part).round()];

void main(List<String> args) {
  final count = args.isEmpty ? 5000 : int.parse(args.first);
  final client = FakeClient(
    aState(
      bots: [aBot('ada')],
      channels: [
        aChannel('c1', bots: ['ada']),
        aChannel('c2', bots: ['ada']),
      ],
    ),
  );
  // Nothing of the conversation was read yet.
  client.put(client.state.copyWith(histories: const {}));
  var woken = 0;
  var lists = 0;
  var others = 0;
  client.slices.message(_channel, _stream).addListener(() => woken++);
  client.slices.conversation(_channel).addListener(() => lists++);
  client.slices.conversation(const ChannelId('c2')).addListener(() => others++);
  client.show(_channel);

  final before = ProcessInfo.currentRss;
  final pages = <int>[];
  final all = Stopwatch()..start();
  for (var left = count; left > 0; left -= _page) {
    final id = client.sentCommands
        .lastWhere((e) => e.command is ReadMessages)
        .commandId;
    final text = jsonEncode(
      ReplyEnvelope(
        commandId: id,
        at: sampleAt,
        reply: MessagesRead(
          channelId: _channel,
          position: client.state.position!,
          messages: [
            for (var i = max(0, left - _page); i < left; i++)
              aMessage('m$i', channel: 'c1', bot: 'ada', text: '$i $_text'),
          ],
          hasOlder: left > _page,
        ),
      ).toJson(),
    );
    final one = Stopwatch()..start();
    client.hear(ServiceFrame.fromText(text));
    pages.add(one.elapsedMicroseconds);
    client.readOlder(_channel);
  }
  final held = client.state.histories[_channel]!.messages.length;
  if (held != count) throw StateError('$held messages held, not $count');
  stdout
    ..writeln('$count messages of ${_text.length} characters')
    ..writeln(
      'pages of $_page: ${_ms(pages.reduce((a, b) => a + b))} ms in all, '
      'median ${_ms(_part(pages, 0.5))} ms, longest ${_ms(_part(pages, 1))} ms',
    );
  final after = ProcessInfo.currentRss;

  // A streaming answer at the end of that history.
  client.event(
    MessageCreated(
      message: aMessage(
        _stream.value,
        channel: 'c1',
        bot: 'ada',
        text: '',
        state: MessageStateKnown.writing,
      ),
    ),
  );
  woken = lists = others = 0;
  final tokens = <int>[];
  for (var i = 0; i < _tokens; i++) {
    final text = jsonEncode(
      EventEnvelope(
        seq: client.state.position! + BigInt.one,
        at: sampleAt,
        event: MessageAppended(
          messageId: _stream,
          channelId: _channel,
          offset: i * 6,
          text: 'token ',
        ),
      ).toJson(),
    );
    final one = Stopwatch()..start();
    client.hear(ServiceFrame.fromText(text));
    tokens.add(one.elapsedMicroseconds);
  }
  stdout
    ..writeln(
      'one token of $_tokens: median ${_part(tokens, 0.5)} µs, 99 of 100 '
      'under ${_part(tokens, 0.99)} µs, longest ${_part(tokens, 1)} µs',
    )
    ..writeln(
      'listeners woken by them: $woken of the message, $lists of the list it '
      'is in, $others of another conversation',
    )
    ..writeln(
      'memory of the process: ${_mb(before)} MB before, ${_mb(after)} MB with '
      'the history held and the garbage of reading it',
    )
    ..writeln('whole run: ${all.elapsedMilliseconds} ms');
}
