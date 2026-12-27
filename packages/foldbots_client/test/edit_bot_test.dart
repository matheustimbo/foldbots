// Editing, pausing and removing a bot, as the client does them with the stand-in service.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart';

const _notes = 'Documentos/Textos novos';

/// The busy space, with [over] on Íris.
Future<Setup> _setup({
  List<Ability> abilities = botAbilities,
  int version = 5,
  Map<String, Object?> over = const {},
}) {
  final busy = busySpace();
  return setUpClient(
    seed: (
      bots: [for (final b in busy.bots) b.botId == iris ? botWith(b, over) : b],
      channels: busy.channels,
      messages: busy.messages,
      requests: busy.requests,
      away: busy.away,
      devices: busy.devices,
    ),
    version: version,
    five: Five(abilities: abilities, folders: const {iris: irisFolder}),
  );
}

extension on Setup {
  Bot? bot(BotId id) => botById(state, id);

  /// The page of the bot is open, and how it works was read.
  Future<void> edit(BotId id) async {
    client.openEdit(id);
    await clock.settle();
  }

  void change(BotChanges changes) => client.changeEdit((_, _) => changes);
  ActStatus? saving(BotId id) => state.savings[id]?.status;

  /// What the page has to save.
  BotChanges get changed => switch (state.edit) {
    null => const BotChanges(),
    final edit => changesOf(state, edit),
  };
  List<Wrong> get wrongs => wrongInEdit(state, state.edit!);
  List<Object?> get edits => [
    for (final c in service.received<EditBot>()) c.toJson(),
  ];
}

const _fastest = BotChanges(strength: StrengthKnown.fastest);
BotChanges _place(String path) =>
    BotChanges(folder: PlacePick(FolderPath(path), isNew: true));

Set<BotPart> _parts(BotChanges c) => {
  if (c.look != null) BotPart.look,
  if (c.name != null) BotPart.name,
  if (c.job != null) BotPart.job,
  if (c.folder != null) BotPart.folder,
  if (c.strength != null) BotPart.strength,
  if (c.acts != null) BotPart.acts,
  if (c.publishes != null) BotPart.publishes,
};

const _refusedFor = Rejected.new;
Matcher _failed(Reason reason) =>
    isA<Failed>().having((f) => f.reason, 'reason', reason);

void main() {
  group('a bot the owner changes', () {
    test('sends only what changed, in one command, and is as the service '
        'says', () async {
      final s = await _setup();
      await s.edit(iris);
      final read = s.state.settings[iris];
      expect(read?.settings?.folder.value, irisFolder);
      expect(read?.settings?.acts, ActsKnown.directly);
      expect(read?.isStale, isFalse);
      s.change(
        const BotChanges(
          job: 'Revisão final ',
          strength: StrengthKnown.fastest,
          name: 'Íris',
        ),
      );
      expect(s.client.saveEdit(), isTrue);
      expect(s.client.saveEdit(), isFalse); // one at a time
      await s.clock.settle();
      expect(s.edits, [
        {
          'type': 'editBot',
          'botId': iris.value,
          'job': 'Revisão final',
          'strength': 'fastest',
        },
      ]);
      expect(s.saving(iris), isA<Accepted>());
      expect(s.state.edit, isNull);
      expect(s.bot(iris)?.job, 'Revisão final');
      await s.edit(iris);
      expect(s.state.settings[iris]?.settings?.strength, StrengthKnown.fastest);
    });

    test('is read again each time its page opens, for no event says what '
        'another device changed in how it works', () async {
      final s = await _setup();
      await s.edit(iris);
      s.client.leaveEdit();
      expect(s.service.received<ReadBotSettings>(), hasLength(1));
      await s.edit(iris);
      expect(s.service.received<ReadBotSettings>(), hasLength(2));
      expect(s.state.settings[iris]?.isStale, isFalse);
    });

    test('is read for as long as a screen shows how it works, once, and with '
        'no page that edits it', () async {
      final s = await _setup();
      expect(s.state.settings[iris]?.settings, isNull);
      final release = s.client.showSettings(iris);
      await s.clock.settle();
      expect(s.state.settings[iris]?.settings?.folder, isNotNull);
      expect(s.state.edit, isNull);
      release();
      s.client.showSettings(iris)();
      await s.clock.settle();
      expect(s.service.received<ReadBotSettings>(), hasLength(1));
    });

    test('is not at work while it waits for the limit of the account to '
        'pass', () {
      Bot at(BotActivity activity) => aBot('x', activity: activity);
      expect(isAtWork(at(BotActivityKnown.rateLimited)), isFalse);
      expect(waitsIn(at(BotActivityKnown.rateLimited), _fastest), isNull);
      expect(isAtWork(at(BotActivityKnown.asking)), isTrue);
    });

    test('is not changed by what was put back as it was, nor by a space at the '
        'end of its name', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(const BotChanges(name: 'Íris Maria', acts: ActsKnown.asksFirst));
      expect(_parts(s.changed), {BotPart.name, BotPart.acts});
      s.change(const BotChanges(name: 'Íris ', acts: ActsKnown.directly));
      expect(s.changed.isEmpty, isTrue);
      // The field keeps it: more may follow.
      expect(s.state.edit?.changes.name, 'Íris ');
      expect(s.client.saveEdit(), isFalse);
    });

    test('follows another device in what the owner did not touch', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(const BotChanges(job: 'Final'));
      s.change(const BotChanges(name: 'Íris M'));
      s.change(const BotChanges(name: 'Íris'));
      s.service.emit(BotChanged(bot: botWith(s.bot(iris)!, {'name': 'Iara'})));
      await s.clock.settle();
      final edited = editedOf(s.state, s.state.edit!);
      expect([edited?.name, edited?.job], ['Iara', 'Final']);
      expect(_parts(s.changed), {BotPart.job});
    });

    test('keeps folder, strength and how it acts until it stops, and changes '
        'the rest at once', () async {
      final s = await _setup();
      await s.edit(vega);
      expect(isAtWork(s.bot(vega)!), isTrue);
      s.change(
        const BotChanges(name: 'Vera', publishes: PublishesKnown.asksAlways),
      );
      expect(waitsIn(s.bot(vega)!, s.changed), isNull);
      s.client.saveEdit();
      await s.clock.settle();
      expect(s.bot(vega)?.name, 'Vera');
      await s.edit(vega);
      for (final (change, part) in [
        (_place('Projetos/outra'), BotPart.folder),
        (_fastest, BotPart.strength),
        (const BotChanges(acts: ActsKnown.asksFirst), BotPart.acts),
      ]) {
        s.client.dropEdit();
        s.change(change);
        expect(waitsIn(s.bot(vega)!, s.changed), part);
        expect(s.client.saveEdit(), isFalse);
      }
      expect(s.edits, hasLength(1));
      s.client.setPaused(vega, paused: true);
      await s.clock.settle();
      expect(waitsIn(s.bot(vega)!, s.changed), isNull);
    });

    test('is kept as it was filled in when the service refuses, with the word '
        'it said', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(_place(_notes));
      s.service.loseComputer(away: true);
      s.client.saveEdit();
      await s.clock.settle();
      expect(
        s.saving(iris),
        _failed(_refusedFor(CommandRejectionKnown.computerUnreachable)),
      );
      expect(s.state.edit?.changes.folder?.path.value, _notes);
      expect(s.state.settings[iris]?.settings?.folder.value, irisFolder);
      s.service.loseComputer(away: false);
      s.client.saveEdit();
      await s.clock.settle();
      expect(s.saving(iris), isA<Accepted>());
      // It began to work between the owner's look and the service's.
      await s.edit(iris);
      s.change(_fastest);
      s.service.refuseNext(CommandRejectionKnown.botWorking, EditBot);
      s.client.saveEdit();
      await s.clock.settle();
      expect(
        s.saving(iris),
        _failed(_refusedFor(CommandRejectionKnown.botWorking)),
      );
      expect(s.bot(iris)?.name, 'Íris');
    });

    test('that has no folder works again in another, or once its own is '
        'back', () async {
      final s = await _setup();
      s.service.loseFolder(iris);
      await s.edit(iris);
      expect(isWithoutFolder(s.bot(iris)!), isTrue);
      s.change(_place(_notes));
      s.client.saveEdit();
      await s.clock.settle();
      expect(isWithoutFolder(s.bot(iris)!), isFalse);
      s.service.loseFolder(iris);
      await s.clock.settle();
      expect(isWithoutFolder(s.bot(iris)!), isTrue);
      s.service.loseFolder(iris, gone: false);
      await s.clock.settle();
      expect(isWithoutFolder(s.bot(iris)!), isFalse);
    });

    test('is stopped by a name that is taken, and not by its own', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(const BotChanges(name: 'bento'));
      expect((s.wrongs.single as WrongTaken).holder, (
        by: HolderKind.bot,
        name: 'Bento',
      ));
      s.change(const BotChanges(name: 'ÍRIS'));
      expect(s.wrongs, isEmpty);
      s.change(const BotChanges(name: ' ', job: ''));
      expect(s.wrongs, everyElement(isA<WrongMissing>()));
      expect(s.wrongs.map((w) => w.field), [BotField.name, BotField.job]);
      expect(s.client.saveEdit(), isFalse);
    });

    for (final isApplied in [true, false]) {
      test('whose answer was lost is not sent again: the next reads say it was '
          '${isApplied ? '' : 'not '}saved', () async {
        final s = await _setup();
        await s.edit(iris);
        s.change(_fastest);
        isApplied ? s.service.loseNextReply(EditBot) : s.service.hold(EditBot);
        s.client.saveEdit();
        await s.clock.settle();
        if (!isApplied) s.service.dropConnections();
        await s.clock.settle();
        expect(s.state.status, ConnectionStatus.offline);
        expect(s.saving(iris), isA<Unsure>());
        await s.clock.advance(reconnectFirstMs);
        expect(s.saving(iris), isApplied ? isA<Accepted>() : isA<Unsure>());
        await s.clock.advance(lostAnswerMs);
        expect(
          s.saving(iris),
          isApplied ? isA<Accepted>() : _failed(Unheard.noAnswer),
        );
        expect(s.state.edit == null, isApplied);
        expect(s.edits, hasLength(1));
      });
    }

    test('being saved keeps no other bot from being changed and '
        'saved', () async {
      final s = await _setup();
      await s.edit(iris);
      s.service.hold(EditBot);
      s.change(const BotChanges(job: 'Final'));
      s.client.saveEdit();
      s.client.leaveEdit();
      await s.edit(kiko);
      s.change(const BotChanges(job: 'Capas').over(_place('Projetos/outra')));
      expect(_parts(s.changed), {BotPart.job, BotPart.folder});
      s.client.keepPart(BotPart.folder);
      expect(_parts(s.changed), {BotPart.job});
      s.client.dropEdit();
      expect(s.changed.isEmpty, isTrue);
      s.change(const BotChanges(job: 'Capas'));
      expect(s.client.saveEdit(), isTrue);
      s.client.leaveEdit();
      // The page of one that is being saved shows what was asked for, and holds it.
      await s.edit(iris);
      expect(s.changed.job, 'Final');
      s.change(const BotChanges(job: 'Outra'));
      s.client.dropEdit();
      expect(s.changed.job, 'Final');
      expect(s.client.saveEdit(), isFalse);
      s.service.letGo();
      await s.clock.settle();
      expect([s.bot(iris)?.job, s.bot(kiko)?.job], ['Final', 'Capas']);
      expect(s.saving(iris), isA<Accepted>());
      expect(s.saving(kiko), isA<Accepted>());
    });

    test('takes the rest at once when a folder was chosen before it began to '
        'work, and the folder once it stops', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(
        const BotChanges(
          strength: StrengthKnown.fastest,
          acts: ActsKnown.asksFirst,
          name: 'Iara',
          publishes: PublishesKnown.asksAlways,
        ).over(_place('Projetos/outra')),
      );
      void now(BotActivityKnown activity) =>
          s.service.emit(BotActivityChanged(botId: iris, activity: activity));
      now(BotActivityKnown.working);
      await s.clock.settle();
      expect(s.client.saveEdit(), isTrue);
      await s.clock.settle();
      expect(s.edits, [
        {
          'type': 'editBot',
          'botId': iris.value,
          'name': 'Iara',
          'publishes': 'asksAlways',
        },
      ]);
      expect(s.saving(iris), isA<Accepted>());
      s.client.heardSaving(iris);
      expect(_parts(s.changed), {
        BotPart.acts,
        BotPart.folder,
        BotPart.strength,
      });
      s.client.keepPart(BotPart.acts);
      now(BotActivityKnown.idle);
      await s.clock.settle();
      expect(s.client.saveEdit(), isTrue);
      await s.clock.settle();
      expect(s.edits.last, {
        'type': 'editBot',
        'botId': iris.value,
        'strength': 'fastest',
        'folder': {'kind': 'make', 'path': 'Projetos/outra'},
      });
      expect(s.state.edit, isNull);
    });

    for (final (which, change) in [
      ('the folder', _place(_notes)),
      ('the name', const BotChanges(name: 'Iara')),
    ]) {
      test('whose answer was lost, with the computer still at it, is found '
          'saved when the change arrives: $which', () async {
        final s = await _setup();
        await s.edit(iris);
        s.change(change);
        s.service.hold(EditBot);
        s.client.saveEdit();
        await s.clock.settle();
        s.service.dropConnections();
        await s.clock.advance(reconnectFirstMs + 10000);
        expect(s.state.status, ConnectionStatus.live);
        expect(s.saving(iris), isA<Unsure>());
        expect(s.client.saveEdit(), isFalse);
        s.client.leaveEdit();
        s.service.letGo();
        await s.clock.advance(lostAnswerMs);
        expect(s.saving(iris), isA<Accepted>());
        expect(s.edits, hasLength(1));
      });
    }

    test('whose answer was lost is not said to have changed or not when the '
        'service no longer tells how it works', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(_fastest);
      s.service.hold(EditBot);
      s.client.saveEdit();
      await s.clock.settle();
      s.service.offer([]);
      s.service.dropConnections();
      await s.clock.advance(reconnectFirstMs);
      expect(s.saving(iris), isA<Unsure>());
      await s.clock.advance(lostAnswerMs);
      expect(s.saving(iris), _failed(Unheard.neverKnown));
    });

    test('loses what was not saved when the owner leaves, and says '
        'so', () async {
      final s = await _setup();
      await s.edit(iris);
      expect(s.client.leaveEdit(), isFalse);
      await s.edit(iris);
      s.change(const BotChanges(name: 'Iara'));
      expect(s.client.leaveEdit(), isTrue);
      expect(s.state.edit, isNull);
    });

    test('is gone from the page when another device removes it', () async {
      final s = await _setup();
      await s.edit(iris);
      s.change(const BotChanges(name: 'Iara'));
      s.service.removeBot(iris);
      await s.clock.settle();
      expect(s.state.edit, isNull);
      expect(s.client.saveEdit(), isFalse);
    });
  });

  group('a pause', () {
    test('holds what is written until it ends', () async {
      final s = await _setup();
      s.client.setPaused(coral, paused: true);
      s.client.setPaused(coral, paused: true);
      await s.clock.settle();
      expect(s.service.received<PauseBot>(), hasLength(1));
      expect(s.bot(coral)?.paused, isTrue);
      expect(s.state.pauses[coral]?.status, isA<Accepted>());
      s.client.heardPause(coral);
      expect(s.state.pauses, isEmpty);
      s.client.postMessage(coralTalk, 'Depois, a capa.');
      await s.clock.settle();
      expect(s.service.texts(coralTalk).last, 'Depois, a capa.');
      expect(s.state.outgoing.where((o) => o.status is Failed), isEmpty);
      s.client.setPaused(coral, paused: false);
      await s.clock.settle();
      expect(s.bot(coral)?.paused, isNot(true));
    });

    test('ends what the bot asked', () async {
      final s = await _setup();
      Iterable<RequestSummary> asked() =>
          s.state.requests.where((r) => r.botId == vega);
      expect(asked(), hasLength(1));
      s.client.setPaused(vega, paused: true);
      await s.clock.settle();
      expect(asked(), isEmpty);
    });

    test('without a connection fails at once, and is not sent later', () async {
      final s = await _setup();
      s.service.dropConnections();
      s.client.setPaused(coral, paused: true);
      expect(s.state.pauses[coral]?.status, _failed(Unheard.noAnswer));
      await s.clock.advance(reconnectFirstMs);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.service.received<PauseBot>(), isEmpty);
    });

    for (final isApplied in [true, false]) {
      test('whose answer was lost is told by the next state (applied: '
          '$isApplied)', () async {
        final s = await _setup();
        ActStatus? pause() => s.state.pauses[coral]?.status;
        isApplied
            ? s.service.loseNextReply(PauseBot)
            : s.service.hold(PauseBot);
        s.client.setPaused(coral, paused: true);
        await s.clock.settle();
        if (!isApplied) s.service.dropConnections();
        await s.clock.advance(reconnectFirstMs);
        expect(pause(), isApplied ? isA<Accepted>() : isA<Unsure>());
        await s.clock.advance(lostAnswerMs);
        expect(pause(), isApplied ? isA<Accepted>() : isA<Failed>());
        expect(s.service.received<PauseBot>(), hasLength(1));
      });
    }

    test(
      'with the most messages waiting gives the text back, and takes it as a '
      'new one once the bot is back',
      () async {
        final s = await _setup();
        final talk = talkOf(duna);
        List<Outgoing> failed() => [
          for (final o in s.state.outgoing)
            if (o.status is Failed) o,
        ];
        s.service.setPaused(duna, paused: true);
        s.service.fillQueue(duna, waitingMax - 1);
        s.client.postMessage(talk, 'A última que cabe.');
        await s.clock.settle();
        expect(s.state.waitingFull, isEmpty);
        s.client.postMessage(talk, 'E as legendas?');
        await s.clock.settle();
        expect(
          failed().single.status,
          _failed(_refusedFor(CommandRejectionKnown.waitingFull)),
        );
        expect(s.state.waitingFull, {talk});
        expect(s.client.takeBack(failed().single.textId), 'E as legendas?');
        expect(failed(), isEmpty);
        s.client.setPaused(duna, paused: false);
        await s.clock.settle();
        expect(s.state.waitingFull, isEmpty);
        s.client.postMessage(talk, 'E as legendas?');
        await s.clock.settle();
        expect(failed(), isEmpty);
        expect(s.service.texts(talk).last, 'E as legendas?');
      },
    );
  });

  test('a computer that is back has room again for what a bot is sent, also '
      'once it is away anew', () async {
    final s = await _setup();
    final talk = talkOf(duna);
    s.service.loseComputer(away: true);
    s.service.fillQueue(duna, waitingMax);
    s.client.postMessage(talk, 'E as legendas?');
    await s.clock.settle();
    expect(s.state.waitingFull, {talk});
    s.service.loseComputer(away: false);
    await s.clock.settle();
    expect(s.state.waitingFull, isEmpty);
  });

  group('a bot that was removed', () {
    test(
      'leaves its conversation to be read, its name to be used again, and no '
      'place taken',
      () async {
        final s = await _setup();
        final talk = talkOf(iris);
        s.client.show(talk);
        await s.clock.settle();
        final before = s.state.bots.length;
        s.client.removeBot(iris);
        s.client.removeBot(iris);
        await s.clock.settle();
        expect(s.service.received<RemoveBot>(), hasLength(1));
        expect(s.bot(iris), isNull);
        expect(s.state.bots, hasLength(before - 1));
        expect(s.state.botRemovals[iris], isA<Accepted>());
        expect(removedIn(s.state, talk)?.name, 'Íris');
        expect(channelById(s.state, talk), isNull);
        s.client.heardRemoval(iris);
        expect(s.state.botRemovals, isEmpty);
        s.client.openEdit(coral);
        s.change(const BotChanges(name: 'Íris'));
        expect(s.wrongs, isEmpty);
      },
    );

    test('stops what it was doing, and leaves its channels', () async {
      final s = await _setup();
      final talk = talkOf(vega);
      s.client.show(talk);
      await s.clock.settle();
      int asked() => s.state.requests.where((r) => r.botId == vega).length;
      int inChannels() => s.state.channels
          .where((c) => c.name != null && c.botIds.contains(vega))
          .length;
      expect([asked(), inChannels()], [1, 1]);
      s.service.begin(talk, vega);
      s.service.removeBot(vega);
      await s.clock.settle();
      expect([asked(), inChannels()], [0, 0]);
      final last = s.state.histories[talk]!.messages.last;
      expect(last.state, MessageStateKnown.failed);
      expect(last.failure, FailureReasonKnown.stopped);
      expect(last.text, '');
    });

    test('is read again after its conversation was opened anew', () async {
      final s = await _setup();
      s.service.removeBot(iris);
      await s.clock.settle();
      s.client.show(talkOf(iris));
      await s.clock.settle();
      expect(s.state.histories[talkOf(iris)]?.messages, isNotEmpty);
    });

    test('is still here when the computer did not answer', () async {
      final s = await _setup();
      s.service.loseComputer(away: true);
      await s.clock.settle();
      s.client.removeBot(iris);
      await s.clock.settle();
      expect(
        s.state.botRemovals[iris],
        _failed(_refusedFor(CommandRejectionKnown.computerUnreachable)),
      );
      expect(s.bot(iris)?.name, 'Íris');
      s.client.heardRemoval(iris);
      expect(s.state.botRemovals, isEmpty);
    });

    test('whose answer was lost is not said to stay while the computer may be '
        'at it, and is not removed again', () async {
      final s = await _setup();
      s.service.hold(RemoveBot);
      s.client.removeBot(iris);
      await s.clock.settle();
      s.service.dropConnections();
      await s.clock.advance(reconnectFirstMs + 10000);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.botRemovals[iris], isA<Unsure>());
      s.service.letGo();
      await s.clock.settle();
      expect(s.bot(iris), isNull);
      // Until the page said that it left.
      expect(s.state.botRemovals, contains(iris));
      expect(s.service.received<RemoveBot>(), hasLength(1));
    });

    test('whose answer was lost stays, once the time of the service is '
        'over', () async {
      final s = await _setup();
      s.service.hold(RemoveBot);
      s.client.removeBot(iris);
      await s.clock.settle();
      s.service.dropConnections();
      await s.clock.advance(reconnectFirstMs + lostAnswerMs);
      expect(s.state.botRemovals[iris], _failed(Unheard.noAnswer));
      expect(s.service.received<RemoveBot>(), hasLength(1));
    });

    test('without a connection stays, and no removal is sent later', () async {
      final s = await _setup();
      s.service.dropConnections();
      s.client.removeBot(iris);
      expect(s.state.botRemovals[iris], isA<Failed>());
      await s.clock.advance(reconnectFirstMs);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.service.received<RemoveBot>(), isEmpty);
    });

    test('is listed with the ones before it, page by page', () async {
      final s = await _setup();
      [iris, coral, kiko, musgo, tome].forEach(s.service.removeBot);
      s.service.dropConnections();
      await s.clock.advance(reconnectFirstMs);
      List<BotId> removed() => [
        for (final b in s.state.removedBots ?? const <RemovedBot>[]) b.botId,
      ];
      expect(removed(), [musgo, tome]);
      expect(s.state.olderRemoved, isTrue);
      s.client.readOlderRemoved();
      s.client.readOlderRemoved();
      await s.clock.settle();
      expect(removed(), [coral, kiko, musgo, tome]);
      s.client.readOlderRemoved();
      await s.clock.settle();
      expect(removed(), [iris, coral, kiko, musgo, tome]);
      expect(s.state.olderRemoved, isFalse);
      s.client.readOlderRemoved();
      await s.clock.settle();
      expect(s.service.received<ReadRemovedBots>(), hasLength(2));
    });
  });

  group('what a service has', () {
    Set<String> may(ClientState state, Bot bot) => {
      if (hasEditPage(state, bot)) 'page',
      if (mayEdit(state, bot)) 'edit',
      if (mayMove(state, bot)) 'move',
      if (mayPause(state)) 'pause',
      if (mayRemove(state, bot)) 'remove',
    };
    for (final (which, version, abilities, expected) in [
      ('none of it', 5, <Ability>[], <String>{}),
      ('version 4', 4, botAbilities, <String>{}),
      ('pauses alone', 5, [AbilityKnown.pauseBots], {'pause'}),
      ('removals alone', 5, [AbilityKnown.removeBots], {'page', 'remove'}),
      (
        'edits with no change of folder',
        5,
        [AbilityKnown.makeBots, AbilityKnown.editBots],
        {'page', 'edit'},
      ),
      (
        'all of it',
        5,
        botAbilities,
        {'page', 'edit', 'move', 'pause', 'remove'},
      ),
    ]) {
      test('with $which, only that is offered', () async {
        final s = await _setup(version: version, abilities: abilities);
        expect(may(s.state, s.bot(iris)!), expected);
        s.client.openEdit(iris);
        expect(s.state.edit != null, expected.contains('page'));
        s.client.setPaused(iris, paused: true);
        s.client.removeBot(iris);
        s.client.readOlderRemoved();
        await s.clock.settle();
        expect(
          s.service.received<PauseBot>(),
          hasLength(expected.contains('pause') ? 1 : 0),
        );
        expect(
          s.service.received<RemoveBot>(),
          hasLength(expected.contains('remove') ? 1 : 0),
        );
        expect(s.service.received<ReadRemovedBots>(), isEmpty);
        expect(s.state.status, ConnectionStatus.live);
      });
    }

    test('does not have for a bot written in a file, which can still be '
        'paused', () async {
      final s = await _setup(over: {'madeInFile': true});
      expect(may(s.state, s.bot(iris)!), {'pause'});
    });
  });

  group('a bot that has not answered', () {
    Future<Setup> post({List<Ability> abilities = botAbilities}) async {
      final s = await _setup(abilities: abilities);
      s.client.postMessage(coralTalk, 'Escreva um convite para um almoço');
      await s.clock.settle();
      return s;
    }

    int? since(Setup s) => silentSince(s.state, s.bot(coral)!, coralTalk);

    test("is silent since the owner's message, until any sign of it", () async {
      final s = await post();
      final sentAt = channelById(s.state, coralTalk)!.lastMessage!.sentAt;
      expect(since(s), DateTime.parse(sentAt.value).millisecondsSinceEpoch);
      expect(silentMs, 120000);
      for (final activity in [
        BotActivityKnown.thinking,
        BotActivityKnown.idle, // it read the message, and had nothing to say
      ]) {
        s.service.emit(BotActivityChanged(botId: coral, activity: activity));
        await s.clock.settle();
        expect(since(s), isNull);
      }
    });

    test('is not when the app already says why it cannot answer', () async {
      final s = await post();
      s.service.loseComputer(away: true);
      await s.clock.settle();
      expect(since(s), isNull);
      s.service.loseComputer(away: false);
      await s.clock.settle();
      expect(since(s), isNotNull);
      s.service.dropConnections();
      expect(s.state.status, ConnectionStatus.offline);
      expect(since(s), isNull);
      await s.clock.advance(reconnectFirstMs);
      expect(since(s), isNotNull);
      s.service.setPaused(coral, paused: true);
      await s.clock.settle();
      expect(since(s), isNull);
    });

    test('is not said of against a service that makes no bots', () async {
      expect(since(await post(abilities: [])), isNull);
    });
  });
}
