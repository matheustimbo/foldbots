import 'package:app/ui/avatar.dart';
import 'package:app/ui/reactions.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../app_kit.dart' hide lookOf;

const _talk = ChannelId('c1');
const _bento = BotId('bento');
const _request = RequestSummary(
  requestId: BotRequestId('ask'),
  botId: _bento,
  channelId: _talk,
  openedAt: sampleAt,
  title: 'May I?',
  summary: ClaimedSummary('Posso?'),
  kind: RequestKindKnown.runCommand,
);

FakeClient _client() => FakeClient(
  aState(
    bots: [aBot('bento'), aBot('jade')],
    channels: [
      aChannel('c1', bots: ['bento']),
      aChannel('c2', name: 'Casa', bots: ['bento', 'jade']),
    ],
  ),
)..change((state) => state.copyWith(requests: [_request]));

/// What the faces react to while [does] is done.
Set<(String, FoldieReaction)> _during(FakeClient client, void Function() does) {
  final before = client.state;
  does();
  return {for (final each in reactionsBetween(before, client.state)) (each.botId.value, each.reaction)};
}

void main() {
  group('the faces react', () {
    test('once the service takes what the owner wrote, and with thanks to thanks', () {
      for (final (text, reaction) in [
        ('Confere a planilha?', FoldieReaction.received),
        ('Obrigado!', FoldieReaction.thanked),
      ]) {
        final client = _client();
        expect(_during(client, () => client.postMessage(const ChannelId('c2'), text)), isEmpty, reason: 'on its way');
        expect(_during(client, () => client.accept(client.idOf<PostMessage>())), {
          ('bento', reaction),
          ('jade', reaction),
        });
        final copied = _during(client, () => client.change((state) => state.copyWith(outgoing: const [])));
        expect(copied, isEmpty, reason: 'its copy in the conversation is the same text');
      }
    });

    test('not to a text that the service refuses', () {
      final client = _client()..postMessage(_talk, 'Oi');
      expect(
        _during(client, () => client.reject(client.idOf<PostMessage>(), CommandRejectionKnown.waitingFull)),
        isEmpty,
      );
    });

    test('to a new message of a bot, and not to one of the owner', () {
      Channel withLast(Message last) => aChannel('c1', bots: ['bento'], last: last);
      final before = aState(
        channels: [withLast(aMessage('m1', channel: 'c1', bot: 'bento'))],
      );
      Iterable<Object> after(Message last) => reactionsBetween(before, before.copyWith(channels: [withLast(last)]));
      expect(after(aMessage('m2', channel: 'c1', bot: 'bento')), [(botId: _bento, reaction: FoldieReaction.hasNews)]);
      expect(after(aMessage('m1', channel: 'c1', bot: 'bento', text: 'Hello, more')), isEmpty);
      expect(after(aMessage('m2', channel: 'c1')), isEmpty);
    });

    test('to the answer that ended a request, wherever it was given, and to no other end', () {
      const here = ClientId('client-this');
      for (final (Resolution end, reaction) in [
        (const ClientAnswer(clientId: here, answer: RequestAnswerKnown.approveOnce), FoldieReaction.approved),
        (const EngineAnswer(answer: RequestAnswerKnown.reply), FoldieReaction.approved),
        (const ClientAnswer(clientId: here, answer: RequestAnswerKnown.denyWithNote), FoldieReaction.declined),
        (const EngineAnswer(answer: RequestAnswerKnown.cancelTask), FoldieReaction.declined),
        (const EngineAnswer(answer: RequestAnswerUnknown('later')), null),
        (const ResolutionWithdrawn(), null),
      ]) {
        final client = _client();
        final got = _during(
          client,
          () => client.event(BotRequestResolved(requestId: _request.requestId, channelId: _talk, resolution: end)),
        );
        expect(client.state.ended, hasLength(1));
        expect(got, {if (reaction != null) ('bento', reaction)}, reason: '$end');
      }
    });

    test('to nothing that was there when the app opened', () {
      expect(reactionsBetween(const ClientState(), _client().state), isEmpty);
    });
  });

  test('every part of a face that the service may name is one that the faces have', () {
    for (final MapEntry(key: part, value: names) in {
      'shape': ShapeKnown.values.map((each) => each.wire),
      'color': BotColorKnown.values.map((each) => each.wire),
      'eyes': EyesKnown.values.map((each) => each.wire),
      'mouth': MouthKnown.values.map((each) => each.wire),
      'cheek': CheekKnown.values.map((each) => each.wire),
      'temperament': TemperamentKnown.values.map((each) => each.wire),
    }.entries) {
      for (final name in names) {
        final look = Look.fromJson({...firstLook.toJson(), part: name});
        expect(() => lookOf(look), returnsNormally, reason: '$part $name');
      }
    }
  });

  test('a part that this build does not know is the plainest one, and what it knows stays', () {
    const newer = Look(
      shape: ShapeUnknown('comet'),
      color: BotColorKnown.iris,
      eyes: EyesUnknown('laser'),
      mouth: MouthUnknown('beak'),
      cheek: CheekUnknown('stripe'),
      temperament: TemperamentUnknown('grumpy'),
    );
    final drawn = lookOf(newer);
    expect(
      [drawn.shape, drawn.paint, drawn.eyes, drawn.mouth, drawn.cheek, drawn.temperament].map((part) => part.name),
      ['drop', 'iris', 'oval', 'none', 'plain', 'calm'],
      reason: 'the sprout and the seed of the first version are these now',
    );
    expect(identical(lookOf(newer), drawn), isTrue, reason: 'a face that is drawn again is not made again');
  });
}
