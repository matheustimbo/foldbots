import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../words/routines_pt_br.dart';

/// What a new routine can begin with.
typedef RoutineExample = ({String does, String name, String text, List<int> days, int hour});

const List<RoutineExample> routineExamples = [
  (
    does: 'Resumir o que mudou',
    name: 'Resumo da manhã',
    text: 'Resuma o que mudou no projeto desde ontem.',
    days: [1, 2, 3, 4, 5],
    hour: 8,
  ),
  (
    does: 'Rodar os testes',
    name: 'Testes do dia',
    text: 'Rode os testes e conte o que falhou.',
    days: [1, 2, 3, 4, 5, 6, 7],
    hour: 18,
  ),
  (
    does: 'Listar o que ficou pendente',
    name: 'Pendências da semana',
    text: 'Liste o que ficou pendente.',
    days: [1],
    hour: 9,
  ),
];

/// What the owner filled in of a routine.
@immutable
final class RoutineDraft {
  const RoutineDraft({
    this.text = '',
    this.name = '',
    this.botId,
    this.channelId,
    this.placeLost = false,
    this.days = const {1, 2, 3, 4, 5},
    this.clock = '9:00',
    this.zone,
  });

  RoutineDraft.example(RoutineExample of)
    : this(text: of.text, name: of.name, days: of.days.toSet(), clock: '${of.hour}:00');

  /// As the service has it. Null: its times are of a kind that this version does not know.
  static RoutineDraft? of(ClientState state, Routine routine) {
    final RoutinePlan(:name, :text, :botId, :channelId, :schedule) = routine.plan;
    if (schedule is! WeeklySchedule) return null;
    final days = daysOf(schedule);
    if (days == null) return null;
    final lost = lostPlace(routine);
    return RoutineDraft(
      text: text,
      name: name,
      botId: botId,
      channelId: lost || channelOfBot(state, botId)?.channelId == channelId ? null : channelId,
      placeLost: lost,
      days: days.toSet(),
      clock: '${schedule.hour}:${'${schedule.minute}'.padLeft(2, '0')}',
      zone: schedule.zone,
    );
  }

  final String text;
  final String name;
  final BotId? botId;

  /// Null: the bot's own conversation.
  final ChannelId? channelId;

  /// It has no place any more, and the owner has to choose one.
  final bool placeLost;

  /// From Monday, 1 to 7.
  final Set<int> days;

  /// As it was typed.
  final String clock;

  /// Null: that of the computer.
  final ZoneName? zone;

  /// The hour and the minute that [clock] says, or null.
  ({int hour, int minute})? get time {
    final match = RegExp(r'^\s*(\d{1,2})(?:\s*[:hH.]\s*(\d{2})?|(\d{2}))?\s*$').firstMatch(clock);
    if (match == null) return null;
    final (hour, minute) = (int.parse(match[1]!), int.parse(match[2] ?? match[3] ?? '0'));
    return hour < 24 && minute < 60 ? (hour: hour, minute: minute) : null;
  }

  RoutineDraft written({String? text, String? name, Set<int>? days, String? clock, ZoneName? zone}) => RoutineDraft(
    text: text ?? this.text,
    name: name ?? this.name,
    botId: botId,
    channelId: channelId,
    placeLost: placeLost,
    days: days ?? this.days,
    clock: clock ?? this.clock,
    zone: zone ?? this.zone,
  );

  /// With another bot it tells the result in the conversation of that bot.
  RoutineDraft by(BotId botId) => botId == this.botId ? this : _placed(botId, null);

  /// Null: in the bot's own conversation.
  RoutineDraft tells(ChannelId? channelId) => _placed(botId, channelId);

  RoutineDraft _placed(BotId? botId, ChannelId? channelId) =>
      RoutineDraft(text: text, name: name, botId: botId, channelId: channelId, days: days, clock: clock, zone: zone);

  /// What the owner changed since [began], over what is there now, [theirs]. The bot and its place go together.
  RoutineDraft over(RoutineDraft theirs, {required RoutineDraft began}) {
    final (hasBot, hasPlace) = (botId != began.botId, channelId != began.channelId || placeLost != began.placeLost);
    final place = hasBot || hasPlace ? this : theirs;
    return RoutineDraft(
      text: text == began.text ? theirs.text : text,
      name: name == began.name ? theirs.name : name,
      botId: hasBot ? botId : theirs.botId,
      channelId: place.channelId,
      placeLost: place.placeLost,
      days: setEquals(days, began.days) ? theirs.days : days,
      clock: clock == began.clock ? theirs.clock : clock,
      zone: zone == began.zone ? theirs.zone : zone,
    );
  }

  /// Without a place that its bot is not in: the owner chooses another.
  RoutineDraft placedIn(ClientState state) =>
      channelId == null || (channelById(state, channelId!)?.botIds.contains(botId) ?? false)
      ? this
      : RoutineDraft(text: text, name: name, botId: botId, placeLost: true, days: days, clock: clock, zone: zone);

  /// The routine that it says, or null while something misses.
  RoutinePlan? planIn(ClientState state) {
    final (bot, time) = (botId, this.time);
    final channel = channelId ?? (bot == null ? null : channelOfBot(state, bot)?.channelId);
    final zone = this.zone ?? state.routines.zone;
    if (missing != null || bot == null || time == null || channel == null || zone == null) return null;
    return RoutinePlan(
      name: name,
      text: text,
      botId: bot,
      channelId: channel,
      schedule: WeeklySchedule(
        days: [
          for (final (i, day) in WeekdayKnown.values.indexed)
            if (days.contains(i + 1)) day,
        ],
        hour: time.hour,
        minute: time.minute,
        zone: zone,
      ),
    );
  }

  /// The first thing that misses, in the order of the page.
  RoutineField? get missing => isBlank(text)
      ? RoutineField.text
      : botId == null
      ? RoutineField.bot
      : days.isEmpty
      ? RoutineField.days
      : time == null
      ? RoutineField.clock
      : placeLost
      ? RoutineField.place
      : isBlank(name)
      ? RoutineField.name
      : null;

  @override
  bool operator ==(Object other) =>
      other is RoutineDraft &&
      other.text == text &&
      other.name == name &&
      other.botId == botId &&
      other.channelId == channelId &&
      other.placeLost == placeLost &&
      setEquals(other.days, days) &&
      (other.clock == clock || time != null && other.time == time) &&
      other.zone == zone;
  @override
  int get hashCode => Object.hash(text, name, botId, channelId, placeLost, zone);
}

enum RoutineField {
  text,
  bot,
  days,
  clock,
  place,
  name;

  String get says => switch (this) {
    text => routineWords.missingText,
    bot => routineWords.missingBot,
    days => routineWords.missingDay,
    clock => routineWords.missingHour,
    place => routineWords.missingPlace,
    name => routineWords.missingName,
  };
}

/// The forms that are open, by their routine; null: that of a new one. A form that went away while the service was
/// asked stays here until it is known what came of it.
final class RoutineDrafts {
  final open = <RoutineId?, RoutineDraft>{};

  /// What each one began from, and the writing of the routine that the owner saw.
  final began = <RoutineId?, ({RoutineDraft draft, int revision})>{};

  /// The owner wrote something in it that is nowhere else.
  bool isChanged(RoutineId? id) => open[id] != null && open[id] != began[id]?.draft;

  void drop(RoutineId? id) {
    open.remove(id);
    began.remove(id);
  }
}
