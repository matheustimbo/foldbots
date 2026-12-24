import 'package:app/words/time.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

/// The rules of `apps/web/src/ui/time.test.ts`.
void main() {
  final now = DateTime(2026, 12, 22, 15);
  Timestamp stamp(DateTime at) => Timestamp(at.toUtc().toIso8601String());
  Timestamp at(double minutes) => stamp(now.subtract(Duration(seconds: (minutes * 60).round())));
  Timestamp local(int month, int day, int hour, [int minute = 0, int year = 2026]) =>
      stamp(DateTime(year, month, day, hour, minute));

  test('counts the minutes of the last hour, and then says when', () {
    expect([0.0, 0.9, 1.0, 4.8, 59.9, 60.0, 15 * 60 + 1.0, 3 * 24 * 60.0].map((m) => agoTime(at(m), now)), [
      'agora',
      'agora',
      'há 1 min',
      'há 4 min',
      'há 59 min',
      '14:00',
      'ontem',
      '19/12',
    ]);
    expect(agoTime(at(-5), now), 'agora', reason: 'a clock ahead of this one');
    expect(agoTime(const Timestamp('no date'), now), '');
  });

  test('says how long a wait is in a sentence', () {
    expect([0.0, 4.0, 60.0, 15 * 60 + 1.0].map((m) => waitsSince(at(m), now)), [
      'Espera sua resposta',
      'Espera sua resposta há 4 min',
      'Espera sua resposta desde 14:00',
      'Espera sua resposta desde ontem',
    ]);
  });

  test('names today and yesterday, and dates the days before', () {
    expect([0.0, 15 * 60 + 1.0, 3 * 24 * 60.0].map((m) => dayLabel(at(m), now)), ['Hoje', 'Ontem', '19/12']);
  });

  test('says when a device came in: the hour today, and then the day', () {
    expect(
      [
        local(12, 22, 10, 26),
        local(11, 5, 14, 10),
        local(11, 5, 14, 10, 2025),
      ].map((at) => [addedAt(at, now), cameIn(at, now), cameInAt(at, now), dayAdded(at, now)]),
      [
        ['hoje, 10:26', 'hoje, 10:26', 'Às 10:26', 'hoje'],
        ['5\u00a0nov, 14:10', 'em\u00a05\u00a0nov', 'Em 5\u00a0nov, 14:10', '5\u00a0nov'],
        [
          '5\u00a0nov\u00a02025, 14:10',
          'em\u00a05\u00a0nov\u00a02025',
          'Em 5\u00a0nov\u00a02025, 14:10',
          '5\u00a0nov\u00a02025',
        ],
      ],
    );
  });

  test('says when a device was last seen: in use, the hour, the day of the week, the date', () {
    expect(
      [
        local(12, 22, 14, 1),
        local(12, 22, 14),
        local(12, 22, 9, 40),
        local(12, 21, 23),
        local(12, 19, 9),
        local(12, 18, 9),
        local(12, 15, 9),
      ].map((at) => lastSeen(at, now)),
      [null, 'hoje, 14h', 'hoje, 9h', 'ontem', 'sábado', 'sexta', '15\u00a0dez'],
    );
  });

  test('dates a version by its day, and by its hour too beside another of the same day', () {
    expect(
      [
        versionDate(local(12, 23, 9), now, null),
        versionDate(local(12, 23, 9), now, local(12, 28, 9)),
        versionDate(local(12, 23, 9, 5), now, local(12, 23, 11)),
        versionDate(local(3, 1, 9, 0, 2025), now, null),
        versionDate(const Timestamp('no date'), now, null),
      ],
      [
        '23\u00a0de\u00a0dezembro',
        '23\u00a0de\u00a0dezembro',
        '23\u00a0de\u00a0dezembro,\u00a009:05',
        '1\u00a0de\u00a0março\u00a0de\u00a02025',
        '',
      ],
    );
  });

  test('says when an update began, and when a notice of it came', () {
    expect(
      [beganAt(local(12, 22, 14, 20), now), beganAt(local(12, 20, 23, 50), now)],
      ['às 14:20', 'em\u00a020\u00a0dez, 23:50'],
    );
    expect(
      [noticedAt(local(12, 22, 14, 20), now), noticedAt(local(12, 20, 23, 50), now)],
      ['Hoje, 14:20', '20\u00a0dez, 23:50'],
    );
  });

  test('counts what is left in minutes and seconds', () {
    expect([292, 60, 42, 5, 0].map(minutesLeft), ['4:52', '1:00', '0:42', '0:05', '0:00']);
  });

  testWidgets('a time on screen moves on by itself, and its clock stops with the last one', (tester) async {
    var clock = now;
    deviceNow = () => clock;
    addTearDown(() => deviceNow = DateTime.now);
    await tester.pumpWidget(
      Directionality(textDirection: TextDirection.ltr, child: Now((_, now) => Text(agoTime(at(3), now)))),
    );
    expect(find.text('há 3 min'), findsOneWidget);
    clock = now.add(const Duration(minutes: 1));
    await tester.pump(const Duration(seconds: 30));
    expect(find.text('há 4 min'), findsOneWidget);
    // The test fails if a timer is left.
    await tester.pumpWidget(const SizedBox());
  });
}
