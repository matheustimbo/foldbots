// Making a bot, choosing its folder, and the notices of folders, as the client does them with the
// stand-in service.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart';

const _projects = FolderPath('Projetos');
const _all = {MakeStep.look, MakeStep.name, MakeStep.job, MakeStep.folder};

void _fill(Setup s, {String name = 'Nuno'}) {
  s.client.openDraft();
  s.client.changeDraft((d, _) => d.copyWith(name: name, job: 'Textos'));
}

Matcher _failed(CommandRejection reason) =>
    isA<Failed>().having((f) => f.reason, 'reason', Rejected(reason));
ActStatus? _making(Setup s) => s.state.making?.status;
Iterable<Bot> _nunos(Setup s) => s.state.bots.where((b) => b.name == 'Nuno');

Future<Setup> _first(Memory kept) => setUpClient(
  seed: emptySpace,
  newBot: kept,
  five: const Five(hadBots: false),
);

void main() {
  group('a bot the owner makes', () {
    test('comes with its conversation and the folder it got', () async {
      final kept = Memory();
      final s = await _first(kept);
      _fill(s);
      expect(s.state.draft?.page, MakePage.guided);
      expect(s.client.makeBot(role: 'Escreve.'), isTrue);
      expect(s.client.makeBot(role: 'Escreve.'), isFalse); // one at a time
      expect(kept.kept, contains('Nuno'));
      await s.clock.settle();
      final making = s.state.making;
      expect(making?.status, isA<Accepted>());
      expect(making?.made?.folder?.value, 'FoldBots/textos');
      final bot = s.state.bots.single;
      expect([bot.name, bot.job, bot.role], ['Nuno', 'Textos', 'Escreve.']);
      expect(
        s.state.channels.map((c) => c.channelId),
        contains(making?.made?.channelId),
      );
      expect(s.service.received<MakeBot>(), hasLength(1));
      expect(kept.kept, isNull);
      s.client.leaveMade();
      s.client.openDraft();
      expect(s.state.draft?.page, MakePage.quick);
    });

    test('is asked for again under the same id when the answer was lost, and '
        'opens the conversation that was made', () async {
      final s = await setUpClient();
      _fill(s);
      s.service.loseNextReply(MakeBot);
      s.client.makeBot();
      await s.clock.settle();
      expect(s.state.status, ConnectionStatus.offline);
      expect(_making(s), isA<Sending>());
      await s.clock.advance(reconnectFirstMs);
      expect(_making(s), isA<Accepted>());
      expect(s.service.received<MakeBot>(), hasLength(2));
      expect(s.idsOf<MakeBot>(), 1);
      expect(_nunos(s), hasLength(1));
    });

    test('is asked for again, the same, by an app that started again '
        'meanwhile', () async {
      final kept = Memory();
      final s = await setUpClient(newBot: kept);
      _fill(s);
      s.service.hold(MakeBot);
      s.client.makeBot(role: 'Escreve.');
      await s.clock.settle();
      s.client.stop();
      s.service.letGo();
      await s.load();
      expect(_making(s), isA<Accepted>());
      final [first, second] = [
        for (final c in s.service.commands)
          if (c.command is MakeBot) c.toJson(),
      ];
      expect(second, first);
      expect(_nunos(s), hasLength(1));
      expect(kept.kept, isNull);
    });

    for (final (reason, problem, botId) in [
      (CommandRejectionKnown.nameTaken, null, bento),
      (CommandRejectionKnown.computerFull, null, null),
      (CommandRejectionKnown.computerUnreachable, null, null),
      (
        CommandRejectionKnown.folderRefused,
        FolderProblemKnown.takenByBot,
        bento,
      ),
    ]) {
      test('is not made when the service says ${reason.name}, and what was '
          'filled in stays', () async {
        final kept = Memory();
        final s = await setUpClient(newBot: kept);
        _fill(s);
        s.service.refuseNext(reason, MakeBot, problem, botId);
        s.client.makeBot();
        await s.clock.settle();
        expect(
          _making(s),
          isA<Failed>()
              .having((f) => f.reason, 'reason', Rejected(reason))
              .having((f) => f.folderProblem, 'folderProblem', problem)
              .having((f) => f.botId, 'botId', botId),
        );
        expect(s.state.draft?.name, 'Nuno');
        expect(kept.kept, contains('Nuno'));
        // The next try is another command.
        expect(s.client.makeBot(), isTrue);
        await s.clock.settle();
        expect(s.idsOf<MakeBot>(), 2);
        expect(_making(s), isA<Accepted>());
      });
    }

    test('stays filled in for an app that starts again, and is gone when the '
        'owner begins again', () async {
      final kept = Memory();
      final s = await _first(kept);
      s.client.openDraft();
      expect(kept.kept, isNull); // nothing of the owner's yet
      expect(s.client.leaveDraft(), isFalse);
      _fill(s);
      expect(s.client.leaveDraft(), isTrue);
      await s.load();
      final draft = s.state.draft;
      expect(draft?.page, MakePage.guided);
      expect([draft?.name, draft?.job], ['Nuno', 'Textos']);
      s.client.dropDraft();
      expect(kept.kept, isNull);
    });

    test('starts to work like the bot made last, unless the owner chose '
        'first', () async {
      final s = await setUpClient();
      _fill(s);
      s.client.changeDraft(
        (d, _) => d.copyWith(
          work: (
            strength: StrengthKnown.fastest,
            acts: d.work.acts,
            publishes: PublishesKnown.asksAlways,
          ),
        ),
      );
      s.client.makeBot();
      await s.clock.settle();
      s.client.leaveMade();
      s.client.openDraft();
      await s.clock.settle();
      expect(s.state.draft?.work, (
        strength: StrengthKnown.fastest,
        acts: ActsKnown.directly,
        publishes: PublishesKnown.asksAlways,
      ));
      expect(s.state.draft?.folder, isA<FreshPick>());
      expect(s.state.draft?.touched, isFalse);
      expect(s.state.draft?.follows, isNull);
      s.client.dropDraft();
      s.client.openDraft();
      s.client.changeDraft(
        (d, _) => d.copyWith(
          work: (
            strength: d.work.strength,
            acts: d.work.acts,
            publishes: PublishesKnown.asksAlways,
          ),
        ),
      );
      await s.clock.settle();
      expect(s.state.draft?.work.strength, StrengthKnown.strongest);
      expect(s.state.draft?.work.publishes, PublishesKnown.asksAlways);
      expect(s.service.received<ReadBotSettings>(), isNotEmpty);
    });

    test('goes with what was filled in when the device is shut out', () async {
      final kept = Memory();
      final s = await setUpClient(newBot: kept);
      _fill(s);
      s.service.dropConnections('deviceRemoved');
      await s.clock.settle();
      expect(s.state.draft, isNull);
      expect(kept.kept, isNull);
    });
  });

  group('a bot that is there is never told as not made', () {
    /// One was asked for and never answered, and the space has the bot of the draft.
    Future<(Memory, Seed)> asked({String job = 'Textos'}) async {
      final kept = Memory();
      final s = await setUpClient(newBot: kept);
      _fill(s);
      s.service.hold(MakeBot);
      s.client.makeBot();
      await s.clock.settle();
      s.client.stop();
      final seed = (
        bots: [
          aBot('bot-nuno', name: 'Nuno', job: job, look: s.state.draft!.look),
        ],
        channels: [
          aChannel('talk-nuno', bots: ['bot-nuno']),
        ],
        messages: const <Message>[],
        requests: const <BotRequest>[],
        away: null,
        devices: null,
      );
      return (kept, seed);
    }

    test('by a service that went back to version 4, which cannot be '
        'asked', () async {
      final (kept, seed) = await asked();
      final s = await setUpClient(newBot: kept, seed: seed, version: 4);
      expect(s.service.received<MakeBot>(), isEmpty);
      expect(s.state.draft, isNull);
      expect(_making(s), isA<Accepted>());
      expect(s.state.making?.made, (
        botId: const BotId('bot-nuno'),
        channelId: const ChannelId('talk-nuno'),
        folder: null,
      ));
      expect(kept.kept, isNull);
    });

    test('by one that forgot the command, and finds the name taken by that '
        'very bot', () async {
      final (kept, seed) = await asked();
      final s = await setUpClient(newBot: kept, seed: seed);
      expect(s.service.received<MakeBot>(), hasLength(1));
      expect(_making(s), isA<Accepted>());
      expect(s.state.making?.made?.botId.value, 'bot-nuno');
    });

    test('but another bot of that name is not it', () async {
      final (kept, seed) = await asked(job: 'Contas');
      final s = await setUpClient(newBot: kept, seed: seed);
      expect(_making(s), _failed(CommandRejectionKnown.nameTaken));
    });
  });

  group('a service that offers less', () {
    bool isOf5(CommandEnvelope c) => switch (c.command) {
      ReadFolders() ||
      MakeBot() ||
      ReadBotSettings() ||
      NoticeBots() ||
      ReadFolderNotices() ||
      ReadRemovedBotNotices() ||
      ReadRemovedBots() => true,
      _ => false,
    };

    for (final (which, version) in [
      ('of version 4', 4),
      ('of version 5 that lists nothing', 5),
    ]) {
      test(
        '$which: no command of version 5 leaves, and the rest works',
        () async {
          final s = await setUpClient(
            version: version,
            five: const Five(abilities: []),
          );
          _fill(s);
          s.client.makeBot();
          s.client.showFolder(homeFolder);
          s.client.showNotices(bento);
          await s.clock.settle();
          expect(s.state.status, ConnectionStatus.live);
          expect(s.state.draft, isNull);
          expect(s.state.making, isNull);
          expect(s.service.commands.where(isOf5), isEmpty);
          s.client.postMessage(bentoTalk, 'oi');
          await s.clock.settle();
          expect(s.service.received<PostMessage>(), hasLength(1));
        },
      );
    }

    test('came to offer less while the answer was lost: the command does not '
        'go, and the page says so', () async {
      final kept = Memory();
      final first = await setUpClient(newBot: kept);
      _fill(first);
      first.service.hold(MakeBot);
      first.client.makeBot();
      await first.clock.settle();
      first.client.stop();
      final s = await setUpClient(newBot: kept, version: 4);
      expect(s.service.received<MakeBot>(), isEmpty);
      expect(_making(s), _failed(CommandRejectionKnown.notOffered));
      expect(s.state.status, ConnectionStatus.live);
    });

    test('came to offer less while the answer was lost, and gives the kept '
        'answer: the bot was made', () async {
      final s = await setUpClient();
      _fill(s);
      s.service.loseNextReply(MakeBot);
      s.client.makeBot();
      await s.clock.settle();
      s.service.offer([]);
      await s.clock.advance(reconnectFirstMs);
      expect(_nunos(s), hasLength(1));
      expect(_making(s), isA<Accepted>());
      expect(s.service.received<MakeBot>(), hasLength(2));
      expect(s.idsOf<MakeBot>(), 1);
    });

    test('came to offer less before it was asked: it is the service that says '
        'no', () async {
      final s = await setUpClient();
      _fill(s);
      s.service.dropConnections();
      s.client.makeBot();
      s.service.offer([]);
      await s.clock.advance(reconnectFirstMs);
      expect(s.service.received<MakeBot>(), hasLength(1));
      expect(_making(s), _failed(CommandRejectionKnown.notOffered));
    });

    test('knows an ability of a later version for none of its own', () async {
      final s = await setUpClient(
        five: const Five(
          abilities: [AbilityKnown.makeBots, AbilityUnknown('x-later')],
        ),
      );
      expect(s.state.abilities, {AbilityKnown.makeBots});
    });
  });

  group('the folders', () {
    final many = Five(
      moreFolders: [
        for (var i = 0; i < 200; i++) 'Projetos/obra ${'$i'.padLeft(3, '0')}',
      ],
    );
    Set<String>? names(Setup s) =>
        s.state.folders[_projects]?.folders.map((f) => f.name.value).toSet();

    /// Until the first page of the list is there, and the second one on its way.
    Future<void> firstPage(Setup s) async {
      for (var i = 0; i < 50 && s.state.folders[_projects] == null; i++) {
        await null;
      }
      expect(s.state.folders[_projects]?.more, isTrue);
    }

    void isWhole(Setup s) {
      expect(s.state.folders[_projects]?.more, isFalse);
      expect(s.state.folders[_projects]?.failed, isNull);
      expect(names(s), hasLength(205));
      expect(s.state.folders[_projects]?.folders, hasLength(205));
    }

    test('are read a page after another, and again when the page opens '
        'again', () async {
      final s = await setUpClient(five: many);
      final release = s.client.showFolder(_projects);
      await s.clock.settle();
      isWhole(s);
      expect(s.service.received<ReadFolders>().map((c) => c.after == null), [
        true,
        false,
        false,
      ]);
      release();
      s.client.forgetFolders();
      expect(s.state.folders, isEmpty);
      s.client.showFolder(homeFolder);
      await s.clock.settle();
      expect(
        s.state.folders[homeFolder]?.folders.map((f) => f.name.value).take(2),
        ['FoldBots', 'Documentos'],
      );
    });

    test('of a list that was forgotten are not taken for the list, when a page '
        'of it comes late', () async {
      final s = await setUpClient(five: many);
      s.client.showFolder(_projects);
      await firstPage(s);
      s.client.forgetFolders();
      await s.clock.settle();
      isWhole(s);
      expect(
        s.service.received<ReadFolders>().where((c) => c.after == null),
        hasLength(2),
      );
    });

    test('of a list that was forgotten say nothing of the new one, when a page '
        'of it is refused late', () async {
      final s = await setUpClient(five: many);
      s.client.showFolder(_projects);
      await firstPage(s);
      s.service.refuseNext(
        CommandRejectionKnown.computerUnreachable,
        ReadFolders,
      );
      s.client.forgetFolders();
      await s.clock.settle();
      isWhole(s);
    });

    test('say why one was not read, once, until they are asked for '
        'again', () async {
      final s = await setUpClient();
      s.service.loseComputer(away: true);
      s.client.showFolder(homeFolder);
      await s.clock.settle();
      expect(
        s.state.folders[homeFolder]?.failed,
        _failed(CommandRejectionKnown.computerUnreachable),
      );
      expect(s.state.computerAway, isTrue);
      expect(s.service.received<ReadFolders>(), hasLength(1));
      s.service.loseComputer(away: false);
      s.client.forgetFolders();
      await s.clock.settle();
      expect(s.state.folders[homeFolder], isNotNull);
      expect(s.state.folders[homeFolder]?.failed, isNull);
    });
  });

  group('a refusal on the page of the first bot', () {
    for (final (reason, at) in [
      (CommandRejectionKnown.nameTaken, MakeStep.name),
      (CommandRejectionKnown.folderRefused, MakeStep.folder),
      (CommandRejectionKnown.computerFull, MakeStep.rest),
    ]) {
      test(
        '${reason.name} opens the question it is about: ${at.name}',
        () async {
          final s = await _first(Memory());
          _fill(s);
          s.client.changeDraft(
            (d, _) => d.copyWith(answered: _all, at: MakeStep.rest),
          );
          s.service.refuseNext(reason, MakeBot);
          s.client.makeBot();
          await s.clock.settle();
          expect(_making(s), _failed(reason));
          expect(s.state.draft?.at, at);
          expect(s.state.draft?.answered, _all);
        },
      );
    }
  });

  group('the notices of folders', () {
    FolderNotice notice(
      String id,
      String folder,
      String at, [
      ClientId by = const ClientId('client-blue'),
    ]) => FolderNotice(
      noticeId: FolderNoticeId(id),
      clientId: by,
      deviceName: 'Blue phone',
      folderName: FolderName(folder),
      at: Timestamp(at),
      waiting: 0,
    );
    final n1 = notice('n1', 'festa', '2026-12-21T14:20:00Z');
    final n2 = notice('n2', 'contas', '2026-12-21T14:00:00Z');
    final n3 = notice('n3', 'fotos', '2026-12-21T16:00:00Z');
    Future<Setup> having(Map<BotId, List<FolderNotice>> notices) =>
        setUpClient(five: Five(notices: notices));
    List<String> idsIn(Iterable<HeldNotice> held) => [
      for (final h in held) h.notice.noticeId.value,
    ];

    /// The queue, a device by its name.
    List<Object> queue(Setup s) => [
      for (final each in noticeQueue(s.state))
        switch (each) {
          DeviceNotice(:final device) => device.name,
          FolderNotices(:final held) => idsIn(held),
          UpdateBegunNotice() || UpdateEndedNotice() => 'an update',
          RoutineWrittenNotice() => 'a routine',
        },
    ];

    test('come one for each bot, the oldest first, and those that wait when '
        'they are looked at', () async {
      final s = await having({
        bento: [n1, n3],
        coral: [n2],
      });
      expect(
        [
          for (final h in folderNotices(s.state))
            (h.notice.noticeId.value, h.notice.waiting, h.behind),
        ],
        [('n2', 0, null), ('n1', 1, null)],
      );
      s.client.showNotices(bento);
      await s.clock.settle();
      expect(folderNotices(s.state)[1].behind?.map((n) => n.folderName.value), [
        'fotos',
      ]);
    });

    test('are dismissed by the bot and the notice that was shown, all of one '
        'device at once', () async {
      final s = await having({
        bento: [n1, n3],
        coral: [n2],
      });
      final first = noticeQueue(s.state).first as FolderNotices;
      s.client.noticeBots(first.held);
      expect(noticeQueue(s.state), isEmpty); // on its way
      await s.clock.settle();
      expect(s.service.received<NoticeBots>().map((c) => c.toJson()), [
        {
          'type': 'noticeBots',
          'notices': [
            {'botId': coral.value, 'noticeId': 'n2'},
            {'botId': bento.value, 'noticeId': 'n1'},
          ],
        },
      ]);
      // The one that waited is shown now.
      expect(idsIn(folderNotices(s.state)), ['n3']);
    });

    test('this device left are not its own to dismiss: it shows one only while '
        'others wait behind it', () async {
      final s = await having({
        bento: [notice('n1', 'festa', '2026-12-21T14:20:00Z', thisClient), n3],
        coral: [notice('n2', 'contas', '2026-12-21T14:00:00Z', thisClient)],
      });
      final only = noticeQueue(s.state).single as FolderNotices;
      expect(only.own, isTrue);
      expect(idsIn(only.held), ['n1']);
    });

    test('this device left lead to what another did after them, once they are '
        'read', () async {
      final s = await having({
        bento: [
          notice('n1', 'festa', '2026-12-21T14:20:00Z', thisClient),
          notice('n2', 'fotos', '2026-12-21T15:00:00Z', thisClient),
          n3,
        ],
      });
      List<String> others() =>
          idsIn(ofAnother(folderNotices(s.state), s.state.clientId));
      expect(others(), isEmpty);
      s.client.showNotices(bento);
      await s.clock.settle();
      expect(others(), ['n3']);
    });

    test("never hold back a device that came in, which can be the owner's only "
        'alarm', () async {
      final s = await having({
        bento: [notice('n1', 'festa', '2020-01-01T10:00:00Z')],
      });
      s.service.letIn('New phone');
      await s.clock.settle();
      expect(queue(s), [
        'New phone',
        ['n1'],
      ]);
    });

    test('this device cannot dismiss stand behind all that it can', () async {
      final s = await having({
        bento: [
          notice('n1', 'festa', '2020-01-01T10:00:00Z', thisClient),
          notice('n2', 'fotos', '2020-01-02T10:00:00Z'),
        ],
        coral: [notice('n3', 'contas', '2020-01-03T10:00:00Z')],
      });
      s.service.letIn('New phone');
      await s.clock.settle();
      expect(queue(s), [
        'New phone',
        ['n3'],
        ['n1'],
      ]);
    });

    test('of removed bots come too, page after page, for bots removed long '
        'ago', () async {
      final ids = 'abcdefg'.split('');
      final s = await setUpClient(
        five: Five(
          removedBots: [
            for (final id in ids)
              RemovedBot(
                botId: BotId(id),
                name: id,
                look: firstLook,
                spaceId: theSpace,
                channelId: ChannelId('channel-$id'),
                removedAt: const Timestamp('2026-12-20T10:00:00Z'),
                lastMessage: null,
              ),
          ],
          notices: {
            for (final (i, id) in ids.indexed)
              BotId(id): [notice('n-$id', id, '2026-12-0${i + 1}T10:00:00Z')],
          },
        ),
      );
      expect(
        [
          for (final h in folderNotices(s.state))
            (h.bot.botId.value, h.removed),
        ],
        [for (final id in ids) (id, true)],
      );
      expect(s.service.received<ReadRemovedBotNotices>(), hasLength(2));
    });

    test('stay when the bot is removed, and go when they are dismissed '
        'there', () async {
      final s = await having({
        bento: [n1],
      });
      s.service.removeBot(bento);
      await s.clock.settle();
      final held = folderNotices(s.state).single;
      expect(held.removed, isTrue);
      expect(held.notice.noticeId.value, 'n1');
      expect(s.state.channels.where((c) => c.botIds.contains(bento)), isEmpty);
      s.client.noticeBots([held]);
      await s.clock.settle();
      expect(folderNotices(s.state), isEmpty);
    });
  });
}
