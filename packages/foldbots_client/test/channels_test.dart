// Making, changing and removing a channel, as the client does it with the stand-in service.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/channels.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart';

const _five = Five(
  abilities: [
    AbilityKnown.makeBots,
    AbilityKnown.existingFolders,
    AbilityKnown.channels,
  ],
);
Future<Setup> _setup({Five five = _five, Memory? kept, int version = 5}) =>
    setUpClient(
      seed: busySpace(),
      five: five,
      version: version,
      newChannel: kept,
    );

void _fill(
  Setup s, {
  String name = 'abertura',
  List<BotId> botIds = const [pipa, iris],
}) {
  s.client.openChannel(null);
  s.client.changeChannel((d) => d.copyWith(name: name, botIds: botIds));
}

void _rename(Setup s, String name) =>
    s.client.changeChannel((d) => d.copyWith(name: name));

ActStatus? _act(Setup s, [ChannelId? of]) => s.state.channelActs[of]?.status;
Channel? _of(Setup s, ChannelId id) => channelById(s.state, id);
List<Channel> _made(Setup s) => [
  for (final c in s.state.channels)
    if (c.name == 'abertura') c,
];
Matcher _failed(Object reason) => isA<Failed>().having(
  (f) => f.reason,
  'reason',
  reason is CommandRejection ? Rejected(reason) : reason,
);

void main() {
  group('what is filled in', () {
    final asSite = aChannel(
      site.value,
      name: 'site',
      bots: [vega.value, oto.value],
    );

    test('misses a name and two bots at first, and then what is still not '
        'there', () {
      final empty = channelDraft(null);
      (bool, int) missing(ChannelDraft draft) {
        final (:name, :bots) = missingIn(draft);
        return (name, bots);
      }

      expect(missing(empty), (true, 2));
      expect(missing(empty.copyWith(name: ' \u00a0 ')), (true, 2));
      final named = empty.copyWith(name: 'abertura');
      expect(missing(named.copyWith(botIds: [pipa])), (false, 1));
      expect(missing(named.copyWith(botIds: [pipa, iris])), (false, 0));
    });

    test('takes eight bots, and no other until one leaves', () {
      final full = [
        bento,
        coral,
        iris,
        jade,
        musgo,
        oto,
        pipa,
        sol,
      ].fold(channelDraft(null), toggled);
      expect(full.botIds, hasLength(channelBotsMax));
      expect(toggled(full, tome), same(full));
      expect(toggled(toggled(full, bento), tome).botIds.last, tome);
    });

    test(
      'is changed by another name or other bots, and not by the same ones in '
      'another order',
      () {
        final draft = channelDraft(asSite);
        expect(isChannelChanged(draft), isFalse);
        expect(isChannelChanged(draft.copyWith(name: ' site ')), isFalse);
        expect(
          isChannelChanged(
            channelDraft(channelWith(asSite, {'name': 'o  site '})),
          ),
          isFalse,
          reason: 'spaces that came from outside',
        );
        expect(isChannelChanged(toggled(toggled(draft, vega), vega)), isFalse);
        expect(isChannelChanged(draft.copyWith(name: 'Site')), isTrue);
        expect(isChannelChanged(toggled(draft, pipa)), isTrue);
      },
    );

    test(
      'lets a channel that lost its bots have another name, and asks for two '
      'when they change',
      () {
        final left = channelDraft(
          channelWith(asSite, {
            'botIds': [vega.value],
          }),
        );
        expect(missingIn(left.copyWith(name: 'sítio')).bots, 0);
        expect(missingIn(left.copyWith(botIds: [oto])).bots, 1);
      },
    );
  });

  group('the space', () {
    const elsewhere = {'spaceId': 'space-other'};

    test('has one channel of a name, whatever the case, the accents and the '
        'spaces', () async {
      final s = await _setup();
      expect(channelNamed(s.state, null, ' VERSAO ')?.channelId, release);
      expect(channelNamed(s.state, _of(s, release), 'versao'), isNull);
      // The name of a bot.
      expect(channelNamed(s.state, null, 'Pipa'), isNull);
    });

    test(
      'lets a channel have the name that one of another space has',
      () async {
        final s = await _setup();
        final other = s.state.copyWith(
          channels: [
            for (final c in s.state.channels)
              c.channelId == release ? channelWith(c, elsewhere) : c,
          ],
        );
        expect(channelNamed(other, null, 'versao'), isNull);
        expect(channelNamed(other, null, 'site')?.channelId, site);
      },
    );

    test('lends a channel its own bots alone', () async {
      final s = await _setup();
      final other = s.state.copyWith(
        bots: [
          for (final b in s.state.bots)
            b.botId == pipa ? botWith(b, elsewhere) : b,
        ],
      );
      final lent = botsFor(other, null).map((b) => b.botId);
      expect(lent, isNot(contains(pipa)));
      expect(lent, hasLength(s.state.bots.length - 1));
    });

    test('is full at a hundred conversations, of which one of a removed bot is '
        'none', () async {
      final s = await _setup();
      for (var n = s.state.channels.length; n < 100; n++) {
        s.service.emit(
          ChannelChanged(
            channel: aChannel('more-$n', name: 'canal $n', bots: ['bot-sol']),
          ),
        );
      }
      await s.clock.settle();
      expect(isFull(s.state), isTrue);
      s.service.removeBot(pipa);
      await s.clock.settle();
      expect(isFull(s.state), isFalse);
    });
  });

  group('a channel the owner makes', () {
    test(
      'is made once, with its name and its bots, and the page hears which it '
      'is',
      () async {
        final kept = Memory();
        final s = await _setup(kept: kept);
        _fill(s, name: '  abertura ');
        expect(s.client.saveChannel(), isTrue);
        expect(s.client.saveChannel(), isFalse);
        _rename(s, 'outro'); // it stays as it was asked for
        expect(kept.kept, contains('abertura'));
        await s.clock.settle();
        final act = s.state.channelActs[null];
        expect(act?.status, isA<Accepted>());
        expect(act?.name, 'abertura');
        final made = _made(s).single;
        expect(made.channelId, act?.channelId);
        expect(made.botIds, [pipa, iris]);
        expect(made.spaceId, theSpace);
        expect(s.service.received<MakeChannel>(), hasLength(1));
        expect(kept.kept, isNull);
        s.client.endChannelAct(null);
        expect(s.state.channelActs, isEmpty);
        expect(s.state.channelDraft, isNull);
      },
    );

    test('is not asked for while something misses, or by a service that does '
        'not offer it', () async {
      final s = await _setup();
      _fill(s, botIds: [pipa]);
      expect(s.client.saveChannel(), isFalse);
      s.client.changeChannel(
        (d) => d.copyWith(name: ' ', botIds: [pipa, iris]),
      );
      expect(s.client.saveChannel(), isFalse);
      expect(s.service.received<MakeChannel>(), isEmpty);
      final older = await _setup(five: const Five());
      _fill(older);
      expect(older.client.saveChannel(), isFalse);
    });

    test('is asked for again under the same id when the answer is lost, and is '
        'one', () async {
      final s = await _setup();
      s.service.loseNextReply(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      expect(_act(s), isA<Sending>());
      await s.clock.advance(reconnectFirstMs);
      expect(_act(s), isA<Accepted>());
      expect(s.idsOf<MakeChannel>(), 1);
      expect(s.service.received<MakeChannel>(), hasLength(2));
      expect(_made(s), hasLength(1));
    });

    test('is asked for again, the same, by an app that started again '
        'meanwhile', () async {
      final kept = Memory();
      final s = await _setup(kept: kept);
      s.service.hold(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      s.service.letGo();
      await s.load();
      expect(_made(s), hasLength(1));
      expect(_act(s), isA<Accepted>());
      expect(s.idsOf<MakeChannel>(), 1);
      expect(kept.kept, isNull);
    });

    test('opens as it was asked for in an app that started again while the '
        'service is away', () async {
      final s = await _setup(kept: Memory());
      s.service.hold(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      await s.load();
      s.client.openChannel(null);
      expect(s.state.channelDraft?.of, isNull);
      expect(s.state.channelDraft?.name, 'abertura');
      expect(s.state.channelDraft?.botIds, [pipa, iris]);
      expect(_act(s), isA<Sending>());
    });

    test('is the one that is there, when the service no longer knows the '
        'command and finds the name taken', () async {
      final s = await _setup();
      s.service.loseNextReply(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      s.service.forgetAnswers();
      await s.clock.advance(reconnectFirstMs);
      expect(_act(s), isA<Accepted>());
      expect(s.state.channelActs[null]?.channelId, _made(s).single.channelId);
    });

    test('is not one of the same name with other bots, which another device '
        'made meanwhile', () async {
      final s = await _setup();
      s.service.hold(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      s.service.asks(
        const MakeChannel(
          spaceId: theSpace,
          name: 'abertura',
          botIds: [pipa, sol],
        ),
      );
      s.service.letGo();
      await s.clock.settle();
      expect(_made(s), hasLength(1));
      expect(_act(s), _failed(CommandRejectionKnown.nameTaken));
    });

    test('is lost with nothing when the owner leaves the page after it was '
        'made', () async {
      final s = await _setup();
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      expect(s.client.leaveChannel(null), isFalse);
      expect(_act(s), isA<Accepted>());
    });

    test('is kept by the device only until the service refuses it', () async {
      final kept = Memory();
      final s = await _setup(kept: kept);
      s.service.refuseNext(CommandRejectionKnown.invalid, MakeChannel);
      _fill(s);
      s.client.saveChannel();
      expect(kept.kept, contains('abertura'));
      await s.clock.settle();
      expect(kept.kept, isNull);
      await s.load();
      expect(s.service.received<MakeChannel>(), hasLength(1));
    });

    test('is forgotten by a device that was removed', () async {
      final kept = Memory();
      final s = await _setup(kept: kept);
      s.service.hold(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      expect(kept.kept, contains('abertura'));
      s.service.dropConnections('deviceRemoved');
      await s.clock.settle();
      expect(kept.kept, isNull);
    });

    for (final reason in [
      CommandRejectionKnown.nameTaken,
      CommandRejectionKnown.tooMany,
      CommandRejectionKnown.notFound,
      CommandRejectionKnown.invalid,
      CommandRejectionKnown.notOffered,
    ]) {
      test('stays filled in when the service answers ${reason.name}, and the '
          'next change clears it', () async {
        final s = await _setup();
        s.service.refuseNext(reason, MakeChannel);
        _fill(s);
        s.client.saveChannel();
        await s.clock.settle();
        expect(_act(s), _failed(reason));
        expect(s.state.channelDraft?.name, 'abertura');
        expect(s.state.channelDraft?.botIds, [pipa, iris]);
        _rename(s, 'outra');
        expect(s.state.channelActs, isEmpty);
        expect(s.client.saveChannel(), isTrue);
      });
    }

    test('loses a bot that left the space while it was filled in', () async {
      final s = await _setup();
      _fill(s);
      s.service.removeBot(pipa);
      await s.clock.settle();
      expect(s.state.channelDraft?.botIds, [iris]);
    });

    test('is refused to a service that came back older, which could not read '
        'the command', () async {
      final kept = Memory();
      final s = await _setup(kept: kept);
      s.service.hold(MakeChannel);
      _fill(s);
      s.client.saveChannel();
      await s.clock.settle();
      s.client.stop();
      final later = await _setup(kept: kept, version: 4);
      expect(later.service.received<MakeChannel>(), isEmpty);
      expect(_act(later), _failed(CommandRejectionKnown.notOffered));
    });
  });

  group('a channel the owner changes', () {
    test('is told only of what changed', () async {
      final s = await _setup();
      List<Object?> edits() => [
        for (final c in s.service.received<EditChannel>()) c.toJson(),
      ];
      s.client.openChannel(site);
      _rename(s, 'sítio');
      s.client.saveChannel();
      await s.clock.settle();
      expect(edits(), [
        {'type': 'editChannel', 'channelId': site.value, 'name': 'sítio'},
      ]);
      expect(_act(s, site), isA<Accepted>());
      expect(_of(s, site)?.name, 'sítio');
      expect(_of(s, site)?.botIds, [vega, oto]);
      s.client.endChannelAct(site);
      s.client.openChannel(site);
      s.client.changeChannel((d) => toggled(d, pipa));
      s.client.saveChannel();
      await s.clock.settle();
      expect(edits().last, {
        'type': 'editChannel',
        'channelId': site.value,
        'botIds': [vega.value, oto.value, pipa.value],
      });
    });

    test('is changed once when the answer is lost', () async {
      final s = await _setup();
      s.service.loseNextReply(EditChannel);
      s.client.openChannel(site);
      _rename(s, 'sítio');
      s.client.saveChannel();
      await s.clock.settle();
      await s.clock.advance(reconnectFirstMs);
      expect(_act(s, site), isA<Accepted>());
      expect(s.idsOf<EditChannel>(), 1);
    });

    test('is refused to a service that came back older, which could not read '
        'the command', () async {
      final s = await _setup();
      s.service.hold(EditChannel);
      s.client.openChannel(site);
      _rename(s, 'sítio');
      s.client.saveChannel();
      await s.clock.settle();
      final sent = s.service.received<EditChannel>().length;
      s.service.version = 4;
      s.service.dropConnections();
      await s.clock.advance(reconnectFirstMs);
      expect(s.state.serviceVersion, 4);
      expect(s.service.received<EditChannel>(), hasLength(sent));
      expect(_act(s, site), _failed(CommandRejectionKnown.notOffered));
    });

    test('follows another device in what the owner did not touch', () async {
      final s = await _setup();
      s.client.openChannel(site);
      s.client.changeChannel((d) => toggled(d, pipa));
      s.service.emit(
        ChannelChanged(
          channel: channelWith(_of(s, site)!, {
            'name': 'páginas',
            'botIds': [vega.value, oto.value, jade.value],
          }),
        ),
      );
      await s.clock.settle();
      expect(s.state.channelDraft?.name, 'páginas');
      expect(s.state.channelDraft?.botIds, [vega, oto, pipa]);
    });

    test('goes back to what it was, and says whether leaving loses '
        'something', () async {
      final s = await _setup();
      s.client.openChannel(site);
      expect(s.client.leaveChannel(site), isFalse);
      s.client.openChannel(site);
      _rename(s, 'outro');
      s.client.resetChannel();
      expect(s.state.channelDraft?.name, 'site');
      _rename(s, 'outro');
      expect(s.client.leaveChannel(site), isTrue);
      expect(s.state.channelDraft, isNull);
      s.client.openChannel(site);
      expect(s.state.channelDraft?.name, 'site');
    });

    test("is none of a bot's own, and none that is not there", () async {
      final s = await _setup();
      s.client.openChannel(talkOf(pipa));
      expect(s.state.channelDraft, isNull);
      s.client.openChannel(const ChannelId('channel-none'));
      expect(s.state.channelDraft, isNull);
    });
  });

  group('a channel the owner removes', () {
    test('goes with its conversation, and its bots stay', () async {
      final s = await _setup();
      final leave = s.client.show(site);
      await s.clock.settle();
      expect(s.state.histories, contains(site));
      s.client.removeChannel(site);
      s.client.removeChannel(site);
      await s.clock.settle();
      expect(s.service.received<RemoveChannel>(), hasLength(1));
      expect(_act(s, site), isA<Accepted>());
      expect(s.state.channelActs[site]?.name, 'site');
      expect(_of(s, site), isNull);
      expect(s.state.histories, isNot(contains(site)));
      expect(s.state.recent, isNot(contains(site)));
      expect(botById(s.state, vega), isNotNull);
      leave();
    });

    test('is over when the service no longer finds it', () async {
      final s = await _setup();
      s.service.refuseNext(CommandRejectionKnown.notFound, RemoveChannel);
      s.client.removeChannel(site);
      await s.clock.settle();
      expect(_act(s, site), isA<Accepted>());
    });

    test('does not wait for a connection: it would happen long after the owner '
        'asked', () async {
      final s = await _setup();
      s.service.refuseConnections(refuse: true);
      s.service.dropConnections();
      await s.clock.settle();
      s.client.removeChannel(site);
      expect(_act(s, site), _failed(Unheard.noAnswer));
      s.service.refuseConnections(refuse: false);
      await s.clock.advance(60000);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.service.received<RemoveChannel>(), isEmpty);
      expect(_of(s, site), isNotNull);
    });

    test('is found out from the next state when the answer is lost, whether it '
        'happened or not', () async {
      final s = await _setup();
      s.service.loseNextReply(RemoveChannel);
      s.client.removeChannel(site);
      await s.clock.settle();
      await s.clock.advance(reconnectFirstMs);
      expect(_act(s, site), isA<Accepted>());
      s.service.hold(RemoveChannel);
      s.client.removeChannel(release);
      await s.clock.settle();
      s.service.dropConnections();
      await s.clock.settle();
      await s.clock.advance(10 * reconnectFirstMs);
      expect(_act(s, release), _failed(Unheard.noAnswer));
      expect(
        s.service.received<RemoveChannel>().where(
          (c) => c.channelId == release,
        ),
        hasLength(1),
      );
    });

    test('ends what its bots asked and wrote there, before it goes', () async {
      final s = await _setup();
      s.service.ask(
        aRequest('request-in-site', channel: site.value, bot: vega.value),
      );
      await s.clock.settle();
      Iterable<RequestSummary> asked() =>
          s.state.requests.where((r) => r.channelId == site);
      expect(asked(), hasLength(1));
      s.client.removeChannel(site);
      await s.clock.settle();
      expect(asked(), isEmpty);
      expect(s.state.ended.last.resolution, isA<ResolutionTaskCancelled>());
    });
  });

  group('the stand-in service', () {
    for (final (about, name, botIds, reason) in [
      (
        'a name that is taken',
        'Versao',
        [pipa, iris],
        CommandRejectionKnown.nameTaken,
      ),
      ('one bot', 'abertura', [pipa], CommandRejectionKnown.invalid),
      ('a bot twice', 'abertura', [pipa, pipa], CommandRejectionKnown.invalid),
      ('no name', ' ', [pipa, iris], CommandRejectionKnown.invalid),
      (
        'a bot that is not there',
        'abertura',
        [pipa, const BotId('bot-none')],
        CommandRejectionKnown.notFound,
      ),
    ]) {
      test('refuses $about, as the contract says', () async {
        final s = await _setup();
        final reply = s.service.asks(
          MakeChannel(spaceId: theSpace, name: name, botIds: botIds),
        );
        expect(
          reply,
          isA<CommandRejected>().having((r) => r.reason, 'reason', reason),
        );
      });
    }

    test("refuses an edit that says nothing, and what is about a bot's own "
        'conversation', () async {
      final s = await _setup();
      final own = talkOf(pipa);
      for (final (command, reason) in <(Command, CommandRejection)>[
        (const EditChannel(channelId: site), CommandRejectionKnown.invalid),
        (
          EditChannel(channelId: own, name: 'pipa'),
          CommandRejectionKnown.invalid,
        ),
        (RemoveChannel(channelId: own), CommandRejectionKnown.invalid),
        (
          const RemoveChannel(channelId: ChannelId('channel-none')),
          CommandRejectionKnown.notFound,
        ),
      ]) {
        expect(
          s.service.asks(command),
          isA<CommandRejected>().having((r) => r.reason, 'reason', reason),
        );
      }
    });
  });
}
