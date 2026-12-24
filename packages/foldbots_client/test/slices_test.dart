// What wakes a screen, and what does not.
import 'dart:async';
import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/sequences.dart';

const _ada = ChannelId('c-ada');
const _bia = ChannelId('c-bia');

FakeClient _twoTalks() => FakeClient(
  aState(
    bots: [aBot('ada'), aBot('bia')],
    channels: [
      aChannel('c-ada', bots: ['ada']),
      aChannel('c-bia', bots: ['bia']),
    ],
    messages: [
      aMessage('a1', channel: 'c-ada', text: 'Hi'),
      aMessage(
        'a2',
        channel: 'c-ada',
        bot: 'ada',
        text: 'So',
        state: MessageStateKnown.writing,
      ),
      aMessage('b1', channel: 'c-bia', bot: 'bia'),
    ],
  ),
);

/// Counts how often a slice wakes its listener.
int Function() _wakes(Slice<Object?> slice) {
  var count = 0;
  slice.addListener(() => count++);
  return () => count;
}

/// Everything that a screen with one conversation listens to.
Map<String, int Function()> _screen(FakeClient client, ChannelId id) {
  final slices = client.slices;
  final channel = client.state.channels.firstWhere((c) => c.channelId == id);
  return {
    'talk': _wakes(slices.talk(id)),
    'conversation': _wakes(slices.conversation(id)),
    for (final m in client.state.histories[id]!.messages)
      'message ${m.messageId.value}': _wakes(slices.message(id, m.messageId)),
    'outgoing': _wakes(slices.outgoing(id)),
    'requests': _wakes(slices.requests(id)),
    'ended': _wakes(slices.ended(id)),
    'silent': _wakes(slices.silentSinceOf(id)),
    'row': _wakes(
      slices.homeRow((channelId: id, botId: channel.botIds.single)),
    ),
    'bot': _wakes(slices.bot(channel.botIds.single)),
  };
}

Set<String> _awake(Map<String, int Function()> screen) => {
  for (final MapEntry(key: name, value: count) in screen.entries)
    if (count() > 0) name,
};

void main() {
  test('an event of one conversation wakes no listener of another', () {
    final client = _twoTalks();
    final other = _screen(client, _bia);
    final own = _screen(client, _ada);
    client
      ..event(
        const MessageAppended(
          channelId: _ada,
          messageId: MessageId('a2'),
          offset: 2,
          text: ' it is',
        ),
      )
      ..event(
        const MessageFinished(
          channelId: _ada,
          messageId: MessageId('a2'),
          length: 8,
        ),
      )
      ..event(
        MessageCreated(
          message: aMessage('a3', channel: 'c-ada', bot: 'ada'),
        ),
      )
      ..event(
        const ChannelPreviewChanged(
          channelId: _ada,
          preview: MessagePreview(
            messageId: MessageId('a3'),
            author: BotAuthor(botId: BotId('ada')),
            sentAt: sampleAt,
            text: 'Hello',
          ),
        ),
      )
      ..event(const UnreadChanged(channelId: _ada, unread: 1, readUpTo: null))
      ..event(
        const BotActivityChanged(
          botId: BotId('ada'),
          activity: BotActivityKnown.working,
        ),
      )
      ..event(
        BotRequestOpened(
          request: summaryOf(aRequest('r1', channel: 'c-ada', bot: 'ada')),
        ),
      )
      ..event(
        const BotRequestResolved(
          channelId: _ada,
          requestId: BotRequestId('r1'),
          resolution: ResolutionExpired(),
        ),
      )
      ..postMessage(_ada, 'And now?');
    expect(_awake(other), isEmpty);
    expect(
      _awake(own),
      containsAll([
        'talk',
        'conversation',
        'message a2',
        'outgoing',
        'requests',
        'ended',
        'row',
        'bot',
      ]),
    );
  });

  test('what is told of an update wakes its own slice and disturbs no '
      'other', () {
    final told = [
      for (final step in stepsOf(sequences()['update_goes_back.json']!))
        if (step['step'] == 'receive')
          if (ServiceFrame.fromText(jsonEncode(step['envelope']))
              case EventEnvelope(event: final UpdateChanged event))
            event,
    ];
    expect(told, isNotEmpty);
    final client = _twoTalks();
    final screens = [_screen(client, _ada), _screen(client, _bia)];
    final slices = client.slices;
    // Every slice that is of no one thing.
    final frame = [
      _wakes(slices.door),
      _wakes(slices.connection),
      _wakes(slices.space),
      _wakes(slices.spaces),
      _wakes(slices.isSpaceFull),
      _wakes(slices.isComputerAway),
      _wakes(slices.abilities),
      _wakes(slices.home),
      _wakes(slices.waiting),
      _wakes(slices.bots),
      _wakes(slices.channels),
      _wakes(slices.away),
      _wakes(slices.devices),
      _wakes(slices.clientId),
      _wakes(slices.aftermathOfRemoval),
      _wakes(slices.link),
      _wakes(slices.draft),
      _wakes(slices.making),
      _wakes(slices.edit),
      _wakes(slices.folders),
      _wakes(slices.channelDraft),
    ];
    final update = _wakes(slices.update);
    final before = client.state;
    told.forEach(client.event);
    expect(update(), told.length);
    expect(client.state.position, before.position! + BigInt.from(told.length));
    expect(
      {...recorded(client.state), 'position': null, 'update': null},
      {...recorded(before), 'position': null},
    );
    expect(client.state.owed, before.owed);
    expect(screens.expand(_awake), isEmpty);
    expect(frame.map((count) => count()), everyElement(0));
  });

  test('a piece of an answer wakes its own message and nothing else', () {
    final client = _twoTalks();
    final own = _screen(client, _ada);
    final home = _wakes(client.slices.home);
    client.event(
      const MessageAppended(
        channelId: _ada,
        messageId: MessageId('a2'),
        offset: 2,
        text: ' it is',
      ),
    );
    expect(_awake(own), {'message a2'});
    expect(home(), 0);
    expect(
      client.slices.message(_ada, const MessageId('a2')).value?.text,
      'So it is',
    );
  });

  test('two slices of the same part are equal, and share what they know', () {
    final slices = _twoTalks().slices;
    expect(slices.bot(const BotId('ada')), slices.bot(const BotId('ada')));
    expect(
      slices.bot(const BotId('ada')),
      isNot(slices.bot(const BotId('bia'))),
    );
    expect(slices.home, slices.home);
  });

  test('a listener that was taken out hears nothing more, also in the middle '
      'of the news', () {
    final client = _twoTalks();
    final slice = client.slices.connection;
    var first = 0;
    var second = 0;
    void hearsSecond() => second++;
    void hearsFirst() {
      first++;
      slice.removeListener(hearsSecond);
    }

    slice
      ..addListener(hearsFirst)
      ..addListener(hearsSecond);
    client.put(client.state.copyWith(status: ConnectionStatus.offline));
    expect((first, second), (1, 0));
    slice.removeListener(hearsFirst);
    client.put(client.state.copyWith(status: ConnectionStatus.live));
    expect(first, 1);
    expect(slice.value, ConnectionStatus.live);
  });

  test('a listener that fails keeps the news from no other', () {
    final client = _twoTalks();
    final failed = <Object>[];
    var heard = 0;
    runZonedGuarded(() {
      client.slices.connection
        ..addListener(() => throw StateError('a broken screen'))
        ..addListener(() => heard++);
      client.put(client.state.copyWith(status: ConnectionStatus.offline));
    }, (error, _) => failed.add(error));
    expect(heard, 1);
    expect(failed, [isA<StateError>()]);
  });

  test('a listener reads the new state of every part', () {
    final client = _twoTalks();
    late final Conversation seen;
    client.slices
        .bot(const BotId('ada'))
        .addListener(() => seen = client.slices.conversation(_ada).value);
    final state = client.state;
    client.put(
      state.copyWith(
        bots: [
          aBot('ada', name: 'Ada'),
          aBot('bia'),
        ],
        histories: const {},
      ),
    );
    expect(seen.order, isNull);
  });

  test('what can be made follows the spaces there are', () {
    final client = FakeClient(aState());
    final abilities = client.slices.abilities;
    final wakes = _wakes(abilities);
    expect(
      (abilities.value.makeBots, abilities.value.makeChannels),
      (false, false),
    );
    client.event(
      const SpacesChanged(
        spaces: [Space(spaceId: SpaceId('s1'), name: 'Space')],
      ),
    );
    expect(wakes(), 1);
    expect(
      (abilities.value.makeBots, abilities.value.makeChannels),
      (true, true),
    );
  });

  test('a part of the app\'s own is heard as the named ones are', () {
    final client = _twoTalks();
    final names = client.slices.select(
      'names',
      (s) => s.bots.map((b) => b.name).join(' '),
    );
    final wakes = _wakes(names);
    client
      ..put(client.state.copyWith(status: ConnectionStatus.offline))
      ..put(client.state.copyWith(bots: [aBot('caio')]));
    expect(wakes(), 1);
    expect(names.value, 'caio');
  });
}
