// The updater of the stand-in service: what a service of version 6 says of updates, the refusals of
// the contract in their order, and the examples of the design. The port of apps/web/mock/update.ts.
import 'dart:async';
import 'dart:math';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/collections.dart';

/// Another device that begins an update. Null, where a device is asked for: somebody at the computer.
typedef TestDevice = ({ClientId clientId, String name});
const here = (clientId: ClientId('client-this-device'), name: 'This one');
const elsewhere = (clientId: ClientId('client-note'), name: 'Notebook');
const tablet = (clientId: ClientId('client-kitchen'), name: 'Kitchen tablet');

UpdateDevice? _by(TestDevice? device) => device == null
    ? null
    : UpdateDevice(clientId: device.clientId, deviceName: device.name);

const offered = UpdateOfferId('offer_28');
const newer = UpdateOfferId('offer_29');
const runningVersion = RunningVersionId('version_23');

/// The update that the examples tell of.
const seedRun = UpdateRunId('update_run_seed');

/// What the next look finds.
sealed class Finds {
  const Finds();
}

enum FindsNone implements Finds { nothing, noAnswer }

final class FindsOffer extends Finds {
  const FindsOffer(this.offer);
  final UpdateOffer offer;
}

typedef _Left = ({UpdateNotice notice, UpdateOfferId offerId});

/// What the service says of updates at the start.
final class UpdateSeed {
  const UpdateSeed(this.update, {this.finds});
  final Update update;

  /// What the next look finds. Without it, what is offered now.
  final Finds? finds;

  UpdateSeed withNotices(List<UpdateNotice> notices) =>
      UpdateSeed(_with(update, notices: notices), finds: finds);
}

Update _with(
  Update u, {
  RunningVersion? running,
  UpdatePhase? phase,
  Timestamp? since,
  (UpdateRun?,)? run,
  (UpdateLook?,)? look,
  (UpdateOffer?,)? offer,
  (EndedUpdate?,)? last,
  (LeftUpdate?,)? left,
  List<UpdateNotice>? notices,
}) => Update(
  running: running ?? u.running,
  phase: phase ?? u.phase,
  since: since ?? u.since,
  run: run == null ? u.run : run.$1,
  look: look == null ? u.look : look.$1,
  offer: offer == null ? u.offer : offer.$1,
  last: last == null ? u.last : last.$1,
  left: left == null ? u.left : left.$1,
  notices: notices ?? u.notices,
);

const _accepted = CommandAccepted(alreadyApplied: false);
const _already = CommandAccepted(alreadyApplied: true);
Reply _rejected(CommandRejection reason) => CommandRejected(reason: reason);

/// An offer that failed this often is brought at the computer.
const _tries = 3;

final class FakeUpdater {
  FakeUpdater(
    UpdateSeed seed, {
    required this._now,
    required this._isComputerAway,
    required this._tell,
    required this._stop,
  }) : _held = seed.update,
       _finds = seed.finds,
       _notices = [
         for (final notice in seed.update.notices)
           (notice: notice, offerId: offered),
       ];

  Update _held;
  final Finds? _finds;
  List<_Left> _notices;
  final int Function() _now;
  final bool Function() _isComputerAway;
  final void Function(Update update) _tell;

  /// The service stops, with every connection, or takes connections again.
  final void Function(bool stopped) _stop;
  final _tried = <UpdateOfferId, int>{};
  int _nextId = 1;

  /// Who leaves the update.
  TestDevice? _leaver;

  /// As the wire has it.
  Update get update => _with(_held, notices: _told());

  /// The oldest that waits, and the oldest of another device than that one's.
  List<UpdateNotice> _told() {
    final all = [
      for (final (i, (:notice, offerId: _)) in _notices.indexed)
        UpdateNotice(
          noticeId: notice.noticeId,
          clientId: notice.clientId,
          deviceName: notice.deviceName,
          at: notice.at,
          waiting: _notices.length - 1 - i,
        ),
    ];
    final first = all.firstOrNull;
    return [?first, ?all.find((n) => n.clientId != first?.clientId)];
  }

  /// Now, and always later than the phase of now began.
  Timestamp get _at => _stamp(max(_now(), _ms(_held.since) + 1));

  void _is(Update update) {
    _held = update;
    _tell(this.update);
  }

  /// [at]: the time of what ended the phase before, when that is told too.
  void _enter(UpdatePhase phase, {Update? update, Timestamp? at}) =>
      _is(_with(update ?? _held, phase: phase, since: at ?? _at));

  bool get _isUnderWay =>
      _held.phase != UpdatePhaseKnown.idle &&
      _held.phase != UpdatePhaseKnown.looking;

  /// The answer to a command of this device, once it took effect. Null: it is none of an update.
  Reply? answer(Command command) {
    switch (command) {
      case CommandLookForUpdate():
        final look = _held.look;
        if (_isUnderWay) return _rejected(CommandRejectionKnown.updateOpen);
        if (_held.phase == UpdatePhaseKnown.looking ||
            (look != null && _now() - _ms(look.at) < 60000)) {
          return _already;
        }
        if (_isComputerAway()) {
          return _rejected(CommandRejectionKnown.computerUnreachable);
        }
        beginLook();
        return _accepted;
      case StartUpdate(:final offerId):
        final offer = _held.offer;
        if (_isUnderWay) return _rejected(CommandRejectionKnown.updateOpen);
        if (offer?.offerId != offerId) {
          return _rejected(CommandRejectionKnown.offerGone);
        }
        if (offer!.needsComputer != null) {
          return _rejected(CommandRejectionKnown.needsComputer);
        }
        if (_isComputerAway()) {
          return _rejected(CommandRejectionKnown.computerUnreachable);
        }
        start(here);
        return _accepted;
      case LeaveUpdate(:final runId):
        if (_held.run?.runId != runId) {
          return _held.left?.run.runId == runId
              ? _already
              : _rejected(CommandRejectionKnown.notFound);
        }
        if (_held.phase == UpdatePhaseKnown.changing) {
          return _rejected(CommandRejectionKnown.updateChanging);
        }
        if (_held.phase == UpdatePhaseKnown.leaving) return _already;
        leave(here);
        return _accepted;
      case DismissUpdateNotice(:final noticeId):
        final notice = _notices.find((n) => n.notice.noticeId == noticeId);
        if (notice?.notice.clientId == here.clientId) {
          return _rejected(CommandRejectionKnown.invalid);
        }
        final shown = _notices.find((n) => n.notice.clientId != here.clientId);
        if (shown?.notice.noticeId != noticeId) return _already;
        _notices = [
          for (final n in _notices)
            if (n.notice.noticeId != noticeId) n,
        ];
        _is(_held);
        return _accepted;
      default:
        return null;
    }
  }

  // What happens at the computer, and on the other devices

  /// A device looks for a newer version.
  void beginLook() => _enter(UpdatePhaseKnown.looking);

  /// A device begins the update that is offered. Null is the computer's own command, which leaves no
  /// notice.
  void start(TestDevice? device) {
    final UpdateOffer(:offerId) = _held.offer!;
    final at = _at;
    if (device != null &&
        !_notices.any(
          (n) => n.notice.clientId == device.clientId && n.offerId == offerId,
        )) {
      _notices = [
        ..._notices,
        (
          notice: UpdateNotice(
            noticeId: UpdateNoticeId('update_notice_${_nextId++}'),
            clientId: device.clientId,
            deviceName: device.name,
            at: at,
            waiting: 0,
          ),
          offerId: offerId,
        ),
      ];
    }
    final run = UpdateRun(
      runId: UpdateRunId('update_run_${_nextId++}'),
      by: _by(device),
      at: at,
    );
    _enter(
      UpdatePhaseKnown.fetching,
      update: _with(_held, run: (run,)),
      at: at,
    );
  }

  /// A device leaves the update, or null somebody at the computer. The computer then puts an end to
  /// it ([next]).
  void leave(TestDevice? device) {
    _leaver = device;
    _enter(UpdatePhaseKnown.leaving);
  }

  /// Another version came out. The one that is being brought stays.
  void offer(UpdateOffer offer) => _is(_with(_held, offer: (offer,)));

  /// The computer goes on: the look ends, the version is fetched, then built, and the service changes
  /// to it and is back.
  void next() {
    final run = _held.run;
    final at = _at;
    switch (_held.phase) {
      case UpdatePhaseKnown.looking:
        final finds = _finds;
        final look = UpdateLook(at: at, failed: finds == FindsNone.noAnswer);
        _enter(
          UpdatePhaseKnown.idle,
          update: _with(
            _held,
            look: (look,),
            offer: switch (finds) {
              FindsOffer(:final offer) => (offer,),
              FindsNone.nothing => (null,),
              _ => null,
            },
          ),
          at: at,
        );
      case UpdatePhaseKnown.fetching:
        _enter(UpdatePhaseKnown.building);
      case UpdatePhaseKnown.building:
        change();
      case UpdatePhaseKnown.leaving when run != null:
        final left = LeftUpdate(run: run, by: _by(_leaver), at: at);
        _enter(
          UpdatePhaseKnown.idle,
          update: _with(_held, run: (null,), left: (left,)),
          at: at,
        );
      case UpdatePhaseKnown.changing:
        comeBack(UpdateResultKnown.updated);
      default:
    }
  }

  /// It ends before the change, and nothing changed.
  void fail(UpdateProblem problem) {
    final at = _at;
    _enter(
      UpdatePhaseKnown.idle,
      update: _with(
        _held,
        run: (null,),
        left: (null,),
        offer: (_triedAgain(problem),),
        last: (
          EndedUpdate(
            run: _held.run!,
            offerId: _held.offer!.offerId,
            result: UpdateResultKnown.failed,
            problem: problem,
            at: at,
          ),
        ),
      ),
      at: at,
    );
  }

  /// The offer after one more try that did not end well.
  UpdateOffer _triedAgain([UpdateProblem? problem]) {
    final offer = _held.offer!;
    final tries = _tried[offer.offerId] = (_tried[offer.offerId] ?? 0) + 1;
    return _offer(
      offer.offerId,
      madeAt: offer.madeAt,
      needsComputer: switch (problem) {
        UpdateProblemKnown.historyChanged => NeedsComputerKnown.historyChanged,
        UpdateProblemKnown.needsComputer => NeedsComputerKnown.needsAnswer,
        _ when tries >= _tries => NeedsComputerKnown.failedThreeTimes,
        _ => offer.needsComputer,
      },
    );
  }

  /// The service says that it changes, and stops.
  void change() {
    _enter(UpdatePhaseKnown.changing);
    // After the event, which is on its way.
    scheduleMicrotask(() => scheduleMicrotask(() => _stop(true)));
  }

  /// The service takes connections again, in the new version or in the one before.
  void comeBack(UpdateResultKnown result) {
    final UpdateOffer(:offerId, :madeAt) = _held.offer!;
    final last = EndedUpdate(
      run: _held.run!,
      offerId: offerId,
      result: result,
      at: _at,
    );
    final isNew = result == UpdateResultKnown.updated;
    _held = _with(
      _held,
      phase: UpdatePhaseKnown.idle,
      since: last.at,
      run: (null,),
      left: (null,),
      last: (last,),
      look: isNew ? (null,) : null,
      offer: (isNew ? null : _triedAgain(),),
      running: isNew
          ? RunningVersion(
              versionId: RunningVersionId(
                offerId.value.replaceFirst('offer', 'version'),
              ),
              madeAt: madeAt,
            )
          : null,
    );
    _stop(false);
  }
}

int _ms(Timestamp at) => DateTime.parse(at.value).millisecondsSinceEpoch;
Timestamp _stamp(int ms) => Timestamp(
  DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true).toIso8601String(),
);

UpdateOffer _offer(
  UpdateOfferId id, {
  required Timestamp madeAt,
  NeedsComputer? needsComputer,
}) => UpdateOffer(
  offerId: id,
  madeAt: madeAt,
  changes: const ['A paused bot comes back sooner.'],
  moreChanges: 0,
  needsComputer: needsComputer,
);

/// A version that came out after the one of the examples.
UpdateOffer newerOffer(DateTime now) =>
    _offer(newer, madeAt: _stamp(now.millisecondsSinceEpoch - 60000));

enum UpdateName {
  current,
  neverLooked,
  noAnswer,
  looking,
  lookSilent,
  finds,
  findsNoAnswer,
  offer,
  fetching,
  building,
  leaving,
  leftElsewhere,
  changing,
  late,
  unknownPhase,
  failedNoRoom,
  failedUnknown,
  failedThreeTimes,
  failedElsewhere,
  historyChanged,
  historyFound,
  wentBack,
  wentBackElsewhere,
  endedWell,
  endedUnknown,
  computer,
  computerUnknown,
  otherChanging,
  notice,
}

/// A notice that [device] left [minutes] before [now].
UpdateNotice noticeOfUpdate(
  DateTime now,
  TestDevice device,
  int n, {
  int minutes = 1,
}) => UpdateNotice(
  noticeId: UpdateNoticeId('update_notice_seed_$n'),
  clientId: device.clientId,
  deviceName: device.name,
  at: _stamp(now.millisecondsSinceEpoch - minutes * 60000),
  waiting: 0,
);

/// A state of updates by its name, as of [now].
UpdateSeed updateOf(UpdateName name, DateTime now) {
  const minute = 60000;
  Timestamp ago(int ms) => _stamp(now.millisecondsSinceEpoch - ms);
  UpdateLook look(int since, {bool failed = false}) =>
      UpdateLook(at: ago(since), failed: failed);
  UpdateOffer offer([NeedsComputer? why]) =>
      _offer(offered, madeAt: ago(180 * minute), needsComputer: why);
  UpdateRun run(TestDevice? device, int since) =>
      UpdateRun(runId: seedRun, by: _by(device), at: ago(since));
  final running = RunningVersion(
    versionId: runningVersion,
    madeAt: ago(5 * 24 * 60 * minute),
  );
  final idle = Update(
    running: running,
    phase: UpdatePhaseKnown.idle,
    since: ago(20 * minute),
    notices: const [],
  );
  final looked = _with(idle, since: ago(5000), look: (look(5000),));
  // One that ended is newer than the last look.
  final ended = _with(idle, since: ago(minute), look: (look(40 * minute),));
  final offers = _with(looked, offer: (offer(),));
  UpdateSeed going(
    UpdatePhase phase, {
    TestDevice? device = here,
    int since = minute,
    List<UpdateNotice> notices = const [],
  }) => UpdateSeed(
    _with(
      idle,
      phase: phase,
      since: ago(since),
      run: (run(device, since),),
      look: (look(since + 10 * minute),),
      offer: (offer(),),
      notices: notices,
    ),
  );
  UpdateSeed over(
    UpdateResult result, {
    UpdateProblem? problem,
    NeedsComputer? why,
    TestDevice device = here,
    bool isOffered = true,
  }) => UpdateSeed(
    _with(
      ended,
      offer: (isOffered ? offer(why) : null,),
      last: (
        EndedUpdate(
          run: run(device, 5 * minute),
          offerId: offered,
          result: result,
          problem: problem,
          at: ago(minute),
        ),
      ),
    ),
  );
  UpdateSeed failed(
    UpdateProblem problem, {
    NeedsComputer? why,
    TestDevice device = here,
  }) => over(
    UpdateResultKnown.failed,
    problem: problem,
    why: why,
    device: device,
  );
  return switch (name) {
    UpdateName.current => UpdateSeed(looked),
    UpdateName.neverLooked => UpdateSeed(idle, finds: FindsNone.nothing),
    UpdateName.noAnswer => UpdateSeed(
      _with(looked, look: (look(5000, failed: true),)),
    ),
    UpdateName.looking => UpdateSeed(
      _with(idle, phase: UpdatePhaseKnown.looking),
    ),
    UpdateName.lookSilent => UpdateSeed(idle),
    UpdateName.finds => UpdateSeed(
      _with(idle, since: ago(10 * minute), look: (look(10 * minute),)),
      finds: FindsOffer(offer()),
    ),
    UpdateName.findsNoAnswer => UpdateSeed(
      _with(offers, look: (look(240 * minute),)),
      finds: FindsNone.noAnswer,
    ),
    UpdateName.offer => UpdateSeed(offers),
    UpdateName.fetching => going(UpdatePhaseKnown.fetching),
    UpdateName.building => going(UpdatePhaseKnown.building),
    UpdateName.leaving => going(UpdatePhaseKnown.leaving),
    UpdateName.leftElsewhere => UpdateSeed(
      _with(
        ended,
        offer: (offer(),),
        left: (
          LeftUpdate(
            run: run(here, 5 * minute),
            by: _by(elsewhere),
            at: ago(minute),
          ),
        ),
      ),
    ),
    UpdateName.changing => going(UpdatePhaseKnown.changing),
    UpdateName.late => going(UpdatePhaseKnown.changing, since: 13 * minute),
    UpdateName.unknownPhase => going(const UpdatePhaseUnknown('x-checking')),
    UpdateName.failedNoRoom => failed(UpdateProblemKnown.noRoom),
    UpdateName.failedUnknown => failed(const UpdateProblemUnknown('x-heat')),
    UpdateName.failedThreeTimes => failed(
      UpdateProblemKnown.cannotBuild,
      why: NeedsComputerKnown.failedThreeTimes,
    ),
    UpdateName.failedElsewhere => failed(
      UpdateProblemKnown.noRoom,
      device: elsewhere,
    ),
    UpdateName.historyChanged => failed(
      UpdateProblemKnown.historyChanged,
      why: NeedsComputerKnown.historyChanged,
    ),
    UpdateName.historyFound => UpdateSeed(
      _with(looked, offer: (offer(NeedsComputerKnown.historyChanged),)),
    ),
    UpdateName.wentBack => over(UpdateResultKnown.wentBack),
    UpdateName.wentBackElsewhere => over(
      UpdateResultKnown.wentBack,
      device: elsewhere,
    ),
    UpdateName.endedWell => over(UpdateResultKnown.updated, isOffered: false),
    UpdateName.endedUnknown => over(
      const UpdateResultUnknown('x-half'),
      isOffered: false,
    ),
    UpdateName.computer => UpdateSeed(
      _with(looked, offer: (offer(NeedsComputerKnown.needsAnswer),)),
    ),
    UpdateName.computerUnknown => UpdateSeed(
      _with(looked, offer: (offer(const NeedsComputerUnknown('x-license')),)),
    ),
    UpdateName.otherChanging => going(
      UpdatePhaseKnown.changing,
      device: elsewhere,
      notices: [noticeOfUpdate(now, elsewhere, 1)],
    ),
    UpdateName.notice => UpdateSeed(
      looked,
    ).withNotices([noticeOfUpdate(now, elsewhere, 1)]),
  };
}
