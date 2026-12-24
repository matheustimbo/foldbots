import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'words.dart';

/// Times as the owner reads them, in the device's own zone. A time of the contract that is no date reads as nothing.

/// The device's clock. A test puts its own here.
DateTime Function() deviceNow = DateTime.now;

DateTime? _dateOf(Timestamp at) => DateTime.tryParse(at.value)?.toLocal();
String _two(int n) => '$n'.padLeft(2, '0');
String _clock(DateTime at) => '${_two(at.hour)}:${_two(at.minute)}';
String _day(DateTime at) => '${_two(at.day)}/${_two(at.month)}';

/// Calendar days from [at] to [now]: 0 today, 1 yesterday. A day with 23 hours is one too.
int _daysBefore(DateTime at, DateTime now) =>
    DateTime.utc(now.year, now.month, now.day).difference(DateTime.utc(at.year, at.month, at.day)).inDays;

String _dated(Timestamp at, String Function(DateTime at) say) => switch (_dateOf(at)) {
  null => '',
  final date => say(date),
};

/// "07:44" today, "ontem" yesterday, "19/12" before.
String shortTime(Timestamp at, DateTime now) => _dated(at, (at) {
  final days = _daysBefore(at, now);
  return days <= 0 ? _clock(at) : (days == 1 ? t.time.yesterday : _day(at));
});

/// Whole minutes from [at] to [now] within the last hour, else null.
int? _minutesAgo(Timestamp at, DateTime now) {
  final date = _dateOf(at);
  final minutes = date == null ? null : now.difference(date).inMinutes;
  return minutes == null || minutes >= 60 ? null : (minutes < 0 ? 0 : minutes);
}

/// "agora", "há 4 min" within the hour, and then as [shortTime].
String agoTime(Timestamp at, DateTime now) => switch (_minutesAgo(at, now)) {
  null => shortTime(at, now),
  0 => t.time.now,
  final minutes => t.time.minutesAgo(minutes),
};

/// How long a request waits for the owner, as a sentence.
String waitsSince(Timestamp at, DateTime now) => switch (_minutesAgo(at, now)) {
  0 => t.bot.waiting,
  null => '${t.bot.waiting} ${t.time.since(shortTime(at, now))}',
  final minutes => '${t.bot.waiting} ${t.time.minutesAgo(minutes)}',
};

/// The label of a day in the conversation: "Hoje", "Ontem", "19/12".
String dayLabel(Timestamp at, DateTime now) => _dated(at, (at) {
  final days = _daysBefore(at, now);
  return days <= 0 ? t.time.today : (days == 1 ? t.time.yesterdayLabel : _day(at));
});

String clockTime(Timestamp at) => _dated(at, _clock);

bool sameDay(Timestamp a, Timestamp b) {
  String day(Timestamp at) => _dated(at, (at) => '${_day(at)}/${at.year}');
  return day(a) == day(b);
}

// A device

const _months = ['jan', 'fev', 'mar', 'abr', 'mai', 'jun', 'jul', 'ago', 'set', 'out', 'nov', 'dez'];
const _weekdays = ['segunda', 'terça', 'quarta', 'quinta', 'sexta', 'sábado', 'domingo'];

/// "5 nov", with the year when it is not this one, and never broken over two lines.
String _date(DateTime at, DateTime now) =>
    [at.day, _months[at.month - 1], if (at.year != now.year) at.year].join('\u00A0');

bool _isToday(DateTime at, DateTime now) => _daysBefore(at, now) <= 0;
String _dayAdded(DateTime at, DateTime now) => _isToday(at, now) ? t.time.todayWord : _date(at, now);
String _addedAt(DateTime at, DateTime now) => '${_dayAdded(at, now)}, ${_clock(at)}';

/// The day a device came in: "hoje", "5 nov".
String dayAdded(Timestamp at, DateTime now) => _dated(at, (at) => _dayAdded(at, now));

/// "hoje, 10:26", "5 nov, 14:10".
String addedAt(Timestamp at, DateTime now) => _dated(at, (at) => _addedAt(at, now));

/// After "Entrou": "hoje, 10:26", "em 5 nov".
String cameIn(Timestamp at, DateTime now) =>
    _dated(at, (at) => _isToday(at, now) ? _addedAt(at, now) : t.time.onDay(_date(at, now)));

/// The start of a sentence: "Às 10:26" today, and then "Em 5 nov, 14:10".
String cameInAt(Timestamp at, DateTime now) =>
    _dated(at, (at) => _isToday(at, now) ? t.time.atClock(_clock(at)) : t.time.onDate(_addedAt(at, now)));

/// "hoje", "em 5 nov".
String onDay(Timestamp at, DateTime now) =>
    _dated(at, (at) => _isToday(at, now) ? t.time.todayWord : t.time.onDay(_date(at, now)));

/// "hoje às 14:20", "em 5 nov, 14:10".
String onDayAt(Timestamp at, DateTime now) => _dated(
  at,
  (at) => _isToday(at, now) ? t.time.dayAt(t.time.todayWord, _clock(at)) : t.time.onDay(_addedAt(at, now)),
);

/// When a device was last seen: null while it is in use, and then "hoje, 9h", "ontem", "sábado", "20 nov". The service
/// writes it at most once an hour.
String? lastSeen(Timestamp at, DateTime now) {
  final date = _dateOf(at);
  if (date == null) return '';
  if (now.difference(date) < const Duration(hours: 1)) return null;
  final days = _daysBefore(date, now);
  if (days <= 0) return '${t.time.todayWord}, ${t.time.hour('${date.hour}')}';
  if (days == 1) return t.time.yesterday;
  return days < 7 ? _weekdays[date.weekday - 1] : _date(date, now);
}

// A version of FoldBots

const _wholeMonths = [
  'janeiro',
  'fevereiro',
  'março',
  'abril',
  'maio',
  'junho',
  'julho',
  'agosto',
  'setembro',
  'outubro',
  'novembro',
  'dezembro',
];

/// "23 de dezembro", never broken over two lines, with the year when it is not this one. Two versions of one day have
/// the hour too, or nothing would tell them apart: [other] is the one it is said beside.
String versionDate(Timestamp at, DateTime now, Timestamp? other) => _dated(at, (date) {
  final year = date.year == now.toLocal().year ? null : date.year;
  final day = t.time.dayOfMonth(date.day, _wholeMonths[date.month - 1], year);
  return (other != null && sameDay(at, other) ? '$day, ${_clock(date)}' : day).replaceAll(' ', '\u00A0');
});

/// After "Começou": "às 14:20", "em 27 dez, 23:50".
String beganAt(Timestamp at, DateTime now) =>
    _dated(at, (at) => _isToday(at, now) ? t.time.byClock(_clock(at)) : t.time.onDay(_addedAt(at, now)));

/// "Hoje, 14:20", "27 dez, 23:50".
String noticedAt(Timestamp at, DateTime now) =>
    _dated(at, (at) => _isToday(at, now) ? '${t.time.today}, ${_clock(at)}' : _addedAt(at, now));

/// "0:42", from whole seconds.
String minutesLeft(int seconds) => '${seconds ~/ 60}:${_two(seconds % 60)}';

/// The time now, to the half minute that ends next, so that "há 4 min" moves on by itself. Only what is under it is
/// built again.
class Now extends StatelessWidget {
  const Now(this.builder, {super.key});
  final Widget Function(BuildContext context, DateTime now) builder;

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder(valueListenable: _tick, builder: (context, now, _) => builder(context, now));
}

final _tick = _Tick();

/// One timer for the whole app, while something shows a time.
final class _Tick extends ChangeNotifier implements ValueListenable<DateTime> {
  static const _every = Duration(seconds: 30);
  Timer? _timer;

  @override
  DateTime get value {
    final ms = _every.inMilliseconds;
    return DateTime.fromMillisecondsSinceEpoch((deviceNow().millisecondsSinceEpoch / ms).ceil() * ms);
  }

  @override
  void addListener(VoidCallback listener) {
    _timer ??= Timer.periodic(_every, (_) => notifyListeners());
    super.addListener(listener);
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (hasListeners) return;
    _timer?.cancel();
    _timer = null;
  }
}
