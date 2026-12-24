import 'package:app/store/groups.dart';
import 'package:app/store/stand_in.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../kit.dart';

/// The channels of each group, in order.
Map<String, List<ChannelId>> _places(ClientState state) => {
  for (final group in RowGroup.values) group.name: [for (final row in groupsOf(state).of(group)) row.channel.channelId],
};

void main() {
  test('has each conversation in one group, by what its bot is doing', () {
    final bots = [
      bot('Bento', activity: BotActivityKnown.awaitingApproval),
      bot('Pipa', activity: BotActivityKnown.error),
      bot('Coral', activity: BotActivityKnown.working),
      bot('Nino'),
    ];
    expect(_places(space(bots, requests: [asks('Bento', 'Posso?')])), {
      'waiting': [talkWith('Bento'), talkWith('Pipa')],
      'working': [talkWith('Coral')],
      'talks': [talkWith('Nino')],
    });
  });

  test('takes for work every activity that is one, also one it cannot name, and none that is not', () {
    String group(BotActivity activity) =>
        _places(space([bot('Coral', activity: activity)])).entries.firstWhere((entry) => entry.value.isNotEmpty).key;
    expect(
      {for (final activity in BotActivityKnown.values) activity.name: group(activity)},
      {
        'idle': 'talks',
        'thinking': 'working',
        'working': 'working',
        'writing': 'working',
        'awaitingApproval': 'talks',
        'asking': 'talks',
        'done': 'talks',
        'paused': 'talks',
        'error': 'waiting',
        'rateLimited': 'working',
      },
    );
    expect(group(const BotActivityUnknown('dancing')), 'working');
  });

  test('puts the oldest request first, and each bot that asks in a channel once, with all it asks', () {
    const team = ChannelId('team');
    final state = space(
      [bot('Bento'), bot('Pipa')],
      channels: [
        channel('team', 'site', ['Bento', 'Pipa']),
      ],
      requests: [
        asks('Bento', 'Um', channelId: team),
        asks('Pipa', 'Dois', channelId: team),
        asks('Bento', 'Três', channelId: team, id: '2'),
      ],
    );
    expect(
      [for (final row in groupsOf(state).waiting) (row.bot!.name, row.channel.channelId, row.requests.length)],
      [('Bento', team, 2), ('Pipa', team, 1)],
    );
    // Their own conversations are still there to open.
    expect(_places(state)['talks'], [talkWith('Bento'), talkWith('Pipa')]);
  });

  test('puts the pinned conversations first, and leaves none out for having no message', () {
    final state = space(
      [bot('Bento'), bot('Coral', pinned: true), bot('Quieto')],
      talks: [
        talk('Bento', last: said('oi')),
        talk('Coral', last: said('oi', minutes: 9)),
        talk('Quieto'),
      ],
    );
    expect(_places(state)['talks'], [talkWith('Coral'), talkWith('Bento'), talkWith('Quieto')]);
  });

  test('puts the conversation of a removed bot where its last message was', () {
    final removed = RemovedBot(
      botId: botNamed('Velho'),
      name: 'Velho',
      look: lookOf(BotColorKnown.mint),
      spaceId: const SpaceId('s'),
      channelId: talkWith('Velho'),
      removedAt: minutesBefore(1),
      lastMessage: said('tchau', minutes: 7),
    );
    final state = space(
      [bot('Bento'), bot('Coral')],
      talks: [
        talk('Bento', last: said('oi')),
        talk('Coral', last: said('oi', minutes: 9)),
      ],
      removedBots: [removed],
    );
    expect(_places(state)['talks'], [talkWith('Bento'), talkWith('Velho'), talkWith('Coral')]);
  });

  test('gives the same object while nothing it reads changed', () {
    final state = space([bot('Bento')]);
    expect(groupsOf(state.copyWith(status: ConnectionStatus.offline)), same(groupsOf(state)));
  });

  test('names one or two, and from three the first and how many more', () {
    expect(
      [
        ['Convites'],
        ['Convites', 'Site'],
        ['Convites', 'Site', 'Fotos'],
        ['A', 'B', 'C', 'D'],
      ].map(namesOf),
      ['Convites', 'Convites e Site', 'Convites e mais 2', 'A e mais 3'],
    );
  });
}
