import 'package:app/words/routines_pt_br.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../screens/routines/routines_kit.dart';

/// How the app says when a routine runs, by the clock of this device.
void main() {
  // A Saturday.
  final now = DateTime(2026, 12, 26, 11, 30);
  Timestamp at(int month, int day, int hour, [int minute = 0, int year = 2026]) =>
      Timestamp('${DateTime(year, month, day, hour, minute).toUtc().toIso8601String().split('.').first}Z');

  test('the days and the hour of a schedule', () {
    const d = WeekdayKnown.values;
    for (final (days, hour, minute, says) in [
      (workdays, 8, 0, 'de segunda a sexta às 8h'),
      (d, 18, 0, 'todo dia às 18h'),
      ([d[0]], 9, 0, 'toda segunda às 9h'),
      ([d[5]], 1, 0, 'todo sábado à 1h'),
      ([d[6]], 0, 0, 'todo domingo às 0h'),
      ([d[4], d[0], d[2]], 17, 30, 'seg, qua e sex às 17h30'),
      ([d[1], d[3]], 8, 5, 'ter e qui às 8h05'),
    ]) {
      expect(scheduleSays(weekly(days, hour, minute: minute)), says);
    }
  });

  test('a schedule that this version does not know is not told in part', () {
    expect(scheduleSays(const RoutineScheduleUnknown({'kind': 'moon'})), isNull);
    expect(scheduleSays(weekly([WeekdayKnown.monday, const WeekdayUnknown('someday')], 8)), isNull);
  });

  test('the next time', () {
    for (final (time, says) in [
      (at(12, 26, 18), 'hoje às 18h'),
      (at(12, 27, 8), 'amanhã às 8h'),
      (at(12, 28, 8, 30), 'segunda às 8h30'),
      (at(1, 1, 8, 0, 2027), 'sexta às 8h'),
      (at(1, 2, 8, 0, 2027), 'sábado que vem às 8h'),
      (at(1, 4, 8, 0, 2027), 'em 4\u00A0jan\u00A02027 às 8h'),
    ]) {
      expect(nextSays(time, now), says);
    }
  });

  test('the day of a run, and when one that began late was due', () {
    expect(
      [
        for (final day in [26, 25, 22, 19]) runDay(at(12, day, 8), now),
      ],
      ['hoje', 'ontem', 'terça', 'sábado, 19\u00A0dez'],
    );
    expect(dueSays(at(12, 26, 8), at(12, 26, 10), now), 'às 8h');
    expect(dueSays(at(12, 25, 22), at(12, 26, 9), now), 'ontem, às 22h');
    expect(routineWords.late('às 8h', null), 'Rodou atrasada. Era para as 8h.');
    expect(routineWords.late('à 1h', 'x saiu'), 'Rodou atrasada. Era para a 1h. X saiu.');
  });

  test('how long the bot worked', () {
    expect(
      [
        for (final s in [20, 180, 3600, 4800]) workedSays(s),
      ],
      ['menos de 1 min', '3 min', '1 h', '1 h 20 min'],
    );
  });

  test('a zone in plain words', () {
    for (final (zone, says) in [
      ('America/Sao_Paulo', 'Horário de Brasília'),
      ('America/Manaus', 'Horário de Manaus'),
      ('America/Porto_Velho', 'Horário de Porto Velho'),
      ('Etc/UTC', 'Horário universal (UTC)'),
    ]) {
      expect(zoneSays(ZoneName(zone)), says);
    }
  });

  test('how many a bot has', () {
    expect(
      [
        for (final (all, paused) in [(0, 0), (1, 0), (3, 0), (3, 1), (3, 2)]) routineWords.count(all, paused),
      ],
      ['Nenhuma', '1 rotina', '3 rotinas', '1 pausada', '2 pausadas'],
    );
  });
}
