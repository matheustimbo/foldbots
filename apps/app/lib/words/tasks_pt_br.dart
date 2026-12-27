import 'package:foldbots_client/foldbots_client.dart';

String _steps(int n) => n == 1 ? '1 passo' : '$n passos';

/// The sentences about the tasks of the bots, which the React app does not show. They are apart from `pt_br.dart`, which
/// has the words of that app and no other. A `name`, a `title` and a step arrive isolated in what is seen, and as they
/// are in what is only read aloud.
class TaskWords {
  const TaskWords();

  String get all => 'Tarefas';
  String get one => 'Tarefa';

  /// In the place of a title, or of a step, with nothing to be seen in it.
  String get untitled => 'Tarefa sem nome';
  String get unnamedStep => 'Passo sem nome';

  // How it is, in a few words

  String step(int at, int of) => 'Passo $at de $of';
  String get working => 'Trabalhando';
  String get waitsForYou => 'Espera sua resposta';
  String stepsLeft(int n) => 'Parou com ${_steps(n)} por fazer';
  String get waitsForLimit => 'Espera o limite do Claude';
  String get waitsTurn => 'Espera a vez';
  String get triesAgain => 'Vai tentar de novo';
  String paused(String name) => '$name está em pausa';
  String get offline => 'O computador não responde';

  /// Stopped by what this version does not know.
  String get stopped => 'Parada';
  String get done => 'Concluída';
  String get failed => 'Não deu certo';
  String get cancelled => 'Cancelada';

  /// Ended in a way that this version does not know.
  String get ended => 'Terminada';

  // The strip over the field, and the line at the end

  String botsWithTasks(int n) => '$n bots com tarefas';
  String botsWait(int n) => '$n bots esperam sua resposta';
  String stoppedEarly(String name) => '$name parou antes do fim';
  String botsStoppedEarly(int n) => '$n bots pararam antes do fim';
  String moreOpen(int n) => n == 1 ? 'Mais 1 tarefa aberta' : 'Mais $n tarefas abertas';
  String get see => 'Ver a tarefa';
  String get cancel => 'Cancelar';
  String endLine(TaskOutcome? outcome) => switch (outcome) {
    TaskOutcomeDone() => 'Tarefa concluída',
    FailedTask() => failed,
    TaskOutcomeCancelled() => cancelled,
    _ => 'Tarefa terminada',
  };

  // The list

  String get waiting => 'Espera você';
  String get underWay => 'Em andamento';
  String get finished => 'Terminadas';
  String get allBots => 'Todos os bots';
  String get of => 'Tarefas de';
  String filter(String now) => 'Tarefas de: $now';
  String get none => 'Nenhuma tarefa ainda';
  String get noneHint =>
      'Peça algo com mais de uma etapa a um bot. Se ele dividir o trabalho em passos, a tarefa aparece aqui.';
  String noneOf(String name) => 'Nada de $name aqui';
  String noneOfHint(String name) => 'Os pedidos com passos feitos a $name aparecem nesta lista.';
  String get loading => 'Buscando as tarefas…';
  String notRead(String reason) => 'As tarefas não vieram. $reason';
  String get older => 'Ver tarefas mais antigas';

  // The page of one

  String get back => 'Voltar às tarefas';
  String get backToTalk => 'Voltar à conversa';
  String get gone => 'Essa tarefa não está mais aqui';
  String get goneHint => 'Ela sai da lista quando o canal ou a conversa dela é apagada.';
  String get yourRequest => 'Seu pedido';
  String countedBy(String name) => 'Passos, contados por $name';
  String doneOf(int done, int of) => '$done de $of ${done == 1 ? 'feito' : 'feitos'}';
  String get openTalk => 'Abrir a conversa';

  String get now => 'agora';
  String get held => 'parado';
  String resumedAt(String time) => 'Retomada $time';

  /// Of a step, read aloud after its words.
  String get stepDone => 'feito';
  String get stepLater => 'falta';
  String get stepFailed => 'não terminou';

  String asksHead(String name) => '$name espera sua resposta';
  String asks(String? question) =>
      '${question == null ? '' : '“$question” '}A tarefa continua assim que você responder.';
  String get answer => 'Responder';
  String leftHead(int n) => n == 1 ? 'Falta 1 passo' : 'Faltam $n passos';
  String left(String name) =>
      '$name parou antes do fim. Pode ter deixado uma pergunta na conversa. Responda lá para a tarefa continuar.';
  String get limitHead => 'O limite do Claude acabou';
  String limit(String name) =>
      'A sua assinatura chegou ao limite de uso. $name continua de onde parou quando ele voltar. '
      'Você não precisa fazer nada.';
  String turn(String name, {required bool begun}) =>
      '$name está respondendo em outra conversa. Esta tarefa ${begun ? 'continua' : 'começa'} em seguida.';
  String again(String name) => 'A última tentativa não chegou ao fim. $name tenta de novo em seguida.';
  String get pausedSays => 'A tarefa continua de onde parou quando você retomar.';
  String resume(String name) => 'Retomar $name';
  String get offlineSays => 'A tarefa continua sozinha quando ele voltar. Veja se está ligado.';
  String get stoppedHead => 'A tarefa está parada';
  String get stoppedSays => 'Esta versão do app não conhece o motivo. A conversa pode ter mais.';
  String get doneSays => 'O resultado está na conversa.';
  String get seeResult => 'Ver o resultado';

  /// [step]: the one it was at, when it had steps left.
  String failedSays(String name, {required int tries, required int? step, required int done, bool? saidWhy}) {
    final tried = tries > 1 ? '$name tentou $tries vezes' : null;
    final stopped = step == null ? null : 'parou no passo $step';
    final what = switch ((tried, stopped)) {
      (null, null) => '$name não terminou.',
      (final tried?, null) => '$tried.',
      (null, final stopped?) => '$name $stopped.',
      (final tried?, final stopped?) => '$tried e $stopped.',
    };
    final why = switch (saidWhy) {
      null => '',
      true => ' O motivo está na conversa.',
      false => ' Não deixou mensagem com o motivo.',
    };
    return '$what ${kept(done)}$why';
  }

  String get seeWhy => 'Ver o que houve';

  // One that failed, and the bot wrote nothing of it
  String silentHead(String name) => '$name parou sem dizer por quê';
  String silentSays({required int tries, required int? step, required String? at, required int done}) {
    final stopped = step == null ? null : 'arou no passo $step${at == null ? '' : ', “$at”'}';
    final what = switch ((tries > 1, stopped)) {
      (true, final stopped?) => 'Tentou $tries vezes e p$stopped. ',
      (true, null) => 'Tentou $tries vezes. ',
      (false, final stopped?) => 'P$stopped. ',
      (false, null) => '',
    };
    return '$what${kept(done)}';
  }

  String get askWhy => 'Perguntar o que houve';
  String asksWhy(String? name) =>
      '${name == null ? 'O' : '$name, o'} que houve? Veja se dá para continuar de onde parou.';
  String cancelledSays(int done) => '${kept(done)} O resto não foi feito.';
  String get endedHead => 'A tarefa terminou';
  String get endedSays => 'Esta versão do app não sabe dizer como. A conversa tem o que o bot respondeu.';

  String kept(int done) => switch (done) {
    0 => 'O que já estava feito ficou na pasta.',
    1 => 'O passo feito ficou na pasta.',
    _ => 'Os $done passos feitos ficaram na pasta.',
  };

  // Cancelling it

  String get cancelTask => 'Cancelar a tarefa';
  String asksCancel(String title) => 'Cancelar “$title”?';
  String stopsNow(String name, int? step) =>
      '$name para agora${step == null ? '' : ', no meio do passo $step'}. $keepsDone';
  String get keepsDone => 'O que já foi feito fica na pasta. Nada é desfeito.';
  String get notBegun => 'Ainda não começou, e nada mudou na pasta.';
  String moreDone(int n) => 'e mais $n passos feitos';
  String half(String step) => '“$step” pode ficar pela metade.';
  String get goOn => 'Deixar continuar';
  String get keep => 'Manter a tarefa';
  String get cancelling => 'Cancelando…';
  String get notKnownYet => 'O serviço ainda não disse se cancelou.';
  String notCancelled(String reason) => 'A tarefa não foi cancelada. $reason';
  String get wasCancelled => 'Tarefa cancelada.';
  String get cancelAgain => 'Aperte de novo para cancelar a tarefa.';

  // Before an update

  String stop(int n) => n == 1 ? '1 tarefa vai parar e continuar depois' : '$n tarefas vão parar e continuar depois';
  String goOnAfter(int n) => n == 1
      ? 'Ela volta sozinha do passo em que estava, assim que a atualização terminar.'
      : 'Elas voltam sozinhas do passo em que estavam, assim que a atualização terminar.';
  String get seeAll => 'Ver as tarefas';

  /// On the profile of a bot: how many of its tasks go on.
  String open(int n) => n == 0 ? 'nenhuma em andamento' : '$n em andamento';
}

const taskWords = TaskWords();
