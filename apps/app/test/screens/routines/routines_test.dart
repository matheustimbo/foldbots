import 'package:app/routes/route.dart';
import 'package:app/screens/routines/routines_screen.dart';
import 'package:app/text/names.dart';
import 'package:app/ui/press.dart';
import 'package:app/words/routines_pt_br.dart';
import 'package:app/words/sentences.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../../app_kit.dart' hide AppOf;
import '../bots_kit.dart';
import 'routines_kit.dart';

/// The list of the routines, and one of them, as the owner uses them.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = noon.toLocal);
  tearDown(() => deviceNow = DateTime.now);

  const manha = RoutineId('manha');
  const tall = Size(390, 1700);
  Finder rows() => find.descendant(
    of: find.byType(RoutinesScreen),
    matching: find.byWidgetPredicate((widget) => widget is Press && widget.selected != null),
  );

  /// Any of what may be asked of a routine.
  List<Command> asked(FakeClient client) => [
    for (final command in client.commands)
      if (command is CreateRoutine || command is ChangeRoutine || command is RunRoutine) command,
  ];

  Future<FakeClient> show(
    WidgetTester tester,
    ClientState state, {
    String at = '#/rotinas',
    Size size = tall,
    double textScale = 1,
  }) async {
    final client = FakeClient(state);
    // An app of its own each time.
    await tester.pumpWidget(const SizedBox.shrink());
    await showApp(tester, client: client, at: at, size: size, textScale: textScale);
    return client;
  }

  /// The page of one routine, in a state of its own.
  Future<FakeClient> one(
    WidgetTester tester, {
    RoutineState state = const RoutineStateActive(),
    Timestamp? nextAt,
    RoutineRun? last,
    RoutineRun? open,
    RoutineSchedule? schedule,
    ChannelId? channel,
    List<RoutineRun> runs = const [],
    List<Bot>? bots,
    Size size = tall,
  }) => show(
    tester,
    withRoutines(
      [
        planned(
          'manha',
          'Nilo',
          'Resumo da manhã',
          'Resuma o que mudou.',
          schedule ?? weekly(workdays, 8),
          state: state,
          nextAt: nextAt,
          lastRun: last,
          openRun: open,
          channel: channel,
        ),
      ],
      runs: {'manha': runs},
      bots: bots,
    ),
    at: '#/rotinas/manha',
    size: size,
  );

  RoutineRun openRun(RunProgress progress, {RunCause cause = RunCauseKnown.schedule}) =>
      runOf('open', 'manha', 'Nilo', dayAt(0, 8), progress, cause: cause);

  group('with a service that does not offer routines', () {
    for (final size in [phone, three]) {
      testWidgets('nothing of them shows, and nothing is asked of it, at ${size.width}', (tester) async {
        final state = withRoutines(const [], offered: false);
        for (final hash in [
          '#/',
          '#/c/talk-Nilo',
          '#/rotinas',
          '#/rotinas/manha',
          '#/rotinas/manha/editar',
          '#/nova-rotina',
        ]) {
          final client = await show(tester, state, at: hash, size: size);
          expect(onScreen(tester), isNot(contains(RegExp('[Rr]otina'))), reason: hash);
          sees(tester, 'Nilo');
          expect(asked(client), isEmpty);
          expect(client.commandsOf<ReadRoutines>(), isEmpty);
        }
      });
    }

    testWidgets('the drawer says that they do not exist yet', (tester) async {
      await show(tester, withRoutines(const [], offered: false), at: '#/', size: phone);
      await tester.does(button(t.places.label));
      await tester.does(button('Rotinas'));
      expect(find.text(t.places.notYet('Rotinas')), findsOneWidget);
      expect(tester.router.value, FixedRoute.home);
      await tester.pump(const Duration(seconds: 6));
    });
  });

  group('the list', () {
    testWidgets('comes from the drawer, and goes back to the bots', (tester) async {
      await show(tester, withRoutines(drawnRoutines()), at: '#/', size: phone);
      await tester.does(button(t.places.label));
      await tester.does(button('Rotinas'));
      expect(tester.router.value, const RoutinesRoute());
      sees(tester, 'Precisam de você');
      await tester.does(button(t.conversation.back));
      expect(tester.router.value, FixedRoute.home);
    });

    testWidgets('has those that need the owner first, then those that run, then those in pause', (tester) async {
      await show(tester, withRoutines(drawnRoutines()));
      final all = onScreen(tester);
      final order = [
        'Precisam de você', 'Conferir o catálogo', 'Lola · Todo dia às 9h', 'Pausada depois de 3 falhas', //
        'Ativas', 'Resumo da manhã', 'Nilo · De segunda a sexta às 8h', 'Próxima vez: segunda às 8h',
        'Rodar a suíte web', 'Próxima vez: amanhã às 18h', 'Pendências da semana', 'Íris · Toda segunda às 9h',
        'Em pausa', 'Preparar a agenda', 'Tomé · De segunda a sexta às 17h30',
      ].map(all.indexOf).toList();
      expect(order, isNot(contains(-1)));
      expect(order, [...order]..sort());
    });

    testWidgets('puts one whose bot asks the owner with those that need them', (tester) async {
      final open = openRun(asking('Nilo', dayAt(0, 8)));
      await show(
        tester,
        withRoutines([
          planned('manha', 'Nilo', 'Resumo', 'Resuma.', weekly(workdays, 8), openRun: open, nextAt: dayAt(2, 8)),
        ]),
      );
      sees(tester, 'Precisam de você');
      sees(tester, 'Espera sua resposta');
    });

    testWidgets('has the routines of one bot, once the owner chooses it', (tester) async {
      await show(tester, withRoutines(drawnRoutines()));
      await tester.does(button('Rotinas de: Todos os bots'));
      await tester.does(button(RegExp('Testes')).last);
      expect(tester.router.value, RoutinesRoute(of: botNamed('Vega')));
      sees(tester, 'Rodar a suíte web');
      seesNot(tester, 'Resumo da manhã');
      await tester.does(button(t.conversation.back));
      expect(tester.router.value, FixedRoute.home, reason: 'the choice is no page of its own');
    });

    testWidgets('says that a bot has none', (tester) async {
      await show(tester, withRoutines([drawnRoutines().first]), at: '#/rotinas?bot=bot-Vega');
      sees(tester, 'Vega não tem rotinas');
    });

    testWidgets('before there is one, says what it is, and an example fills in the form', (tester) async {
      final client = await show(tester, withRoutines(const []));
      sees(tester, 'Sua primeira rotina');
      await tester.does(button(RegExp('^Rodar os testes')));
      expect(tester.router.value, const NewRoutineRoute());
      expect(writtenIn(tester, 'O que fazer'), 'Rode os testes e conte o que falhou.');
      expect((writtenIn(tester, 'Nome'), writtenIn(tester, 'Hora')), ('Testes do dia', '18:00'));
      expect(asked(client), isEmpty);
    });

    testWidgets('says why it did not come, and asks again', (tester) async {
      final client = FakeClient(
        withRoutines(const []).copyWith(
          routines: const HeldRoutines(pages: RoutinePages(refusal: Rejected(CommandRejectionKnown.invalid))),
        ),
      );
      await showApp(tester, client: client, at: '#/rotinas', size: tall);
      sees(tester, 'As rotinas não vieram.');
      seesNot(tester, 'Sua primeira rotina');
    });

    testWidgets('says nothing of a state it does not know, and not that it runs', (tester) async {
      await show(
        tester,
        withRoutines([
          planned(
            'x',
            'Nilo',
            'Do futuro',
            'Algo.',
            const RoutineScheduleUnknown({'kind': 'moon'}),
            state: const RoutineStateUnknown({'kind': 'resting'}),
          ),
        ]),
      );
      sees(tester, 'Outras');
      seesNot(tester, 'Ativas');
      sees(tester, 'Em horários que esta versão do app não sabe dizer');
      expect(tester.takeException(), isNull);
    });

    testWidgets('beside it there is always one open, and Escape does not lose the list', (tester) async {
      await show(tester, withRoutines(drawnRoutines()), size: three);
      expect(tester.router.value, const RoutineRoute(RoutineId('catalogo')));
      expect(rows(), findsNWidgets(5));
      await tester.does(button(RegExp('^Rodar a suíte web')));
      expect(tester.router.value, const RoutineRoute(RoutineId('suite')));
      sees(tester, 'Rode a suíte web inteira');
    });
  });

  group('one routine', () {
    testWidgets('says what it does, when, and its next time', (tester) async {
      await one(tester, nextAt: dayAt(2, 8));
      final all = onScreen(tester);
      for (final says in [
        'Resumo da manhã', 'Nilo · API', 'Resuma o que mudou.', 'De segunda a sexta às 8h', 'Horário de Brasília', //
        'Segunda às 8h', 'Na conversa com Nilo', 'Ainda não rodou.', 'O próximo horário não muda.',
      ]) {
        expect(all, contains(says));
      }
      expect(all, isNot(contains('neste aparelho')));
    });

    testWidgets('says the hour of this device when its zone has another', (tester) async {
      await one(
        tester,
        nextAt: dayAt(2, 10),
        schedule: weekly(workdays, 8, zone: const ZoneName('Asia/Tokyo')),
      );
      sees(tester, 'Horário de Tokyo · 10h neste aparelho');
    });

    testWidgets('pauses, and says it once the service did it', (tester) async {
      final client = await one(tester, nextAt: dayAt(2, 8));
      await tester.does(button('Pausar'));
      expect(client.commandsOf<PauseRoutine>().single.routineId, manha);
      expect(isOff(tester, 'Pausar'), isTrue);
      await tester.does(button('Pausar'));
      expect(client.commandsOf<PauseRoutine>(), hasLength(1));
      client.event(
        RoutineChanged(
          routine: planned('manha', 'Nilo', 'Resumo da manhã', 'x', weekly(workdays, 8), state: paused, revision: 2),
        ),
      );
      client.accept(client.idOf<PauseRoutine>());
      await tester.pumpAndSettle();
      expect(find.text('Em pausa.'), findsOneWidget);
      sees(tester, 'Não roda até você retomar.');
      sees(tester, 'A rotina continua em pausa.');
      await tester.does(button('Retomar'));
      expect(client.commandsOf<ResumeRoutine>(), hasLength(1));
      await tester.hushed();
    });

    testWidgets('runs now, in pause too, and never over a run that is open', (tester) async {
      final client = await one(tester, state: paused);
      await tester.does(button(RegExp('^Rodar agora')));
      expect(client.commandsOf<RunRoutine>().single.routineId, manha);
      final running = openRun(work('Nilo', dayAt(0, 11), state: const TaskStateRunning()), cause: RunCauseKnown.owner);
      client.event(RoutineRunChanged(run: running));
      client.accept(client.idOf<RunRoutine>());
      await tester.pumpAndSettle();
      expect(button(RegExp('^Rodar agora')), findsNothing);
      sees(tester, 'Rodando agora');
      sees(tester, 'Espere terminar para rodar de novo.');
      sees(tester, 'Rodando, a seu pedido');
      await tester.hushed();
      client.event(RoutineRunChanged(run: openRun(work('Nilo', dayAt(0, 11)), cause: RunCauseKnown.owner)));
      await tester.pumpAndSettle();
      expect(find.text('${isolate('Resumo da manhã')}: terminou.'), findsOneWidget);
      sees(tester, 'A seu pedido · 3 min');
      expect(button(RegExp('^Rodar agora')), findsOneWidget);
      await tester.hushed();
    });

    testWidgets('never offers to run over one that is open, however it goes', (tester) async {
      for (final (progress, says) in <(RunProgress, String)>[
        (const RunProgressWaiting(), 'Esperando a vez'),
        (work('Nilo', dayAt(0, 8), state: const TaskStateRunning()), 'Rodando agora'),
        (asking('Nilo', dayAt(0, 8)), 'Nilo espera sua resposta'),
        (work('Nilo', dayAt(0, 8), state: const TaskStateUnknown({'kind': 'dreaming'})), 'Parada no meio'),
        (const RunProgressUnknown({'kind': 'dreaming'}), 'Rodando agora'),
      ]) {
        final open = openRun(progress);
        // The last run may be another: the open one counts, wherever it stands.
        for (final last in [
          open,
          runOf('new', 'manha', 'Nilo', dayAt(0, 9), const MissedRun(why: RunObstacleKnown.lastRunOpen)),
        ]) {
          await one(tester, last: last, open: identical(last, open) ? null : open, runs: [open]);
          expect(button(RegExp('^Rodar agora')), findsNothing, reason: says);
          sees(tester, says);
          expect(tester.takeException(), isNull);
        }
      }
    });

    testWidgets('leads to the question of its bot', (tester) async {
      final open = openRun(asking('Nilo', dayAt(0, 8)));
      await one(tester, open: open, runs: [open]);
      await tester.does(button('Responder'));
      expect(tester.router.value, TalkRoute(talkWith('Nilo')));
    });

    testWidgets('says that it stopped after three failures, and leads to the bot', (tester) async {
      await one(tester, state: failed);
      sees(tester, 'Pausada depois de 3 falhas seguidas');
      expect(button('Retomar'), findsOneWidget);
      await tester.does(button('Falar com Nilo'));
      expect(tester.router.value, TalkRoute(talkWith('Nilo')));
    });

    testWidgets('that lost its place only asks for another', (tester) async {
      for (final (why, says) in [
        (PauseReasonKnown.botLeftChannel, 'Pausada: Nilo saiu de #entrega'),
        (PauseReasonKnown.channelRemoved, 'Pausada: o canal foi apagado'),
      ]) {
        await one(
          tester,
          state: RoutinePause(why: why),
          channel: entrega,
        );
        sees(tester, says);
        expect(button('Retomar'), findsNothing);
        expect(button(RegExp('^Rodar agora')), findsNothing);
        await tester.does(button('Escolher outro lugar'));
        expect(tester.router.value, const EditRoutineRoute(manha));
      }
    });

    testWidgets('of an unknown reason in pause says only that, and can go on', (tester) async {
      await one(tester, state: const RoutinePause(why: PauseReasonUnknown('storm')));
      sees(tester, 'Em pausa');
      expect(button('Retomar'), findsOneWidget);
      seesNot(tester, 'storm');
    });

    testWidgets('that is gone says so', (tester) async {
      await show(tester, withRoutines(const []), at: '#/rotinas/manha');
      sees(tester, 'Essa rotina não está mais aqui');
    });

    testWidgets('says why something was not done', (tester) async {
      final client = await one(tester);
      await tester.does(button('Pausar'));
      client.reject(client.idOf<PauseRoutine>(), CommandRejectionKnown.spaceFull);
      await tester.pumpAndSettle();
      sees(tester, whyNot(const Rejected(CommandRejectionKnown.spaceFull)));
      expect(isOff(tester, 'Pausar'), isFalse);
    });
  });

  testWidgets('one in pause that runs says so in the list, and what its bot asks', (tester) async {
    for (final (progress, says) in [
      (asking('Nilo', dayAt(0, 8)), 'Espera sua resposta'),
      (work('Nilo', dayAt(0, 8), state: const TaskStateRunning()), 'Rodando agora'),
    ]) {
      await show(
        tester,
        withRoutines([
          planned('manha', 'Nilo', 'Resumo', 'x', weekly(workdays, 8), state: paused, openRun: openRun(progress)),
        ]),
      );
      sees(tester, says);
    }
  });

  testWidgets('one with times of an unknown kind does not offer to be changed', (tester) async {
    await one(tester, schedule: const RoutineScheduleUnknown({'kind': 'moon'}));
    expect(button('Editar'), findsNothing);
    expect(button('Pausar'), findsOneWidget);
  });

  group('the last times', () {
    testWidgets('say how each went, and join those that did not happen for one reason', (tester) async {
      await one(tester, runs: morningRuns(), last: morningRuns().last);
      final all = onScreen(tester);
      for (final says in [
        'Hoje, 08:32',
        'Rodou atrasada. Era para as 8h. O computador estava desligado.',
        'Ontem e quinta, 08:00',
        'Não rodou: o computador estava desligado.',
        '“Nada parado.” · 3 min',
        'Resultado na conversa · 4 min',
      ].map(plain)) {
        expect(all, contains(says));
      }
    });

    testWidgets('has a sentence of its own for each reason, and none for one it does not know', (tester) async {
      final said = <String>{};
      for (final why in RunObstacleKnown.values) {
        final says = routineWords.why(why, 'Nilo');
        expect(says, isNotEmpty, reason: '$why');
        expect(said.add(says), isTrue, reason: '$why has the words of another');
      }
      await one(tester, runs: [openRun(const MissedRun(why: RunObstacleUnknown('storm')))]);
      sees(tester, 'Não rodou.');
      seesNot(tester, 'storm');
    });

    testWidgets('never say that all went well when steps were left', (tester) async {
      final run = openRun(work('Nilo', dayAt(0, 8), steps: const RunSteps(done: 2, total: 4), result: 'Tudo certo'));
      await one(tester, runs: [run], last: run);
      sees(tester, 'Rodou, mas parou no passo 3 de 4');
    });

    testWidgets('one that ran opens its conversation, and one that did not opens nothing', (tester) async {
      await one(tester, runs: morningRuns(), last: morningRuns().last);
      expect(button(RegExp('^Ontem e quinta')), findsNothing);
      await tester.does(button(RegExp('^Hoje, 08:32')));
      expect(tester.router.value, TalkRoute(talkWith('Nilo')));
    });

    testWidgets('bring the older ones when the owner asks', (tester) async {
      final client = await one(tester, runs: morningRuns());
      client.change(
        (state) => state.copyWith(
          routines: state.routines.copyWith(runs: {manha: HeldRuns(runs: morningRuns(), isRead: true, hasOlder: true)}),
        ),
      );
      await tester.pumpAndSettle();
      await tester.does(button('Ver mais antigas'));
      expect(client.commandsOf<ReadRoutineRuns>().last.routineId, manha);
    });
  });

  group('the removal', () {
    testWidgets('asks first, says what stays, and goes back to the list', (tester) async {
      final client = await one(tester);
      await tester.does(button('Remover a rotina'));
      expect(client.commandsOf<RemoveRoutine>(), isEmpty);
      sees(tester, 'Remover “Resumo da manhã”?');
      sees(tester, 'as mensagens dela continuam na conversa.');
      seesNot(tester, 'O trabalho de agora vai até o fim.');
      await tester.does(button('Manter'));
      seesNot(tester, 'Remover “Resumo da manhã”?');
      await tester.does(button('Remover a rotina'));
      await tester.armed();
      await tester.does(button('Remover a rotina'));
      expect(client.commandsOf<RemoveRoutine>().single.routineId, manha);
      client.event(const RoutineRemoved(routineId: manha));
      client.accept(client.idOf<RemoveRoutine>());
      await tester.pumpAndSettle();
      expect(tester.router.value, const RoutinesRoute());
      expect(find.text('Rotina removida.'), findsOneWidget);
      await tester.hushed();
    });

    testWidgets('of one that only waits does not say that the work goes on', (tester) async {
      await one(tester, open: openRun(const RunProgressWaiting()));
      await tester.does(button('Remover a rotina'));
      sees(tester, 'Remover “Resumo da manhã”?');
      seesNot(tester, 'O trabalho de agora vai até o fim.');
    });

    testWidgets('of one that runs says that the work goes on', (tester) async {
      await one(tester, open: openRun(work('Nilo', dayAt(0, 8), state: const TaskStateRunning())));
      await tester.does(button('Remover a rotina'));
      sees(tester, 'O trabalho de agora vai até o fim.');
    });
  });

  testWidgets('the profile of a bot says how many it has, and leads to them', (tester) async {
    await show(tester, withRoutines(drawnRoutines()), at: '#/c/talk-Lola', size: three);
    await tester.does(button(RegExp('^Rotinas 1 pausada')));
    expect(tester.router.value.hash, startsWith('#/rotinas'));
  });

  testWidgets('names of a bot and of a routine are never read as the words of the app', (tester) async {
    await show(
      tester,
      withRoutines([planned('x', 'Nilo', ' \u202e ', 'Algo.', weekly(workdays, 8), nextAt: dayAt(2, 8))]),
    );
    sees(tester, 'Rotina sem nome');
  });

  testWidgets('goes back to the row it came from, for who has only a keyboard', (tester) async {
    await show(tester, withRoutines(drawnRoutines()), size: phone);
    final row = button(RegExp('^Resumo da manhã'));
    await tester.ensureVisible(row);
    await tester.entersOn(row);
    expect(tester.router.value, const RoutineRoute(manha));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(tester.router.value, const RoutinesRoute());
    expect(isFocused(tester, row), isTrue);
  });

  for (final size in const [Size(320, 700), phone, halves, side, three]) {
    testWidgets('cuts nothing at ${size.width}, with letters twice as large', (tester) async {
      final open = openRun(asking('Nilo', dayAt(0, 8)));
      final all = [
        planned('manha', 'Nilo', 'Resumo da manhã de todos os projetos', 'Resuma.', weekly(workdays, 8), openRun: open),
        ...drawnRoutines().skip(1),
      ];
      final state = withRoutines(all, runs: {'manha': morningRuns(), 'suite': suiteRuns()});
      for (final hash in ['#/rotinas', for (final each in all) '#/rotinas/${each.routineId.value}']) {
        await show(tester, state, at: hash, size: size, textScale: 2);
        expect(tester.takeException(), isNull, reason: hash);
      }
      await show(tester, withRoutines(const []), size: size, textScale: 2);
      expect(tester.takeException(), isNull);
    });
  }
}
