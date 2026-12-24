// What the tests of the screens rely on.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

const _ada = ChannelId('c-ada');
const _asked = BotRequestId('r1');

FakeClient _client() => FakeClient(
  aState(
    bots: [aBot('ada')],
    channels: [
      aChannel('c-ada', bots: ['ada']),
    ],
    messages: [aMessage('a1', channel: 'c-ada')],
    requests: [aRequest('r1', channel: 'c-ada', bot: 'ada')],
  ),
);

void main() {
  test('a message goes out, is accepted, and gives way to its copy', () {
    final client = _client();
    final outgoing = client.slices.outgoing(_ada);
    client.postMessage(_ada, 'Hello');
    expect(client.commandsOf<PostMessage>().single.text, 'Hello');
    expect(outgoing.value.single.status, isA<Sending>());
    final id = client.idOf<PostMessage>();
    client.accept(id);
    expect(outgoing.value.single.status, isA<Accepted>());
    client.event(
      MessageCreated(
        message: Message(
          messageId: const MessageId('a2'),
          channelId: _ada,
          author: const PersonAuthor(personId: sampleOwner),
          sentAt: sampleAt,
          text: 'Hello',
          attachments: const [],
          commandId: id,
          state: MessageStateKnown.complete,
        ),
      ),
    );
    expect(outgoing.value, isEmpty);
    expect(client.slices.conversation(_ada).value.order?.ids, const [
      MessageId('a1'),
      MessageId('a2'),
    ]);
  });

  test('an approval carries the token of the read', () {
    final client = _client();
    expect(client.answer(_asked, PlainChoice.approveOnce), isTrue);
    expect(
      client.commandsOf<AnswerBotRequest>().single.reply,
      isA<OnceApproval>().having(
        (r) => r.approvalToken,
        'token',
        sampleTokenOf(_asked),
      ),
    );
    expect(client.slices.request(_asked).value.answer?.status, isA<Sending>());
  });

  test('with no connection the owner\'s message waits, and is among the '
      'commands made', () {
    final client = _client();
    client
      ..put(client.state.copyWith(status: ConnectionStatus.offline))
      ..postMessage(_ada, 'Later');
    expect(client.commandsOf<PostMessage>(), hasLength(1));
    expect(client.slices.outgoing(_ada).value.single.status, isA<Sending>());
  });

  test('a device is named, and comes in when the test says so', () {
    final client = FakeClient(
      const ClientState(
        status: ConnectionStatus.offline,
        entry: EntryNaming('Phone'),
      ),
    );
    expect(client.enter('   '), isFalse);
    expect(client.enter('My phone'), isTrue);
    expect(
      client.slices.door.value.entry,
      isA<EntryPairing>().having((e) => e.name, 'name', 'My phone'),
    );
  });

  test('time passes only when the test says so', () {
    final client = _client();
    client.put(
      client.state.copyWith(
        link: (
          const LinkOpen(
            linkId: DeviceLinkId('link'),
            code: DeviceLinkCode('made-up'),
            address: null,
            endsAt: 5000,
            known: {},
          ),
        ),
      ),
    );
    client.tick(4999);
    expect(client.state.link, isA<LinkOpen>());
    client.tick(1);
    expect(
      client.state.link,
      isA<LinkEnded>().having((l) => l.ending, 'ending', LinkOver.timeOver),
    );
  });
}
