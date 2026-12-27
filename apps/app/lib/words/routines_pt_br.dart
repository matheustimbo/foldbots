import 'package:foldbots_client/foldbots_client.dart';

const _days = ['segunda', 'terça', 'quarta', 'quinta', 'sexta', 'sábado', 'domingo'];
const _short = ['seg', 'ter', 'qua', 'qui', 'sex', 'sáb', 'dom'];
const _months = ['jan', 'fev', 'mar', 'abr', 'mai', 'jun', 'jul', 'ago', 'set', 'out', 'nov', 'dez'];

String _list(List<String> all) => all.length < 2 ? all.join() : '${all.take(all.length - 1).join(', ')} e ${all.last}';

String _two(int n) => '$n'.padLeft(2, '0');
DateTime? _local(Timestamp at) => DateTime.tryParse(at.value)?.toLocal();
int _daysAhead(DateTime at, DateTime now) =>
    DateTime.utc(at.year, at.month, at.day).difference(DateTime.utc(now.year, now.month, now.day)).inDays;
String _date(DateTime at, DateTime now) =>
    [at.day, _months[at.month - 1], if (at.year != now.year) at.year].join('\u00A0');

/// Of a day from Monday, 1 to 7, in full, and as the letter of its button.
String dayName(int day) => _days[day - 1];
String dayLetter(int day) => 'STQQSSD'[day - 1];

/// The first letter as at the start of a sentence.
String capital(String text) => text.isEmpty ? text : '${text[0].toUpperCase()}${text.substring(1)}';

/// "8h", "8h30".
String hourSays(int hour, int minute) => minute == 0 ? '${hour}h' : '${hour}h${_two(minute)}';

/// "às 8h", "à 1h".
String atHour(int hour, int minute) => '${hour == 1 ? 'à' : 'às'} ${hourSays(hour, minute)}';

/// The days of a schedule from Monday, 1 to 7, or null when this version does not know one of them.
List<int>? daysOf(WeeklySchedule schedule) {
  if (schedule.days.any((day) => day is! WeekdayKnown)) return null;
  return [
    for (final (i, day) in WeekdayKnown.values.indexed)
      if (schedule.days.contains(day)) i + 1,
  ];
}

/// "de segunda a sexta", "todo dia", "toda segunda", "seg, qua e sex". Nothing without a day.
String daysSay(List<int> days) => switch (days) {
  [] => '',
  [final only] => '${only > 5 ? 'todo' : 'toda'} ${_days[only - 1]}',
  _ when days.length == 7 => 'todo dia',
  [1, 2, 3, 4, 5] => 'de segunda a sexta',
  _ => _list([for (final day in days) _short[day - 1]]),
};

/// "de segunda a sexta às 8h", or null for a schedule that this version cannot tell.
String? scheduleSays(RoutineSchedule schedule) => switch (schedule) {
  WeeklySchedule(:final hour, :final minute) => switch (daysOf(schedule)) {
    null || [] => null,
    final days => '${daysSay(days)} ${atHour(hour, minute)}',
  },
  _ => null,
};

/// When a routine runs next, by the clock of this device: "hoje às 8h", "segunda às 8h", "quinta que vem às 8h".
String nextSays(Timestamp at, DateTime now) => switch (_local(at)) {
  null => '',
  final date => nextOn(date, now),
};

/// As [nextSays], of a time of this device's clock.
String nextOn(DateTime date, DateTime now) {
  final day = switch (_daysAhead(date, now.toLocal())) {
    <= 0 => 'hoje',
    1 => 'amanhã',
    < 7 => _days[date.weekday - 1],
    7 => '${_days[date.weekday - 1]} que vem',
    _ => 'em ${_date(date, now.toLocal())}',
  };
  return '$day ${atHour(date.hour, date.minute)}';
}

/// The day of a run: "hoje", "ontem", "terça", "sexta, 8 mai".
String runDay(Timestamp at, DateTime now) {
  final date = _local(at);
  if (date == null) return '';
  final day = _days[date.weekday - 1];
  return switch (-_daysAhead(date, now.toLocal())) {
    <= 0 => 'hoje',
    1 => 'ontem',
    < 7 => day,
    _ => '$day, ${_date(date, now.toLocal())}',
  };
}

/// Of a time that is due: "às 8h", with its day when that is not the day of [ran].
String dueSays(Timestamp due, Timestamp? ran, DateTime now) {
  final date = _local(due);
  if (date == null) return '';
  final other = ran == null ? now.toLocal() : _local(ran);
  final clock = atHour(date.hour, date.minute);
  if (other == null || _daysAhead(date, other) == 0) return clock;
  return '${runDay(due, now)}, $clock';
}

/// "3 min", "1 h 20 min".
String workedSays(int seconds) {
  final minutes = (seconds / 60).round();
  if (minutes < 1) return 'menos de 1 min';
  final (hours, rest) = (minutes ~/ 60, minutes % 60);
  return [if (hours > 0) '$hours h', if (rest > 0) '$rest min'].join(' ');
}

const _zones = {
  'America/Sao_Paulo': 'Brasília',
  'America/Bahia': 'Salvador',
  'America/Belem': 'Belém',
  'America/Maceio': 'Maceió',
  'America/Araguaina': 'Araguaína',
  'America/Cuiaba': 'Cuiabá',
  'America/Eirunepe': 'Eirunepé',
  'America/Santarem': 'Santarém',
  'America/New_York': 'Nova York',
  'Europe/Lisbon': 'Lisboa',
  'Europe/London': 'Londres',
};

/// A zone in plain words: "Horário de Brasília". The names of the zones are those of cities, in English: one that is
/// not in the list above says its city as it is there.
String zoneSays(ZoneName zone) {
  final raw = zone.value;
  if (_zones[raw] case final city?) return 'Horário de $city';
  if (raw == 'UTC' || raw.endsWith('/UTC') || raw.startsWith('Etc/')) {
    return raw.startsWith('Etc/GMT') ? 'Horário $raw' : 'Horário universal (UTC)';
  }
  final city = raw.split('/').last.replaceAll('_', ' ');
  return 'Horário de $city';
}

/// The sentences about the routines, which the React app does not show. Names arrive isolated in what is seen, and as
/// they are in what is only read aloud.
class RoutineWords {
  const RoutineWords();

  String get all => 'Rotinas';
  String get one => 'Rotina';
  String get create => 'Nova rotina';

  /// In the place of a name with nothing to be seen in it.
  String get unnamed => 'Rotina sem nome';

  /// A schedule of a kind that this version does not know.
  String get unknownTimes => 'Em horários que esta versão do app não sabe dizer';

  // The list

  String get needsYou => 'Precisam de você';
  String get active => 'Ativas';
  String get paused => 'Em pausa';

  /// In a state that this version does not know.
  String get others => 'Outras';
  String get allBots => 'Todos os bots';
  String get of => 'Rotinas de';
  String filter(String now) => 'Rotinas de: $now';
  String next(String when) => 'Próxima vez: $when';
  String get loading => 'Buscando as rotinas…';
  String notRead(String reason) => 'As rotinas não vieram. $reason';
  String noneOf(String name) => '$name não tem rotinas';
  String get firstHead => 'Sua primeira rotina';
  String get firstSays => 'Um bot pode fazer um pedido seu sozinho, nos dias e na hora que você escolher.';
  String get startWith => 'Comece por um exemplo';

  // How it is, in a few words

  String get pausedByFailures => 'Pausada depois de 3 falhas';
  String pausedByLeaving(String name) => 'Pausada: $name saiu do canal';
  String get pausedByRemoval => 'Pausada: o canal foi apagado';
  String get waitsForYou => 'Espera sua resposta';
  String get runsNow => 'Rodando agora';
  String get waitsTurn => 'Esperando a vez';

  // The page of one

  String get back => 'Voltar às rotinas';
  String get backToTalk => 'Voltar à conversa';
  String get gone => 'Essa rotina não está mais aqui';
  String get goneHint => 'Ela pode ter sido removida em outro aparelho, ou junto com o bot dela.';
  String get request => 'Pedido';
  String get when => 'Quando';
  String get nextTime => 'Próxima vez';
  String get result => 'Resultado';
  String inTalk(String name) => 'Na conversa com $name';
  String inChannel(String name) => 'Em $name';
  String get placeGone => 'Em um lugar que não existe mais';

  /// The hour of the plan, by the clock of this device, where it is [days] later than there.
  String here(int hour, int minute, [int days = 0]) {
    final day = switch (days) {
      0 => '',
      < 0 => ' do dia anterior',
      _ => ' do dia seguinte',
    };
    return '${hourSays(hour, minute)}$day neste aparelho';
  }

  String get pauseIt => 'Pausar';
  String get resume => 'Retomar';
  String get edit => 'Editar';
  String get runNow => 'Rodar agora';
  String get runNowHint => 'Uma vez. O próximo horário não muda.';
  String get runPausedHint => 'Uma vez. A rotina continua em pausa.';
  String get runningHint => 'Espere terminar para rodar de novo.';
  String get turnHint => 'Começa assim que o bot puder.';
  String get awaitsHint => 'O bot fez uma pergunta na conversa. A rotina só roda de novo depois da resposta.';
  String get stepsLeftHint =>
      'O bot parou com passos por fazer e pode ter perguntado algo na conversa. A rotina só roda de novo depois da resposta.';
  String get asking => 'Um momento…';
  String get notKnownYet => 'O serviço ainda não respondeu.';
  String get last => 'Últimas vezes';
  String get never => 'Ainda não rodou.';
  String get older => 'Ver mais antigas';
  String get loadingRuns => 'Buscando as últimas vezes…';
  String runsNotRead(String reason) => 'As últimas vezes não vieram. $reason';

  String get pausedHead => 'Em pausa';
  String get pausedSays => 'Não roda até você retomar. Os horários que passarem não contam como falta.';
  String get failuresHead => 'Pausada depois de 3 falhas seguidas';
  String get failuresSays =>
      'Veja nas últimas vezes o que houve. Resolva isso, teste com “Rodar agora” e depois retome.';
  String talkTo(String name) => 'Falar com $name';
  String leftHead(String name, String? channel) => 'Pausada: $name saiu de ${channel ?? 'onde ela rodava'}';
  String get removedHead => 'Pausada: o canal foi apagado';
  String get lostSays => 'A rotina entregava o resultado lá. Escolha outro lugar para ela voltar.';
  String get choosePlace => 'Escolher outro lugar';
  String asksHead(String name) => '$name espera sua resposta';
  String get answer => 'Responder';

  // The last times

  String several(List<String> days, String clock) => '${capital(_list(days))}, $clock';
  String many(int n, String since) => '$n vezes desde $since';
  String late(String due, String? why) =>
      'Rodou atrasada. Era para ${_the(due)}.${why == null ? '' : ' ${capital(why)}.'}';
  String missed(String? why) => why == null ? 'Não rodou.' : 'Não rodou: $why.';
  String stoppedAt(int step, int of) => 'Rodou, mas parou no passo $step de $of';
  String get doneInTalk => 'Resultado na conversa';
  String doneIn(String channel) => 'Resultado em $channel';
  String failed(String? words) => 'Não deu certo${words == null ? '' : ': $words'}';
  String get cancelled => 'Cancelada antes do fim';
  String get endedUnknown => 'Terminada';
  String get running => 'Rodando';
  String get byYou => 'A seu pedido';
  String get byYouToo => 'a seu pedido';

  /// What stopped a run that goes on, when it is not at work.
  String get held => 'Parada no meio';

  String why(RunObstacle why, String name) => switch (why) {
    RunObstacleKnown.computerOff => 'o computador estava desligado',
    RunObstacleKnown.botPaused => '$name estava em pausa',
    RunObstacleKnown.botBusy => '$name passou o dia em outro trabalho',
    RunObstacleKnown.lastRunAwaitsOwner => 'a vez anterior ainda esperava você',
    RunObstacleKnown.lastRunOpen => 'a vez anterior ainda não tinha terminado',
    RunObstacleKnown.othersRunning => 'outras rotinas estavam rodando',
    RunObstacleKnown.usageLimit => 'o limite do Claude tinha acabado',
    RunObstacleKnown.spaceFull => 'não havia espaço para guardar',
    RunObstacleKnown.routinePaused => 'a rotina estava em pausa',
    RunObstacleKnown.botLeftChannel => '$name saiu do canal',
    RunObstacleKnown.channelRemoved => 'o canal foi apagado',
    RunObstacleKnown.planChanged => 'você mudou a rotina antes',
    _ => '',
  };

  /// Of a run that began late: the bot was at work for a while, and not all day.
  String lateBusy(String name) => '$name estava em outro trabalho';

  /// "as 8h", after "para". With a day before it, it stays as it is.
  static String _the(String due) => switch (due) {
    _ when due.startsWith('às ') => 'as ${due.substring(3)}',
    _ when due.startsWith('à ') => 'a ${due.substring(2)}',
    _ => due,
  };

  // In the conversation

  /// Under the words of a routine. [due] is "às 8h".
  String wasDue(String due, String? why) => 'Era para ${_the(due)}.${why == null ? '' : ' ${capital(why)}.'}';

  /// Whose name is not sure.
  String get theBot => 'o bot';
  String writtenBy(String name) => 'Rotina $name';
  String open(String name) => 'Abrir a rotina $name';

  // The form

  String get editTitle => 'Editar rotina';
  String get what => 'O que fazer';
  String get whatHint => 'Ex.: Resuma o que mudou no projeto desde ontem';
  String get who => 'Quem faz';
  String get changeBot => 'Trocar o bot';
  String get weekdays => 'Dias da semana';
  String get workdays => 'Dias úteis';
  String get everyDay => 'Todo dia';
  String get hour => 'Hora';
  String get hourHint => 'Por exemplo, 8:30';
  String get zone => 'Fuso horário';
  String get computers => 'O do computador';
  String get routines => 'O desta rotina';
  String get onceADay => 'Uma rotina roda no máximo uma vez por dia.';
  String get onChange => 'Quando algo mudar';
  String get onChangeLater => 'Ainda não disponível. Por enquanto, só por horário.';
  String get where => 'Onde contar o resultado';
  String get theTalk => 'Na conversa com o bot';
  String get name => 'Nome';
  String get nameHint => 'Ex.: Resumo da manhã';
  String get noDay => 'Sem dia escolhido';
  String sum(String when, String? channel) =>
      channel == null ? '${capital(when)}, aqui na nossa conversa.' : '${capital(when)}, em $channel.';
  String get make => 'Criar rotina';
  String get making => 'Criando…';
  String get save => 'Salvar';
  String get saving => 'Salvando…';
  String get again => 'Tentar de novo';
  String get fromNext => 'Vale a partir da próxima vez.';
  String get goesOn => 'Ao salvar, a rotina volta a rodar.';
  String get staysPaused => 'A rotina continua em pausa.';
  String get missingText => 'Escreva o que o bot deve fazer.';
  String get missingBot => 'Escolha quem faz.';
  String get missingDay => 'Escolha pelo menos um dia.';
  String get missingHour => 'Escreva uma hora de 0:00 a 23:59.';
  String get missingPlace => 'Escolha onde contar o resultado.';
  String get missingName => 'Dê um nome à rotina.';
  String get noBots => 'Você ainda não tem um bot para fazer uma rotina.';
  String get cannotEdit => 'Esta versão do app não conhece os horários desta rotina, e por isso não consegue mudá-la.';
  String notMade(String reason) => 'A rotina não foi criada. $reason';
  String notSaved(String reason) => 'A rotina não foi salva. $reason';
  String get kept => 'O que você escreveu continua aqui.';
  String get changedHead => 'Esta rotina mudou em outro aparelho';
  String get changedSays => 'O que você escreveu continua aqui. O que foi salvo lá é isto:';
  String get useTheirs => 'Usar o que foi salvo lá';
  String get keepMine => 'Ficar com o que escrevi';
  String get restIsTheirs => 'O resto ficou como foi salvo lá. Confira antes de salvar.';
  String get choose => 'Escolha antes com qual das duas ficar.';
  String get goneSays => 'Esta rotina foi removida em outro aparelho. Se quiser, crie de novo com o que está aqui.';

  // Leaving the form

  String get leaveNew => 'Sair sem criar a rotina?';
  String get leaveEdit => 'Sair sem salvar a rotina?';
  String get leaveSays => 'O que você escreveu se perde.';
  String get stay => 'Continuar editando';
  String get leave => 'Sair sem salvar';

  // What does not come back

  String get remove => 'Remover a rotina';
  String asksRemove(String name) => 'Remover “$name”?';
  String get removeSays => 'Ela não roda mais. O que já foi feito e as mensagens dela continuam na conversa.';
  String get removeRunning => 'O trabalho de agora vai até o fim.';
  String get keep => 'Manter';
  String get removing => 'Removendo…';
  String get removeAgain => 'Aperte de novo para remover a rotina.';

  // What came of it

  String get wasPaused => 'Em pausa.';
  String wasResumed(String? next) => next == null ? 'Retomada.' : 'Retomada. Próxima vez: $next.';
  String get wasMade => 'Rotina criada.';
  String wasSaved(String? next) => next == null ? 'Salvo.' : 'Salvo. Próxima vez: $next.';
  String get wasRemoved => 'Rotina removida.';
  String notRemoved(String reason) => 'A rotina não foi removida. $reason';
  String ended(String name) => '$name: terminou.';
  String endedBadly(String name) => '$name: não deu certo.';

  // On the profile of a bot

  String count(int all, int paused) => all == 0
      ? 'Nenhuma'
      : paused == 0
      ? (all == 1 ? '1 rotina' : '$all rotinas')
      : (paused == 1 ? '1 pausada' : '$paused pausadas');

  // Written on another device

  String noticeNew(String name) => 'Rotina nova: $name';
  String noticeChanged(String name) => 'Rotina mudada: $name';
  String noticeUnder(String device, String when, {required bool isNew, required String? runs}) =>
      '${isNew ? 'Criada' : 'Mudada'} no aparelho $device, $when.${runs == null ? '' : ' $runs.'} '
      'Se não foi você, remova a rotina e tire o aparelho.';
  String noticeRuns(String bot, String when) => '$bot roda $when';
  String get see => 'Ver a rotina';
  String get dismiss => 'Dispensar';
}

const routineWords = RoutineWords();
