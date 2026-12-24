// Updating FoldBots from the app: what the client holds of it, and what the owner is to be told. Pure.
import 'dart:convert';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'edit_bot.dart';
import 'read.dart';
import 'state.dart';
import 'status.dart';

/// The first contract version that tells which version runs.
const updatesSince = 6;

/// The computer looks for a newer version once in this long, at most.
const lookAgainMs = 60000;

/// A change of version that lasts longer takes longer than it should.
const changeLateMs = 12 * 60000;

/// A start that lost its answer goes again on the next connection, as the contract has it: the
/// service knows it by its id, and starts nothing twice. After this long it does not: bots would stop
/// when the owner no longer looks.
const startLastsMs = 60000;

/// What the service says now. [at]: when it said it, by its own clock. [clock]: when that arrived, by
/// the client's.
HeldUpdate withUpdate(
  HeldUpdate held,
  Update? update,
  Timestamp at,
  int clock,
) {
  if (update == null) return held.copyWith(now: (null,), isLate: false);
  // The two clocks are not the same: only how long ago something was goes from one to the other.
  int here(Timestamp then) {
    final ago = milliseconds(at) - milliseconds(then);
    return clock - (ago > 0 ? ago : 0);
  }

  final since = here(update.since);
  final look = update.look;
  return held.copyWith(
    now: (update,),
    first: held.first ?? update.running.versionId,
    since: since,
    lookedAt: (look == null ? null : here(look.at),),
    isLate:
        update.phase == UpdatePhaseKnown.changing &&
        clock - since >= changeLateMs,
    asked: _isAnswered(held.asked, update) ? (null,) : null,
  );
}

/// The updates that the service tells of: the one under way, the last that ended, and the last that
/// was left.
List<UpdateRunId> runsOf(Update? update) => [
  ?update?.run?.runId,
  ?update?.last?.run.runId,
  ?update?.left?.run.runId,
];

/// An update began since the owner asked for one: that it did not begin is not to be said, whatever
/// became of the answer.
bool _hasBegun(UpdateAsked asked, Update? now) =>
    asked.command is StartUpdate &&
    runsOf(now).any((id) => !asked.known.contains(id));

/// The state has what came of it: of a look, and of a start that seemed to have failed.
bool _isAnswered(UpdateAsked? asked, Update now) =>
    asked != null &&
    ((asked.command is CommandLookForUpdate && asked.status is Accepted) ||
        (asked.status is Failed && _hasBegun(asked, now)));

/// Nobody took what was asked for, as far as this client knows.
bool _isSilence(Reason reason) =>
    reason == Unheard.noAnswer ||
    reason == const Rejected(CommandRejectionKnown.computerUnreachable);

/// What the owner asked for was refused. That nobody answered says nothing of a start that the state
/// shows.
HeldUpdate withUpdateRefused(
  HeldUpdate held,
  CommandId commandId,
  Failed failed,
) => withAsked(
  held,
  commandId,
  (asked) => _isSilence(failed.reason) && _hasBegun(asked, held.now)
      ? null
      : asked.now(failed),
);

HeldUpdate withAsked(
  HeldUpdate held,
  CommandId commandId,
  UpdateAsked? Function(UpdateAsked asked) change,
) {
  final asked = held.asked;
  return asked?.commandId == commandId
      ? held.copyWith(asked: (change(asked!),))
      : held;
}

/// Another version runs than the one that ran when this app read its first state. A page that the
/// service gives is then of the version before.
bool runsAnotherVersion(HeldUpdate held) =>
    held.now != null &&
    held.first != null &&
    held.now!.running.versionId != held.first;

/// Another version runs, and the service is there to give its page.
bool hasNewPage(ClientState state) =>
    state.status == ConnectionStatus.live && runsAnotherVersion(state.update);

/// The service updates from the app. Without this there is no page of it, and no way to it.
bool canUpdate(ClientState state) =>
    (state.serviceVersion ?? 0) >= updatesSince &&
    offers(state, AbilityKnown.updates) &&
    state.update.now != null;

/// What the owner can ask for of an update.
enum UpdatePress { look, start, leave }

/// What the owner can ask for now.
List<UpdatePress> updatePresses(ClientState state) {
  final now = state.update.now;
  if (now == null || !canUpdate(state)) return const [];
  return switch (now.phase) {
    UpdatePhaseKnown.fetching ||
    UpdatePhaseKnown.building => const [UpdatePress.leave],
    UpdatePhaseKnown.idle => [
      UpdatePress.look,
      if (now.offer case UpdateOffer(needsComputer: null)) UpdatePress.start,
    ],
    _ => const [],
  };
}

/// The last thing the service said is that it was changing its version: until it is back, that is why
/// there is no connection.
bool isChanging(ClientState state) =>
    state.update.now?.phase == UpdatePhaseKnown.changing;

/// An update is under way, in a phase this build knows or not.
bool isUnderWay(Update update) =>
    update.phase != UpdatePhaseKnown.idle &&
    update.phase != UpdatePhaseKnown.looking;

/// Whether the last look ended less than a minute ago: another would find the same.
bool lookedJustNow(HeldUpdate held, int clock) =>
    held.lookedAt != null && clock - held.lookedAt! < lookAgainMs;

/// The bots that would stop in the middle now. One that does what this build does not know may be at
/// work.
({List<Bot> working, List<Bot> waiting}) botsAtWork(List<Bot> bots) {
  bool waits(Bot bot) =>
      bot.activity == BotActivityKnown.awaitingApproval ||
      bot.activity == BotActivityKnown.asking;
  return (
    working: [
      for (final bot in bots)
        if (isAtWork(bot) && !waits(bot)) bot,
    ],
    waiting: bots.where(waits).toList(),
  );
}

/// What a look found is newer than this, and takes the place of it.
bool _isBeforeLook(Update update, Timestamp at) =>
    update.look != null && milliseconds(update.look!.at) > milliseconds(at);

/// The last update ended in another way than well, and the owner did not see that here yet.
bool _hasUnseenEnd(HeldUpdate held) {
  final last = held.now?.last;
  return held.now?.phase == UpdatePhaseKnown.idle &&
      last != null &&
      last.result != UpdateResultKnown.updated &&
      !held.seen.contains(last.run.runId);
}

bool _hasOwnEnd(ClientState state) =>
    _hasUnseenEnd(state.update) &&
    whoOf(state.update.now?.last?.run.by, state.clientId) == Someone.here;

/// The page of updates has to tell how the last one ended. Of another device's, whoever looked since
/// saw it.
UpdateRunId? endToTell(ClientState state) {
  final now = state.update.now;
  final last = now?.last;
  if (last == null || !_hasUnseenEnd(state.update)) return null;
  return _hasOwnEnd(state) || !_isBeforeLook(now!, last.at)
      ? last.run.runId
      : null;
}

/// The owner saw how this one ended, or that it was left.
HeldUpdate withSeen(HeldUpdate held, UpdateRunId runId) => held.copyWith(
  seen: [
    for (final id in held.seen)
      if (id != runId &&
          (id == held.now?.last?.run.runId || id == held.now?.left?.run.runId))
        id,
    runId,
  ],
);

/// How an update ended that this device began, other than well.
enum BadEnd { failed, wentBack }

/// How it ended, when this build knows it and the owner did not see it yet.
BadEnd? ownEnd(ClientState state) => !_hasOwnEnd(state)
    ? null
    : switch (state.update.now?.last?.result) {
        UpdateResultKnown.failed => BadEnd.failed,
        UpdateResultKnown.wentBack => BadEnd.wentBack,
        _ => null,
      };

/// Who began an update, or left it.
sealed class Who {
  const Who();
}

/// This device, or somebody at the computer.
enum Someone implements Who { here, computer }

final class OtherDevice extends Who {
  const OtherDevice(this.name);
  final String name;

  @override
  bool operator ==(Object other) => other is OtherDevice && other.name == name;
  @override
  int get hashCode => name.hashCode;
}

Who whoOf(UpdateDevice? by, ClientId? me) => by == null
    ? Someone.computer
    : by.clientId == me
    ? Someone.here
    : OtherDevice(by.deviceName);

/// The update under way is being left, or this device just asked for it.
bool _isBeingLeft(HeldUpdate held, Update now) {
  final asked = held.asked;
  return now.phase == UpdatePhaseKnown.leaving ||
      (asked != null &&
          asked.status is! Failed &&
          switch (asked.command) {
            LeaveUpdate(:final runId) => runId == now.run?.runId,
            _ => false,
          });
}

/// What the page of updates has to say.
sealed class UpdatePage {
  const UpdatePage();
}

/// What it says with nothing more to it.
enum PlainUpdatePage implements UpdatePage {
  looking,

  /// The newest version runs.
  current,
  neverLooked,

  /// The update under way is being left.
  leaving,

  /// In a phase that this build does not know.
  underWay,

  /// This page is of the new version.
  done,
  wentBack,

  /// In a way that this build does not know.
  ended,

  /// The history of the versions changed: the update is brought at the computer.
  historyChanged,
  failedThreeTimes,
}

/// The look found out nothing.
final class LookFailedPage extends UpdatePage {
  const LookFailedPage({required this.isComputer});

  /// It is the owner's computer that did not answer, and not the place the versions come from.
  final bool isComputer;
}

final class OfferPage extends UpdatePage {
  const OfferPage(this.offer, {required this.lookFailed});
  final UpdateOffer offer;

  /// The offer is of before, and the last look found out nothing.
  final bool lookFailed;
}

final class LeftPage extends UpdatePage {
  const LeftPage(this.left);
  final LeftUpdate left;
}

final class PreparingPage extends UpdatePage {
  const PreparingPage(this.step);

  /// 1: it is fetched. 2: it is built.
  final int step;
}

final class ChangingPage extends UpdatePage {
  const ChangingPage({required this.isLate});

  /// It takes longer than it should.
  final bool isLate;
}

final class FailedPage extends UpdatePage {
  const FailedPage(this.problem);
  final UpdateProblem? problem;
}

/// It is brought at the computer.
final class NeedsComputerPage extends UpdatePage {
  const NeedsComputerPage(this.offer);
  final UpdateOffer? offer;
}

/// What the page of updates says now. Null: the service tells nothing of updates. [goesOn]: the owner
/// read how the last update ended, and wants to go on from it.
UpdatePage? updatePage(HeldUpdate held, {bool goesOn = false}) {
  final HeldUpdate(:now, :asked, :tells, :seen) = held;
  if (now == null) return null;
  final Update(:offer, :last, :left, :look) = now;
  switch (now.phase) {
    case UpdatePhaseKnown.looking:
      return PlainUpdatePage.looking;
    case UpdatePhaseKnown.changing:
      return ChangingPage(isLate: held.isLate);
    case UpdatePhaseKnown.leaving ||
        UpdatePhaseKnown.fetching ||
        UpdatePhaseKnown.building:
      return _isBeingLeft(held, now)
          ? PlainUpdatePage.leaving
          : PreparingPage(now.phase == UpdatePhaseKnown.fetching ? 1 : 2);
    case UpdatePhaseKnown.idle:
      break;
    case UpdatePhaseUnknown():
      return PlainUpdatePage.underWay;
  }
  if (held.hasArrived && last?.result == UpdateResultKnown.updated) {
    return PlainUpdatePage.done;
  }
  final looks = asked?.command is CommandLookForUpdate ? asked!.status : null;
  if (looks is Sending) return PlainUpdatePage.looking;
  if (left != null &&
      !seen.contains(left.run.runId) &&
      !_isBeforeLook(now, left.at)) {
    return LeftPage(left);
  }
  if (looks case Failed(:final reason)
      when reason != const Rejected(CommandRejectionKnown.updateOpen)) {
    return const LookFailedPage(isComputer: true);
  }
  final why = offer?.needsComputer;
  if (last != null && !goesOn) {
    final page = _endPage(
      last,
      offer,
      wasSeen: tells != last.run.runId && _isBeforeLook(now, last.at),
    );
    if (page != null) return page;
  }
  if (why == NeedsComputerKnown.historyChanged) {
    return PlainUpdatePage.historyChanged;
  }
  if (why == NeedsComputerKnown.failedThreeTimes) {
    return PlainUpdatePage.failedThreeTimes;
  }
  if (offer != null) {
    // Of a reason that this build does not know, only that it is brought at the computer.
    return why == null
        ? OfferPage(offer, lookFailed: look?.failed ?? false)
        : NeedsComputerPage(offer);
  }
  if (look == null) return PlainUpdatePage.neverLooked;
  return look.failed
      ? const LookFailedPage(isComputer: false)
      : PlainUpdatePage.current;
}

/// How [last] ended, when there is something to say of it. [wasSeen]: a look came after it. How an
/// older update ended then says nothing, unless it is of the version that is still offered.
UpdatePage? _endPage(
  EndedUpdate last,
  UpdateOffer? offer, {
  required bool wasSeen,
}) {
  final ofOffer = last.offerId == offer?.offerId;
  final why = offer?.needsComputer;
  switch (last.result) {
    case UpdateResultKnown.updated:
      return null;
    case UpdateResultKnown.failed:
      if (!ofOffer && wasSeen) return null;
      return switch (last.problem) {
        UpdateProblemKnown.historyChanged => PlainUpdatePage.historyChanged,
        UpdateProblemKnown.needsComputer => NeedsComputerPage(
          ofOffer ? offer : null,
        ),
        _
            when why == NeedsComputerKnown.failedThreeTimes ||
                why == NeedsComputerKnown.historyChanged =>
          null,
        final problem => FailedPage(problem),
      };
    case UpdateResultKnown.wentBack:
      return wasSeen ? null : PlainUpdatePage.wentBack;
    case UpdateResultUnknown():
      return wasSeen ? null : PlainUpdatePage.ended;
  }
}

/// Those that another device left. The device that left one is never shown it.
Iterable<UpdateNotice> _ofOthers(HeldUpdate held, ClientId? me) =>
    held.now?.notices.where((n) => n.clientId != me) ?? const [];

/// The notice this device shows, and the only one that it can dismiss.
UpdateNotice? shownUpdateNotice(HeldUpdate held, ClientId? me) =>
    _ofOthers(held, me).firstOrNull;

/// How many are known to come here after the one shown. Its own `waiting` can count some of this
/// device, which never come.
int updateNoticesBehind(HeldUpdate held, ClientId? me) {
  final count = _ofOthers(held, me).length;
  return count > 1 ? count - 1 : 0;
}

/// The updates that the device keeps as seen. What is not a list of them, as an app of another
/// version may have left, is none.
List<UpdateRunId> readSeen(String? kept) {
  if (kept == null) return const [];
  try {
    return switch (jsonDecode(kept)) {
      final List<Object?> ids => [
        for (final id in ids.whereType<String>()) UpdateRunId(id),
      ],
      _ => const [],
    };
  } on FormatException {
    return const [];
  }
}

String writeSeen(List<UpdateRunId> seen) =>
    jsonEncode([for (final id in seen) id.value]);
