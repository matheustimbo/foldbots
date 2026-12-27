// Updates: what the owner is told and can ask for, and the client against the stand-in service of
// version 6. The port of apps/web/src/core/update.test.ts.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/update.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/scenario.dart';
import 'support/sequences.dart';
import 'support/service.dart';
import 'support/setup.dart';
import 'support/updater.dart';

/// What the page says, in one line.
String? _say(UpdatePage? page) => switch (page) {
  null => null,
  PlainUpdatePage(:final name) => name,
  LookFailedPage(:final isComputer) =>
    isComputer ? 'the computer is silent' : 'no answer to the look',
  OfferPage(:final offer, :final lookFailed) =>
    '${offer.offerId.value}${lookFailed ? ' of before' : ''}',
  LeftPage() => 'left',
  PreparingPage(:final step) => 'step $step',
  ChangingPage(:final isLate) => isLate ? 'changing, late' : 'changing',
  FailedPage(:final problem) => 'failed ${problem?.toJson()}',
  NeedsComputerPage(:final offer) =>
    'at the computer ${offer?.offerId.value ?? 'an older one'}',
};

/// A run of the app on a service with these updates.
final class _Run {
  _Run(this.on);
  final Setup on;
  FakeService get service => on.service;
  FakeUpdater get updater => on.service.updater!;
  FoldClient get client => on.client;
  ClientState get state => on.state;
  Reason? get refusal => switch (state.update.asked?.status) {
    Failed(:final reason) => reason,
    _ => null,
  };
  bool get waits => state.pending.values.any(
    (c) =>
        c is CommandLookForUpdate ||
        c is StartUpdate ||
        c is LeaveUpdate ||
        c is DismissUpdateNotice,
  );
  String? page({bool goesOn = false}) =>
      _say(updatePage(state.update, goesOn: goesOn));
  int get looks => service.received<CommandLookForUpdate>().length;
  Future<void> settle() => on.clock.settle();
  Future<void> pass(int ms) => on.clock.advance(ms);

  /// The service is taken away, and the client noticed.
  Future<void> cut() async {
    service
      ..refuseConnections(refuse: true)
      ..dropConnections();
    await settle();
  }

  Future<void> back([int wait = 2 * reconnectMaxMs]) async {
    service.refuseConnections(refuse: false);
    await pass(wait);
  }

  /// Leaves the update under way, as the button does.
  void leaves() => client.leaveUpdate(state.update.now!.run!.runId);
}

Future<_Run> _open(
  UpdateName name, {
  UpdateSeed Function(UpdateSeed seed)? but,
  int? version,
  Memory? seen,
  Memory? newBot,
  bool arrived = false,
}) async {
  final seed = updateOf(name, serviceStart);
  return _Run(
    await setUpClient(
      update: but == null ? seed : but(seed),
      version: version,
      updatesSeen: seen,
      newBot: newBot,
      arrived: arrived,
    ),
  );
}

const _late = Rejected(CommandRejectionKnown.updateChanging);

void main() {
  group("the contract's own cases:", () {
    final cases = contractCases();
    for (final one in (cases['updatePages']! as List<Object?>).cast<Json>()) {
      test(one['about'], () {
        final update = switch (one['update']) {
          null => null,
          final said => Update.fromJson(said),
        };
        final state = ClientState(
          serviceVersion: update == null ? 5 : 6,
          abilities: {
            ...(one['abilities']! as List<Object?>)
                .map(Ability.fromJson)
                .whereType<AbilityKnown>(),
          },
          update: withUpdate(const HeldUpdate(), update, sampleAt, 0),
        );
        expect(updatePresses(state).map((p) => p.name), one['then']);
      });
    }
    for (final one in (cases['botsAtWork']! as List<Object?>).cast<Json>()) {
      test(one['about'], () {
        final (:working, :waiting) = botsAtWork([
          for (final (i, does) in (one['activities']! as List<Object?>).indexed)
            aBot('bot-$i', activity: BotActivity.fromJson(does)),
        ]);
        expect({
          'working': working.length,
          'waiting': waiting.length,
        }, one['then']);
      });
    }
  });

  group('a service that does not update from the app', () {
    for (final (about, version, offers) in [
      ('of version 6 without the ability', 6, false),
      ('of version 5, whatever its list says', 5, true),
      ('of version 4', 4, false),
      ('of version 2', 2, false),
    ]) {
      test('$about gets no command of updates', () async {
        final run = await _open(UpdateName.offer, version: version);
        if (!offers) {
          run.service.offer([AbilityKnown.makeBots]);
          run.service.dropConnections();
          await run.pass(reconnectMaxMs);
        }
        run.client
          ..showUpdate()
          ..lookForUpdate()
          ..startUpdate(offered)
          ..leaveUpdate(seedRun)
          ..dismissUpdateNotice(const UpdateNoticeId('update_notice_1'));
        await run.pass(lookAgainMs);
        expect(canUpdate(run.state), isFalse);
        expect(run.client.slices.hasUpdates.value, isFalse);
        expect(run.client.slices.presses.value, isEmpty);
        expect(run.looks, 0);
        expect(run.service.received<StartUpdate>(), isEmpty);
        expect(run.service.received<LeaveUpdate>(), isEmpty);
        expect(run.service.received<DismissUpdateNotice>(), isEmpty);
        expect(run.state.status, ConnectionStatus.live);
      });
    }
  });

  group('a look for a newer version', () {
    test('begins as the page opens, and not before', () async {
      final run = await _open(UpdateName.finds);
      await run.pass(5 * lookAgainMs);
      expect(run.looks, 0);
      run.client.showUpdate();
      await run.settle();
      expect(run.looks, 1);
      expect(run.page(), 'looking');
      run.updater.next();
      await run.settle();
      expect(run.page(), 'offer_28');
    });

    test('is made once a minute at most, and one asked for earlier asks '
        'nobody', () async {
      final run = await _open(UpdateName.current);
      final close = run.client.showUpdate();
      await run.settle();
      expect(run.looks, 0); // the last one ended five seconds ago
      expect(run.client.lookForUpdate(), isFalse);
      close();
      run.client.showUpdate();
      await run.pass(lookAgainMs - 5000 - 1);
      expect(run.client.lookForUpdate(), isFalse);
      expect(run.looks, 0);
      await run.pass(1);
      expect(run.client.lookForUpdate(), isTrue);
      await run.settle();
      expect(run.looks, 1);
    });

    test('does not begin again by itself while the page stays open', () async {
      final run = await _open(UpdateName.finds);
      run.client.showUpdate();
      await run.settle();
      run.updater.next();
      await run.pass(10 * lookAgainMs);
      expect(run.looks, 1);
    });

    test('that the connection cut short is made again on the next '
        'one', () async {
      final run = await _open(UpdateName.finds);
      run.service.hold(CommandLookForUpdate);
      run.client.showUpdate();
      await run.settle();
      await run.cut();
      expect(run.waits, isFalse);
      expect(run.state.update.asked, isNull);
      run.service.loseHeld();
      await run.back();
      expect(run.looks, 2);
    });

    test('is not made for a page that closed before there was a '
        'connection', () async {
      final run = await _open(UpdateName.finds);
      await run.cut();
      run.client.showUpdate()();
      await run.back();
      expect(run.looks, 0);
    });

    test("says that the owner's computer did not answer, and lets them ask "
        'again', () async {
      final run = await _open(UpdateName.lookSilent);
      run.service.loseComputer(away: true);
      run.client.showUpdate();
      await run.settle();
      expect(run.page(), 'the computer is silent');
      run.service.loseComputer(away: false);
      expect(run.client.lookForUpdate(), isTrue);
      await run.settle();
      expect(run.looks, 2);
      expect(run.page(), 'looking');
    });

    test('that is refused because an update began says nothing of the '
        'computer', () async {
      final run = await _open(UpdateName.lookSilent);
      run.service.refuseNext(
        CommandRejectionKnown.updateOpen,
        CommandLookForUpdate,
      );
      run.client.showUpdate();
      await run.settle();
      expect(run.refusal, const Rejected(CommandRejectionKnown.updateOpen));
      expect(run.page(), 'neverLooked');
    });

    test('that failed keeps the offer of before', () async {
      final run = await _open(UpdateName.findsNoAnswer);
      run.client.showUpdate();
      await run.settle();
      run.updater.next();
      await run.settle();
      expect(run.page(), 'offer_28 of before');
    });
  });

  group('an update', () {
    test('goes from the offer to the change, says it is changing while the '
        'service is away, and comes back on another version', () async {
      final run = await _open(UpdateName.offer);
      final slices = run.client.slices;
      run.client
        ..showUpdate()
        ..startUpdate(offered);
      await run.settle();
      expect(run.page(), 'step 1');
      run.updater.next();
      await run.settle();
      expect(run.page(), 'step 2');
      run.updater.next();
      await run.settle();
      expect(run.state.status, ConnectionStatus.offline);
      expect(slices.isChangingVersion.value, isTrue);
      expect(run.page(), 'changing');
      expect(slices.hasNewPage.value, isFalse);
      run.updater.next();
      await run.back();
      expect(run.state.status, ConnectionStatus.live);
      expect(slices.isChangingVersion.value, isFalse);
      expect(slices.hasNewPage.value, isTrue);
      expect(ownEnd(run.state), isNull);
    });

    test('is not said to change when the connection is lost before the service '
        'said so', () async {
      for (final name in [
        UpdateName.offer,
        UpdateName.fetching,
        UpdateName.building,
        UpdateName.looking,
      ]) {
        final run = await _open(name);
        await run.cut();
        expect(isChanging(run.state), isFalse, reason: name.name);
      }
    });

    test('takes longer than it should after twelve minutes, from what the '
        "service said and then by the app's own clock", () async {
      final run = await _open(UpdateName.offer);
      run.client.startUpdate(offered);
      await run.settle();
      run.updater
        ..next()
        ..next();
      await run.settle();
      await run.pass(changeLateMs - 1);
      expect(run.page(), 'changing');
      await run.pass(1);
      expect(run.page(), 'changing, late');
      // One that an app finds already old says so at once.
      expect((await _open(UpdateName.late)).page(), 'changing, late');
    });

    test('starts nothing for an offer that is gone, and tells of the new '
        'one', () async {
      final run = await _open(UpdateName.offer);
      run.client.showUpdate();
      await run.settle();
      run.service.hold(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      run.updater.offer(newerOffer(serviceStart));
      run.service.letGo();
      await run.settle();
      expect(run.refusal, const Rejected(CommandRejectionKnown.offerGone));
      expect(run.page(), 'offer_29');
      run.client.startUpdate(offered);
      await run.settle();
      // What the owner saw is not what there is.
      expect(run.service.received<StartUpdate>(), hasLength(1));
    });

    test('started from two devices is brought once, and this one is told who '
        'began it', () async {
      final run = await _open(UpdateName.offer);
      run.service.hold(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      run.updater.start(elsewhere);
      run.service.letGo();
      await run.settle();
      expect(run.refusal, const Rejected(CommandRejectionKnown.updateOpen));
      expect(run.page(), 'step 1');
      expect(
        whoOf(run.state.update.now?.run?.by, run.state.clientId),
        const OtherDevice('Notebook'),
      );
    });

    test('whose start lost its answer is not started twice, and goes again on '
        'the next connection', () async {
      final run = await _open(UpdateName.offer);
      run.service.loseNextReply(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      await run.back(1000);
      expect(run.service.received<StartUpdate>(), hasLength(2));
      expect(run.on.idsOf<StartUpdate>(), 1);
      expect(run.state.update.asked?.status, isA<Accepted>());
      expect(run.page(), 'step 1');
    });

    test('does not begin long after the owner said yes', () async {
      final run = await _open(UpdateName.offer);
      run.service.hold(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      await run.cut();
      run.service.loseHeld();
      await run.pass(startLastsMs);
      await run.back();
      expect(run.service.received<StartUpdate>(), hasLength(1));
      expect(run.refusal, Unheard.noAnswer);
      expect(run.waits, isFalse);
      expect(run.page(), 'offer_28');
    });

    test('does not begin late for a screen that opens as the service comes '
        'back', () async {
      final run = await _open(UpdateName.offer);
      run.service.hold(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      await run.cut();
      run.service.loseHeld();
      await run.pass(startLastsMs);
      var isOpen = false;
      run.client.listen(() {
        if (isOpen || run.state.status != ConnectionStatus.live) return;
        isOpen = true;
        run.client.show(bentoTalk);
      });
      await run.back();
      expect(isOpen, isTrue);
      expect(run.service.received<StartUpdate>(), hasLength(1));
      expect(run.refusal, Unheard.noAnswer);
    });

    test('does not begin either after a night in which the clock of this '
        'device stood still', () async {
      final run = await _open(UpdateName.offer);
      run.service.hold(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      await run.cut();
      run.service
        ..loseHeld()
        ..slept = const Duration(hours: 8).inMilliseconds;
      await run.back(reconnectFirstMs);
      expect(run.state.status, ConnectionStatus.live);
      expect(run.service.received<StartUpdate>(), hasLength(1));
      expect(run.refusal, Unheard.noAnswer);
    });

    test('that began is not said to have failed, whatever became of the '
        'answer', () async {
      final run = await _open(UpdateName.offer);
      run.service.loseNextReply(StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      run.service.refuseConnections(refuse: true);
      await run.pass(startLastsMs);
      await run.back();
      expect(run.service.received<StartUpdate>(), hasLength(1));
      expect(run.state.update.asked, isNull);
      expect(run.page(), 'step 1');

      // Refused here, and begun by another device right after.
      final late = await _open(UpdateName.offer);
      late.service.refuseNext(
        CommandRejectionKnown.computerUnreachable,
        StartUpdate,
      );
      late.client.startUpdate(offered);
      await late.settle();
      expect(
        late.refusal,
        const Rejected(CommandRejectionKnown.computerUnreachable),
      );
      late.updater.start(elsewhere);
      await late.settle();
      expect(late.state.update.asked, isNull);
    });

    test('is not asked for again of a service that came back older', () async {
      final run = await _open(UpdateName.building);
      run.service.hold(LeaveUpdate);
      run.leaves();
      await run.settle();
      await run.cut();
      run.service.loseHeld();
      run.service.version = 5;
      await run.back();
      expect(run.state.serviceVersion, 5);
      expect(run.service.received<LeaveUpdate>(), hasLength(1));
      expect(run.waits, isFalse);
      expect(run.state.update.now, isNull);
      expect(run.state.status, ConnectionStatus.live);
    });

    test('is left with one press, and says so until the owner goes on or the '
        'page closes', () async {
      final run = await _open(UpdateName.building);
      final close = run.client.showUpdate();
      run.service.hold(LeaveUpdate);
      run.leaves();
      await run.settle();
      expect(run.page(), 'leaving'); // from the press on
      run.service.letGo();
      await run.settle();
      expect(run.page(), 'leaving');
      run.updater.next();
      await run.settle();
      expect(run.page(), 'left');
      expect(
        whoOf(run.state.update.now?.left?.by, run.state.clientId),
        Someone.here,
      );
      run.client.passLeft();
      expect(run.page(), 'offer_28');
      expect(run.looks, 0);
      close();
      run.client.showUpdate();
      await run.settle();
      expect(run.looks, 1);
    });

    test('that is left on another device, or at the computer, is told of here '
        'with who left it', () async {
      for (final (device, who) in [
        (tablet, const OtherDevice('Kitchen tablet')),
        (null, Someone.computer),
      ]) {
        final run = await _open(UpdateName.building);
        run.client.showUpdate();
        run.updater.leave(device);
        await run.settle();
        expect(run.page(), 'leaving');
        run.updater.next();
        await run.settle();
        expect(run.page(), 'left');
        expect(whoOf(run.state.update.now?.left?.by, run.state.clientId), who);
      }
    });

    test('that was left is still told of to who opens the page after, before '
        'any look', () async {
      final seen = Memory();
      final run = await _open(UpdateName.leftElsewhere, seen: seen);
      final close = run.client.showUpdate();
      await run.settle();
      expect((run.looks, run.page()), (0, 'left'));
      close();
      run.client.showUpdate();
      await run.settle();
      expect((run.looks, run.page()), (1, 'looking'));
      // An app that starts again knows that the owner saw it.
      final again = await _open(UpdateName.leftElsewhere, seen: seen);
      again.client.showUpdate();
      await again.settle();
      expect(again.looks, 1);
    });

    test('goes on being left when the connection is lost meanwhile', () async {
      final run = await _open(UpdateName.building);
      run.client.showUpdate();
      run.service.loseNextReply(LeaveUpdate);
      run.leaves();
      await run.settle();
      await run.back(1000);
      expect(run.service.received<LeaveUpdate>(), hasLength(2));
      expect(run.state.update.asked?.status, isA<Accepted>());
      run.updater.next();
      await run.settle();
      expect(run.page(), 'left');
    });

    test('is not left once the version changes', () async {
      final run = await _open(UpdateName.building);
      run.service.hold(LeaveUpdate);
      run.leaves();
      await run.settle();
      run.service
        ..refuseNext(CommandRejectionKnown.updateChanging, LeaveUpdate)
        ..letGo();
      await run.settle();
      expect(run.refusal, _late);
      run.updater.next();
      await run.settle();
      expect(run.page(), 'changing');
    });

    test('is left by its run, so a press meant for one before leaves '
        'nothing', () async {
      final run = await _open(UpdateName.building);
      final before = run.state.update.now!.run!.runId;
      run.updater
        ..fail(UpdateProblemKnown.cannotBuild)
        ..start(here);
      await run.settle();
      run.client.leaveUpdate(before);
      await run.settle();
      expect(run.service.received<LeaveUpdate>(), isEmpty);
      expect(run.page(), 'step 1');
      // One that was on its way is no leaving of the new one either.
      run.leaves();
      await run.settle();
      run.updater
        ..next()
        ..start(here);
      await run.settle();
      expect(run.page(), 'step 1');
    });

    test('that was left hides neither the failure before it nor that this '
        'device did not read it', () async {
      final run = await _open(UpdateName.failedNoRoom);
      run.updater
        ..start(tablet)
        ..leave(tablet)
        ..next();
      await run.settle();
      expect(ownEnd(run.state), BadEnd.failed);
      run.client.showUpdate();
      await run.settle();
      expect(run.page(), 'left');
      expect(ownEnd(run.state), BadEnd.failed); // not on screen yet
      run.client.passLeft();
      await run.settle();
      expect(run.page(), 'failed noRoom');
      expect(ownEnd(run.state), isNull);
    });

    test('that failed says why, also after a look, until the owner goes '
        'on', () async {
      final run = await _open(UpdateName.offer);
      final close = run.client.showUpdate();
      run.client.startUpdate(offered);
      await run.settle();
      run.updater.fail(UpdateProblemKnown.noRoom);
      await run.settle();
      expect(run.page(), 'failed noRoom');
      expect(run.page(goesOn: true), 'offer_28');
      close();
      await run.pass(lookAgainMs);
      run.client.showUpdate();
      await run.settle();
      expect(run.page(), 'looking');
      run.updater.next();
      await run.settle();
      expect(run.page(), 'failed noRoom');
      expect(ownEnd(run.state), isNull); // the owner saw it here
    });

    test('that failed three times is brought at the computer', () async {
      final run = await _open(UpdateName.offer);
      run.client.showUpdate();
      for (var i = 0; i < 3; i++) {
        run.client.startUpdate(offered);
        await run.settle();
        run.updater.fail(UpdateProblemKnown.cannotBuild);
        await run.settle();
      }
      expect(run.page(), 'failedThreeTimes');
    });

    test('that asks something at the computer is brought there from then '
        'on', () async {
      final run = await _open(UpdateName.offer);
      run.client.startUpdate(offered);
      await run.settle();
      run.updater.fail(UpdateProblemKnown.needsComputer);
      await run.pass(publishEveryMs);
      expect(run.page(), 'at the computer offer_28');
      expect(run.client.slices.presses.value, [UpdatePress.look]);
      run.client.startUpdate(offered);
      await run.settle();
      expect(run.service.received<StartUpdate>(), hasLength(1));
    });

    test('that is refused because it is brought at the computer says '
        'so', () async {
      final run = await _open(UpdateName.offer);
      run.service.refuseNext(CommandRejectionKnown.needsComputer, StartUpdate);
      run.client.startUpdate(offered);
      await run.settle();
      expect(run.refusal, const Rejected(CommandRejectionKnown.needsComputer));
    });

    for (final (name, says) in [
      (UpdateName.failedUnknown, 'failed x-heat'),
      (UpdateName.historyChanged, 'historyChanged'),
      (UpdateName.historyFound, 'historyChanged'),
      (UpdateName.failedThreeTimes, 'failedThreeTimes'),
      (UpdateName.leaving, 'leaving'),
      (UpdateName.wentBack, 'wentBack'),
      (UpdateName.endedUnknown, 'ended'),
      (UpdateName.computer, 'at the computer offer_28'),
      (UpdateName.computerUnknown, 'at the computer offer_28'),
      (UpdateName.unknownPhase, 'underWay'),
      (UpdateName.neverLooked, 'neverLooked'),
      (UpdateName.noAnswer, 'no answer to the look'),
      (UpdateName.current, 'current'),
    ]) {
      test('${name.name} is told apart', () async {
        expect((await _open(name)).page(), says);
      });
    }

    test('of an unknown phase that then ends is followed as any '
        'other', () async {
      final run = await _open(UpdateName.unknownPhase);
      run.updater.fail(UpdateProblemKnown.interrupted);
      await run.settle();
      expect(run.page(), 'failed interrupted');
    });

    test('is over for an app that the new version no longer serves', () async {
      final run = await _open(UpdateName.changing);
      run.service.refuseNext(CommandRejectionKnown.unsupportedVersion, Hello);
      run.service.dropConnections();
      await run.pass(reconnectMaxMs);
      expect(run.state.status, ConnectionStatus.outdated);
      expect(run.client.slices.isChangingVersion.value, isFalse);
    });
  });

  group("how the owner's own update ended", () {
    test('is known to the device that began it, also after its app started '
        'again, until it was read, and to no other', () async {
      final run = await _open(UpdateName.offer);
      run.client.startUpdate(offered);
      await run.settle();
      run.updater.fail(UpdateProblemKnown.noRoom);
      await run.settle();
      expect(ownEnd(run.state), BadEnd.failed);
      Future<BadEnd?> endOf(UpdateName name, [String? seen]) async =>
          ownEnd((await _open(name, seen: Memory()..kept = seen)).state);
      const of = UpdateName.failedNoRoom;
      expect(await endOf(of), BadEnd.failed);
      expect(await endOf(of, '["${seedRun.value}"]'), isNull);
      expect(await endOf(of, '["update_run_before"]'), BadEnd.failed);
      expect(await endOf(of, 'not a list'), BadEnd.failed);
      expect(await endOf(of, '{"a":1}'), BadEnd.failed);
      expect(await endOf(UpdateName.failedElsewhere), isNull);
    });

    test('is not taken off the page by the look that opening makes, on this '
        'device or on another', () async {
      for (final (name, own) in [
        (UpdateName.wentBack, BadEnd.wentBack),
        (UpdateName.wentBackElsewhere, null),
      ]) {
        final seen = Memory();
        final run = await _open(name, seen: seen);
        expect(ownEnd(run.state), own);
        final close = run.client.showUpdate();
        await run.settle();
        expect((run.looks, run.page()), (0, 'wentBack'));
        expect(seen.kept, '["${seedRun.value}"]');
        expect(ownEnd(run.state), isNull);
        close();
        run.client.showUpdate();
        await run.settle();
        expect(run.looks, 1);
      }
    });

    test('is kept as seen only while the service tells of it', () async {
      final seen = Memory()..kept = '["update_run_before"]';
      final run = await _open(UpdateName.failedNoRoom, seen: seen);
      run.client.showUpdate();
      await run.settle();
      expect(seen.kept, '["${seedRun.value}"]');
    });

    test('is on the page that says why, also when another device looked '
        'meanwhile', () async {
      final run = await _open(UpdateName.wentBack);
      run.updater
        ..beginLook()
        ..next();
      await run.settle();
      expect(ownEnd(run.state), BadEnd.wentBack);
      run.client.showUpdate();
      await run.settle();
      expect(run.page(), 'wentBack');
      await run.pass(lookAgainMs);
      run.client.lookForUpdate();
      await run.settle();
      run.updater.next();
      await run.settle();
      expect(run.page(), 'offer_28'); // once is not three times
    });

    test('is not taken off the page either when this build does not know how '
        'it ended', () async {
      final seen = Memory();
      final run = await _open(UpdateName.endedUnknown, seen: seen);
      expect(ownEnd(run.state), isNull); // the app has no sentence for it
      run.client.showUpdate();
      await run.settle();
      expect((run.looks, run.page()), (0, 'ended'));
      expect(seen.kept, '["${seedRun.value}"]');
    });

    test('needs no word when it went well: the page says which version it is '
        'of', () async {
      final run = await _open(UpdateName.endedWell, arrived: true);
      run.client.showUpdate();
      await run.settle();
      expect((run.looks, run.page()), (0, 'done'));
      run.client.knowArrival();
      expect(run.state.update.hasArrived, isFalse);
      expect(run.page(), 'current');
    });
  });

  group('the notices of updates', () {
    UpdateNotice? shownTo(ClientState state) =>
        shownUpdateNotice(state.update, state.clientId);

    test('of another device is told first, and dismissed by its id', () async {
      final run = await _open(UpdateName.notice);
      final notice = shownTo(run.state)!;
      expect(
        noticeQueue(run.state).single,
        isA<UpdateBegunNotice>()
            .having((n) => n.notice.deviceName, 'device', 'Notebook')
            .having((n) => n.behind, 'behind', 0),
      );
      run.client
        ..dismissUpdateNotice(const UpdateNoticeId('update_notice_of_before'))
        ..dismissUpdateNotice(notice.noticeId)
        ..dismissUpdateNotice(notice.noticeId);
      expect(noticeQueue(run.state), isEmpty); // on its way
      await run.settle();
      expect(run.service.received<DismissUpdateNotice>(), hasLength(1));
      expect(shownTo(run.state), isNull);
    });

    test('is heard as another device begins one', () async {
      final run = await _open(UpdateName.offer);
      var wakes = 0;
      run.client.slices.notices.addListener(() => wakes++);
      run.updater.start(elsewhere);
      await run.pass(publishEveryMs);
      expect(wakes, 1);
      expect(run.client.slices.notices.value.single, isA<UpdateBegunNotice>());
    });

    test('of this device is not shown to it, and it cannot dismiss '
        'it', () async {
      final run = await _open(UpdateName.offer);
      run.client.startUpdate(offered);
      await run.settle();
      final own = run.state.update.now!.notices.single;
      expect(own.clientId, here.clientId);
      expect(shownTo(run.state), isNull);
      run.client.dismissUpdateNotice(own.noticeId);
      await run.settle();
      expect(run.service.received<DismissUpdateNotice>(), isEmpty);
    });

    test('of another device is not held back by an older one of this device, '
        'and is dismissed', () async {
      final run = await _open(
        UpdateName.offer,
        but: (seed) => seed.withNotices([
          noticeOfUpdate(serviceStart, here, 1, minutes: 3),
          noticeOfUpdate(serviceStart, tablet, 2, minutes: 2),
          noticeOfUpdate(serviceStart, elsewhere, 3),
        ]),
      );
      for (final name in ['Kitchen tablet', 'Notebook']) {
        final shown = shownTo(run.state)!;
        expect(shown.deviceName, name);
        run.client.dismissUpdateNotice(shown.noticeId);
        await run.settle();
      }
      expect(shownTo(run.state), isNull);
      expect(run.state.update.now?.notices, hasLength(1));
    });

    test('are counted only as far as they will be shown here', () async {
      Future<int> behind(List<TestDevice> devices) async {
        final run = await _open(
          UpdateName.offer,
          but: (seed) => seed.withNotices([
            for (final (i, device) in devices.indexed)
              noticeOfUpdate(serviceStart, device, i, minutes: 9 - i),
          ]),
        );
        return updateNoticesBehind(run.state.update, run.state.clientId);
      }

      expect(await behind([elsewhere, tablet]), 1);
      // Its own `waiting` counts the one of this device, and it never comes.
      expect(await behind([elsewhere, here]), 0);
      expect(await behind([here, tablet]), 0);
    });

    test('stand in one queue with the devices that came in, by their time, and '
        'before how the own one ended', () {
      Device device(String id, int minutes) => Device(
        clientId: ClientId(id),
        name: id,
        addedAt: stamp(_sampleDay.subtract(Duration(minutes: minutes))),
        lastSeenAt: sampleAt,
        way: DeviceWayKnown.network,
        noticed: false,
      );
      final failed = updateOf(
        UpdateName.failedNoRoom,
        _sampleDay,
      ).withNotices([noticeOfUpdate(_sampleDay, elsewhere, 1, minutes: 5)]);
      ClientState stateOf(Set<AbilityKnown>? abilities) => aState(
        update: failed.update,
        abilities: abilities,
        devices: [device('phone', 9), device('tv', 2)],
      ).copyWith(clientId: (here.clientId,));
      List<String> told(ClientState state) => [
        for (final notice in noticeQueue(state))
          switch (notice) {
            DeviceNotice(:final device) => device.name,
            UpdateBegunNotice(:final notice) => notice.deviceName,
            UpdateEndedNotice(:final how) => how.name,
            FolderNotices() => 'folders',
            RoutineWrittenNotice() => 'a routine',
          },
      ];
      expect(told(stateOf(null)), ['phone', 'Notebook', 'tv', 'failed']);
      // With no page that says why it would stand there for ever.
      expect(told(stateOf(const {})), ['phone', 'Notebook', 'tv']);
    });

    test('are none while the service changes its version', () async {
      final run = await _open(UpdateName.otherChanging);
      expect(shownTo(run.state), isNotNull);
      expect(noticeQueue(run.state), isEmpty);
    });
  });

  group('an app that the service gives', () {
    /// The service came back on another version.
    Future<_Run> changed({Memory? newBot}) async {
      final run = await _open(UpdateName.changing, newBot: newBot);
      expect(run.client.mayLoadAgain(), LoadAgain.notNeeded);
      await run.cut();
      run.updater.next();
      await run.back();
      return run;
    }

    test('hears that it is of the version before, and may load itself again '
        'when nothing is lost', () async {
      final run = await changed();
      expect(run.client.slices.hasNewPage.value, isTrue);
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      // Without a connection there is no page to get.
      await run.cut();
      expect(run.client.slices.hasNewPage.value, isFalse);
      expect(run.client.mayLoadAgain(), LoadAgain.notNeeded);
    });

    test('waits while a screen holds what the owner wrote', () async {
      final run = await changed();
      var text = 'Hello';
      final release = run.client.holdsUnsent(() => text != '');
      expect(run.client.mayLoadAgain(), LoadAgain.losesUnsent);
      text = '';
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      text = 'Hello';
      release();
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
    });

    test('waits while a bot or a channel is filled in that nothing '
        'keeps', () async {
      final run = await changed();
      run.service.offer([
        AbilityKnown.makeBots,
        AbilityKnown.channels,
        AbilityKnown.updates,
      ]);
      run.service.dropConnections();
      await run.pass(reconnectMaxMs);
      run.client.openChannel(null);
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      run.client.changeChannel((draft) => draft.copyWith(name: 'Launch'));
      expect(run.client.mayLoadAgain(), LoadAgain.losesUnsent);
      run.client.leaveChannel(null);
      run.client.resetChannel();
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      run.client.openDraft();
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      run.client.changeDraft((draft, _) => draft.copyWith(name: 'Drake'));
      expect(run.client.mayLoadAgain(), LoadAgain.losesUnsent);
    });

    test('waits while the device keeps the bot of another copy, and not the '
        'one filled in here', () async {
      final kept = Memory();
      final run = await changed(newBot: kept);
      run.service.offer([AbilityKnown.makeBots, AbilityKnown.updates]);
      run.service.dropConnections();
      await run.pass(reconnectMaxMs);
      run.client.openDraft();
      run.client.changeDraft((draft, _) => draft.copyWith(name: 'Drake'));
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      final own = kept.kept;
      kept.kept = own!.replaceFirst('Drake', 'Lia');
      expect(run.client.mayLoadAgain(), LoadAgain.losesUnsent);
      run.client.changeDraft((draft, _) => draft.copyWith(name: 'Drake R.'));
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
    });

    test('waits for a text on its way, and for an answer', () async {
      final run = await changed();
      run.service.hold(PostMessage);
      run.client.postMessage(bentoTalk, 'Hello');
      expect(run.client.mayLoadAgain(), LoadAgain.losesUnsent);
      run.service.letGo();
      await run.settle();
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
      run.service.hold(DismissAway);
      run.client.dismissAway();
      expect(run.client.mayLoadAgain(), LoadAgain.awaitsAnswer);
      run.service.letGo();
      await run.settle();
      expect(run.client.mayLoadAgain(), LoadAgain.ready);
    });
  });
}

final _sampleDay = DateTime.parse(sampleAt.value);
