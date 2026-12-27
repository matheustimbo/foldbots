import 'package:app/screens/routines/routine_facts.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../kit.dart';
import 'routines_kit.dart';

/// What is known of a routine from what the service said of it.
void main() {
  final offset = noon.toLocal().timeZoneOffset.inMinutes;

  /// The plan of a zone that is [east] minutes ahead of the universal time, and its next time.
  Routine inZone(int east, List<Weekday> days, DateTime there) {
    final at = there.subtract(Duration(minutes: east));
    return planned(
      'x',
      'Nilo',
      'x',
      'x',
      weekly(days, there.hour, minute: there.minute, zone: const ZoneName('Made/Up')),
      nextAt: Timestamp('${at.toIso8601String().split('.').first}Z'),
    );
  }

  test('how far a zone is comes from the whole instant, with its day', () {
    // A Monday at 8:00, there.
    final monday = DateTime.utc(2026, 12, 28, 8);
    for (final east in const [-660, -180, 0, 330, 540, 780, 840]) {
      final ahead = aheadOf(const ZoneName('Made/Up'), [
        inZone(east, [WeekdayKnown.monday], monday),
      ]);
      expect(ahead, offset - east, reason: 'a zone of $east');
    }
  });

  // It takes a computer in Honolulu or in Auckland to see it: `TZ=Pacific/Honolulu flutter test`.
  test('the zone of this device is known from any day', () {
    final monday = DateTime.utc(2026, 12, 28, 8);
    expect(aheadOf(const ZoneName('Made/Up'), [inZone(offset, WeekdayKnown.values, monday)]), 0);
  });

  test('it is not told when two zones a day apart fit, and this device is in neither', () {
    final monday = DateTime.utc(2026, 12, 28, 8);
    final isOurs = offset == -660 || offset == 780;
    expect(aheadOf(const ZoneName('Made/Up'), [inZone(-660, WeekdayKnown.values, monday)]), isOurs ? 0 : isNull);
    expect(aheadOf(const ZoneName('Made/Up'), [inZone(-180, WeekdayKnown.values, monday)]), offset + 180);
  });

  test('the hour here says its day when that is another', () {
    final late = weekly(workdays, 20);
    expect(zoneOf(late, 780), endsWith('9h do dia seguinte neste aparelho'));
    expect(zoneOf(weekly(workdays, 8), -720), endsWith('20h do dia anterior neste aparelho'));
    expect(zoneOf(late, 60), endsWith('· 21h neste aparelho'));
  });

  group('whether it began by its schedule today', () {
    final now = noon.toLocal();
    bool? began({RoutineRun? last, Timestamp? nextAt, int hour = 8, HeldRuns? history}) => beganToday(
      planned('manha', 'Nilo', 'x', 'x', weekly(WeekdayKnown.values, hour), lastRun: last, nextAt: nextAt),
      history,
      ahead: 0,
      now: now,
      zone: brasilia,
    );
    RoutineRun run(int days, int hour, RunProgress progress, {RunCause cause = RunCauseKnown.schedule}) =>
        runOf('r$days-$hour', 'manha', 'Nilo', dayAt(days, hour), progress, cause: cause);
    final byHand = run(0, 0, work('Nilo', dayAt(0, 0, minute: 1)), cause: RunCauseKnown.owner);

    test('is known from a run of today, and from the last one of another day', () {
      expect(began(last: run(0, 0, work('Nilo', dayAt(0, 0)))), isTrue);
      expect(began(last: run(-1, 8, work('Nilo', dayAt(-1, 8)))), isFalse);
      expect(began(), isFalse);
    });

    test('is not known after a run by hand, or one that did not happen', () {
      expect(began(last: byHand), isNull);
      expect(began(last: run(-1, 8, const MissedRun(why: RunObstacleKnown.lastRunOpen))), isNull);
      expect(began(last: run(0, 0, const RunProgressWaiting())), isNull);
    });

    test('is known from the next time', () {
      expect(began(last: byHand, hour: 23, nextAt: dayAt(1, 23)), isTrue);
      expect(began(last: byHand, hour: 23, nextAt: dayAt(0, 23)), isFalse);
      expect(began(last: byHand, hour: 0, nextAt: dayAt(1, 0)), isNull);
    });

    test('is known from the runs, once they reach another day', () {
      final before = run(-1, 8, work('Nilo', dayAt(-1, 8)));
      final today = run(0, 0, work('Nilo', dayAt(0, 0)));
      expect(
        began(
          last: byHand,
          history: HeldRuns(runs: [before, today, byHand], isRead: true),
        ),
        isTrue,
      );
      expect(
        began(
          last: byHand,
          history: HeldRuns(runs: [before, byHand], isRead: true, hasOlder: true),
        ),
        isFalse,
      );
      expect(
        began(
          last: byHand,
          history: HeldRuns(runs: [byHand], isRead: true, hasOlder: true),
        ),
        isNull,
      );
    });
  });
}
