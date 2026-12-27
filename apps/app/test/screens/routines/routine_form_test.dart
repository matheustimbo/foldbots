import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/words/routines_pt_br.dart';
import 'package:app/words/time.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../../app_kit.dart' hide AppOf;
import '../bots_kit.dart';
import 'routines_kit.dart';

/// The owner makes a routine, and changes one. What they wrote is not lost.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = noon.toLocal);
  tearDown(() => deviceNow = DateTime.now);

  const manha = RoutineId('manha');
  const edits = EditRoutineRoute(manha);
  const tall = Size(390, 1900);
  const what = 'O que fazer';
  const stay = 'Continuar editando';
  const leave = 'Sair sem salvar';

  Routine morning({
    int revision = 1,
    String text = 'Resuma o que mudou.',
    RoutineState state = const RoutineStateActive(),
    RoutineSchedule? schedule,
    ChannelId? channel,
  }) => planned(
    'manha',
    'Nilo',
    'Resumo da manhã',
    text,
    schedule ?? weekly(workdays, 8),
    nextAt: state is RoutineStateActive ? dayAt(2, 8) : null,
    revision: revision,
    state: state,
    channel: channel,
  );

  Future<(FakeClient, MemoryHistory)> open(
    WidgetTester tester,
    AppRoute at, {
    List<Routine>? routines,
    List<Bot>? bots,
    Size size = tall,
    double textScale = 1,
    TestDevice? device,
  }) async {
    final client = FakeClient(withRoutines(routines ?? [morning()], bots: bots));
    final history = await showApp(
      tester,
      client: client,
      at: '#/rotinas',
      size: size,
      textScale: textScale,
      device: device,
    );
    await tester.go(at);
    return (client, history);
  }

  /// All of a new one but where to tell the result, which has a place already.
  Future<void> fill(WidgetTester tester) async {
    await tester.write(what, 'Conte o que falhou.');
    await tester.does(button(RegExp('^Testes')));
    await tester.write('Hora', '8h30');
    await tester.write('Nome', 'Falhas');
  }

  bool isAsked() => button(stay).evaluate().isNotEmpty;

  group('a new one', () {
    testWidgets('is made with what the owner chose, and its page comes', (tester) async {
      final (client, _) = await open(tester, const NewRoutineRoute());
      await fill(tester);
      sees(tester, 'De segunda a sexta às 8h30, aqui na nossa conversa.');
      await tester.does(button('quarta'));
      await tester.does(button(RegExp('^#entrega')));
      sees(tester, 'Seg, ter, qui e sex às 8h30, em #entrega.');
      await tester.does(button('Criar rotina'));
      final plan = client.commandsOf<CreateRoutine>().single.plan;
      expect(
        (plan.name, plan.text, plan.botId, plan.channelId),
        ('Falhas', 'Conte o que falhou.', botNamed('Vega'), entrega),
      );
      expect(
        plan.schedule.toJson(),
        weekly(
          [WeekdayKnown.monday, WeekdayKnown.tuesday, WeekdayKnown.thursday, WeekdayKnown.friday],
          8,
          minute: 30, //
        ).toJson(),
      );
      expect(button(RegExp('^Criando')), findsOneWidget);
      await tester.does(button(RegExp('^Criando')));
      expect(client.commandsOf<CreateRoutine>(), hasLength(1));
      final made = planned('nova', 'Vega', plan.name, plan.text, plan.schedule, channel: entrega, nextAt: dayAt(2, 8));
      client.event(RoutineChanged(routine: made));
      client.reply(client.idOf<CreateRoutine>(), const RoutineCreated(routineId: RoutineId('nova')));
      await tester.pumpAndSettle();
      expect(tester.router.value, const RoutineRoute(RoutineId('nova')));
      expect(find.text('Rotina criada.'), findsOneWidget);
      await tester.does(button(routineWords.back));
      expect(tester.router.value, const RoutinesRoute(), reason: 'and not a page for one more');
      await tester.go(const NewRoutineRoute());
      expect(writtenIn(tester, what), '');
      await tester.hushed();
    });

    testWidgets('says what misses, one thing at a time, and asks the service nothing', (tester) async {
      final (client, _) = await open(tester, const NewRoutineRoute());
      Future<void> lacks(String says) async {
        await tester.does(button('Criar rotina'));
        sees(tester, says);
        expect(client.commandsOf<CreateRoutine>(), isEmpty);
      }

      await lacks('Escreva o que o bot deve fazer.');
      expect(isFocused(tester, field(what)), isTrue);
      await tester.write(what, 'Conte o que falhou.');
      seesNot(tester, 'Escreva o que o bot deve fazer.');
      await lacks('Escolha quem faz.');
      await tester.does(button(RegExp('^Testes')));
      for (final day in ['segunda', 'terça', 'quarta', 'quinta', 'sexta']) {
        await tester.does(button(day));
      }
      await lacks('Escolha pelo menos um dia.');
      await tester.does(button('Todo dia'));
      for (final hour in ['', '24:00', '8:70', 'cedo']) {
        await tester.write('Hora', hour);
        await lacks('Escreva uma hora de 0:00 a 23:59.');
      }
      await tester.write('Hora', '930');
      await lacks('Dê um nome à rotina.');
      await tester.write('Nome', 'Falhas');
      await tester.does(button('Criar rotina'));
      expect((client.commandsOf<CreateRoutine>().single.plan.schedule as WeeklySchedule).hour, 9);
    });

    testWidgets('that the service refused stays as it was written', (tester) async {
      final (client, _) = await open(tester, const NewRoutineRoute());
      await fill(tester);
      await tester.does(button('Criar rotina'));
      client.reject(client.idOf<CreateRoutine>(), CommandRejectionKnown.tooManyRoutines);
      await tester.pumpAndSettle();
      sees(tester, 'A rotina não foi criada. Você chegou ao limite de rotinas.');
      sees(tester, 'O que você escreveu continua aqui.');
      expect((writtenIn(tester, what), writtenIn(tester, 'Nome')), ('Conte o que falhou.', 'Falhas'));
      await tester.does(button('Tentar de novo'));
      expect(client.commandsOf<CreateRoutine>(), hasLength(2));
    });

    testWidgets('begins with the bot whose routines the list has', (tester) async {
      await open(tester, NewRoutineRoute(of: botNamed('Vega')));
      sees(tester, 'Na conversa com Vega');
      expect(button(RegExp('^API')), findsNothing);
      await tester.does(button(RegExp('^Testes')));
      expect(button(RegExp('^API')), findsOneWidget);
    });

    testWidgets('says that events do not start one yet', (tester) async {
      await open(tester, const NewRoutineRoute());
      sees(tester, 'Quando algo mudar Ainda não disponível. Por enquanto, só por horário.');
      sees(tester, 'Uma rotina roda no máximo uma vez por dia.');
    });

    testWidgets('has no one to do it without a bot', (tester) async {
      await open(tester, const NewRoutineRoute(), bots: const [], routines: const []);
      sees(tester, 'Você ainda não tem um bot para fazer uma rotina.');
    });
  });

  group('one that is there', () {
    testWidgets('changes from what the owner saw, and goes back to its page', (tester) async {
      final (client, _) = await open(tester, const RoutineRoute(manha));
      await tester.does(button('Editar'));
      expect(writtenIn(tester, what), 'Resuma o que mudou.');
      sees(tester, 'Vale a partir da próxima vez.');
      await tester.write('Hora', '18:00');
      sees(tester, 'Próxima vez: segunda às 18h');
      await tester.does(button('Salvar'));
      final command = client.commandsOf<ChangeRoutine>().single;
      expect((command.routineId, command.revision), (manha, 1));
      expect(command.plan.schedule.toJson(), weekly(workdays, 18).toJson());
    });

    testWidgets('is saved, says when it runs next, and shows its page', (tester) async {
      final (client, _) = await open(tester, const RoutineRoute(manha));
      await tester.does(button('Editar'));
      await tester.write(what, 'Só o que parou.');
      await tester.does(button('Salvar'));
      client.event(RoutineChanged(routine: morning(revision: 2, text: 'Só o que parou.')));
      client.accept(client.idOf<ChangeRoutine>());
      await tester.pumpAndSettle();
      expect(tester.router.value, const RoutineRoute(manha));
      expect(find.text('Salvo. Próxima vez: segunda às 8h.'), findsOneWidget);
      sees(tester, 'Só o que parou.');
      await tester.hushed();
    });

    testWidgets('with no change is not saved again', (tester) async {
      final (client, _) = await open(tester, const RoutineRoute(manha));
      await tester.does(button('Editar'));
      await tester.does(button('Salvar'));
      expect(client.commandsOf<ChangeRoutine>(), isEmpty);
      expect(tester.router.value, const RoutineRoute(manha));
    });

    testWidgets('follows another device for as long as the owner writes nothing', (tester) async {
      final (client, _) = await open(tester, edits);
      client.event(RoutineChanged(routine: morning(revision: 2, text: 'De lá.')));
      await tester.pumpAndSettle();
      expect(writtenIn(tester, what), 'De lá.');
      seesNot(tester, 'mudou em outro aparelho');
    });

    for (final (how, refused) in [('while the owner writes', false), ('as the owner saves', true)]) {
      testWidgets('changed on another device $how: shows both, and the owner chooses', (tester) async {
        final (client, _) = await open(tester, edits);
        await tester.write(what, 'Daqui.');
        final theirs = RoutineChanged(
          routine: morning(revision: 2, text: 'De lá.', schedule: weekly(workdays, 7)),
        );
        if (refused) {
          await tester.does(button('Salvar'));
          client.reject(client.idOf<ChangeRoutine>(), CommandRejectionKnown.routineChangedMeanwhile);
          client.event(theirs);
        } else {
          client.event(theirs);
        }
        await tester.pumpAndSettle();
        final before = client.commandsOf<ChangeRoutine>().length;
        sees(tester, 'Esta rotina mudou em outro aparelho');
        sees(tester, 'De lá.');
        sees(tester, 'De segunda a sexta às 7h');
        expect(writtenIn(tester, what), 'Daqui.');
        // Nothing is written over the other device before the owner chose.
        await tester.does(button(RegExp('^(Salvar|Tentar de novo)')));
        expect(client.commandsOf<ChangeRoutine>(), hasLength(before));
        await tester.hushed();
        await tester.does(button('Ficar com o que escrevi'));
        seesNot(tester, 'mudou em outro aparelho');
        expect(writtenIn(tester, what), 'Daqui.');
        await tester.does(button(RegExp('^(Salvar|Tentar de novo)')));
        final last = client.commandsOf<ChangeRoutine>().last;
        expect((last.revision, last.plan.text), (2, 'Daqui.'));
      });
    }

    testWidgets('changed on another device: the owner takes what is there', (tester) async {
      final (client, _) = await open(tester, edits);
      await tester.write(what, 'Daqui.');
      client.event(RoutineChanged(routine: morning(revision: 2, text: 'De lá.')));
      await tester.pumpAndSettle();
      await tester.does(button('Usar o que foi salvo lá'));
      expect(writtenIn(tester, what), 'De lá.');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(isAsked(), isFalse);
      expect(tester.router.value, isNot(edits));
    });

    testWidgets('removed on another device keeps what was written, and can be made again', (tester) async {
      final (client, _) = await open(tester, edits);
      await tester.write(what, 'Daqui.');
      client.event(const RoutineRemoved(routineId: manha));
      await tester.pumpAndSettle();
      sees(tester, 'Esta rotina foi removida em outro aparelho.');
      expect(writtenIn(tester, what), 'Daqui.');
      await tester.does(button('Criar rotina'));
      expect(client.commandsOf<CreateRoutine>().single.plan.text, 'Daqui.');
      client.reply(client.idOf<CreateRoutine>(), const RoutineCreated(routineId: RoutineId('nova')));
      await tester.pumpAndSettle();
      expect(tester.router.value, const RoutineRoute(RoutineId('nova')));
      await tester.hushed();
    });

    testWidgets('that lost its place asks for another before it is saved', (tester) async {
      final (client, _) = await open(
        tester,
        edits,
        routines: [
          morning(
            state: const RoutinePause(why: PauseReasonKnown.channelRemoved),
            channel: const ChannelId('gone'),
          ),
        ],
      );
      sees(tester, 'Ao salvar, a rotina volta a rodar.');
      await tester.does(button('Salvar'));
      sees(tester, 'Escolha onde contar o resultado.');
      expect(client.commandsOf<ChangeRoutine>(), isEmpty);
      await tester.does(button('Na conversa com Nilo'));
      await tester.does(button('Salvar'));
      expect(client.commandsOf<ChangeRoutine>().single.plan.channelId, talkWith('Nilo'));
    });

    testWidgets('with times that this version does not know cannot be changed here', (tester) async {
      await open(
        tester,
        edits,
        routines: [
          morning(schedule: const RoutineScheduleUnknown({'kind': 'moon'})),
        ],
      );
      sees(tester, 'Esta versão do app não conhece os horários desta rotina');
      expect(button('Salvar'), findsNothing);
    });

    testWidgets('keeps the zone that it has, and may take that of the computer', (tester) async {
      final (client, _) = await open(
        tester,
        edits,
        routines: [morning(schedule: weekly(workdays, 8, zone: const ZoneName('Europe/Lisbon')))],
      );
      sees(tester, 'Horário de Lisboa');
      await tester.does(button(RegExp('^Fuso horário')));
      await tester.does(button(RegExp('^Horário de Brasília')));
      await tester.does(button('Salvar'));
      expect(client.commandsOf<ChangeRoutine>().single.plan.schedule.toJson(), weekly(workdays, 8).toJson());
    });
  });

  group('a draft', () {
    RoutineChanged lost({int revision = 1}) => RoutineChanged(
      routine: morning(
        revision: revision,
        state: const RoutinePause(why: PauseReasonKnown.botLeftChannel),
        channel: entrega,
      ),
    );

    /// The bot is not in the channel any more.
    void leaves(FakeClient client) {
      client.change(
        (state) => state.copyWith(
          channels: [
            for (final each in state.channels)
              each.channelId == entrega ? channel('entrega', 'entrega', ['Vega', 'Íris']) : each,
          ],
        ),
      );
      client.event(lost());
    }

    testWidgets('left with no change is not there the next time, when its place was lost', (tester) async {
      final (client, _) = await open(tester, edits, routines: [morning(channel: entrega)]);
      await tester.does(button(RegExp('^Voltar')));
      leaves(client);
      await tester.pumpAndSettle();
      await tester.go(edits);
      await tester.does(button('Salvar'));
      sees(tester, 'Escolha onde contar o resultado.');
      expect(client.commandsOf<ChangeRoutine>(), isEmpty);
    });

    testWidgets('that is open follows the place that was lost', (tester) async {
      final (client, _) = await open(tester, edits, routines: [morning(channel: entrega)]);
      leaves(client);
      await tester.pumpAndSettle();
      await tester.does(button('Salvar'));
      sees(tester, 'Escolha onde contar o resultado.');
      expect(client.commandsOf<ChangeRoutine>(), isEmpty);
    });

    testWidgets('with a change loses only the place', (tester) async {
      final (client, _) = await open(tester, edits, routines: [morning(channel: entrega)]);
      await tester.write(what, 'Daqui.');
      leaves(client);
      await tester.pumpAndSettle();
      expect(writtenIn(tester, what), 'Daqui.');
      await tester.does(button('Salvar'));
      sees(tester, 'Escolha onde contar o resultado.');
      expect(client.commandsOf<ChangeRoutine>(), isEmpty);
      await tester.does(button('Na conversa com Nilo'));
      await tester.does(button('Salvar'));
      final plan = client.commandsOf<ChangeRoutine>().single.plan;
      expect((plan.text, plan.channelId), ('Daqui.', talkWith('Nilo')));
    });

    testWidgets('of a new one begins with the bot of the list it is opened from', (tester) async {
      await open(tester, NewRoutineRoute(of: botNamed('Vega')));
      sees(tester, 'Na conversa com Vega');
      await tester.does(button(RegExp('^Voltar')));
      await tester.go(NewRoutineRoute(of: botNamed('Lola')));
      sees(tester, 'Na conversa com Lola');
      await tester.go(NewRoutineRoute(of: botNamed('Vega')));
      sees(tester, 'Na conversa com Vega');
    });
  });

  testWidgets('waits for what the service still does to the routine, and is saved after', (tester) async {
    final (client, _) = await open(tester, const RoutineRoute(manha));
    await tester.does(button('Pausar'));
    await tester.does(button('Editar'));
    await tester.write(what, 'Daqui.');
    await tester.does(button('Salvar'));
    expect(client.commandsOf<ChangeRoutine>(), isEmpty);
    expect(button('Salvar'), findsNothing);
    expect(button(RegExp('^Salvando')), findsOneWidget);
    client.event(RoutineChanged(routine: morning(state: paused)));
    client.accept(client.idOf<PauseRoutine>());
    await tester.pumpAndSettle();
    expect(client.commandsOf<ChangeRoutine>().single.plan.text, 'Daqui.');
    await tester.hushed();
  });

  testWidgets('that waited for a removal is not made again by itself', (tester) async {
    final (client, _) = await open(tester, edits);
    client.removeRoutine(manha);
    await tester.write(what, 'Daqui.');
    await tester.does(button('Salvar'));
    client.event(const RoutineRemoved(routineId: manha));
    client.accept(client.idOf<RemoveRoutine>());
    await tester.pumpAndSettle();
    expect(client.commandsOf<CreateRoutine>(), isEmpty);
    expect(client.commandsOf<ChangeRoutine>(), isEmpty);
    expect(button(RegExp('^Salvando')), findsNothing);
    expect(find.textContaining(routineWords.gone), findsOneWidget);
    await tester.hushed();
  });

  testWidgets('says no next time of today when a run by hand hides whether today is used up', (tester) async {
    final byHand = runOf(
      'hand',
      'manha',
      'Nilo',
      dayAt(0, 0, minute: 5),
      work('Nilo', dayAt(0, 0, minute: 5)),
      cause: RunCauseKnown.owner,
    );
    final byPlan = runOf('plan', 'manha', 'Nilo', dayAt(0, 0), work('Nilo', dayAt(0, 0)));
    Routine daily() => planned(
      'manha',
      'Nilo',
      'Resumo',
      'Resuma.',
      weekly(WeekdayKnown.values, 0),
      nextAt: dayAt(1, 0),
      lastRun: byHand,
    );
    final (client, _) = await open(tester, edits, routines: [daily()]);
    sees(tester, 'Próxima vez: amanhã às 0h');
    await tester.write('Hora', '23:59');
    seesNot(tester, 'Próxima vez');
    client.change(
      (state) => state.copyWith(
        routines: state.routines.copyWith(
          runs: {
            manha: HeldRuns(runs: [byPlan, byHand], isRead: true),
          },
        ),
      ),
    );
    await tester.write('Hora', '23:58');
    sees(tester, 'Próxima vez: amanhã às 23h58');
  });

  testWidgets('kept over another device takes back nothing that the owner did not touch', (tester) async {
    final (client, _) = await open(tester, edits);
    await tester.write(what, 'Daqui.');
    client.event(
      RoutineChanged(
        routine: planned(
          'manha',
          'Vega',
          'Nome de lá',
          'De lá.',
          weekly([WeekdayKnown.monday], 7),
          channel: entrega,
          revision: 2,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.does(button('Ficar com o que escrevi'));
    expect(
      (writtenIn(tester, what), writtenIn(tester, 'Nome'), writtenIn(tester, 'Hora')),
      ('Daqui.', 'Nome de lá', '7:00'),
    );
    sees(tester, 'Toda segunda às 7h, em #entrega.');
    expect(client.commandsOf<ChangeRoutine>(), isEmpty, reason: 'the owner sees it first');
    await tester.does(button('Salvar'));
    final command = client.commandsOf<ChangeRoutine>().single;
    expect((command.revision, command.plan.text, command.plan.name), (2, 'Daqui.', 'Nome de lá'));
    expect((command.plan.botId, command.plan.channelId), (botNamed('Vega'), entrega));
    await tester.hushed();
  });

  testWidgets('is not kept over times that this version does not know', (tester) async {
    final (client, _) = await open(tester, edits);
    await tester.write(what, 'Daqui.');
    client.event(
      RoutineChanged(routine: morning(revision: 2, schedule: const RoutineScheduleUnknown({'kind': 'moon'}))),
    );
    await tester.pumpAndSettle();
    expect(button('Ficar com o que escrevi'), findsNothing);
    await tester.does(button('Salvar'));
    sees(tester, 'Esta versão do app não conhece os horários desta rotina');
    expect(client.commandsOf<ChangeRoutine>(), isEmpty);
    expect(writtenIn(tester, what), 'Daqui.');
    await tester.hushed();
  });

  group('leaving', () {
    final ways = <String, Future<void> Function(WidgetTester tester, MemoryHistory history)>{
      'the arrow': (tester, _) => tester.does(button(RegExp('^Voltar'))),
      'Escape': (tester, _) => tester.sendKeyEvent(LogicalKeyboardKey.escape),
      'the back of the device': (tester, _) => tester.binding.handlePopRoute(),
      'a link': (tester, _) async => tester.router.go(TalkRoute(talkWith('Vega')), beside: false),
      'a link that takes its place': (tester, _) async => tester.router.go(FixedRoute.settings, beside: true),
      'the back of a browser': (_, history) async => history.back(),
    };
    for (final page in const <AppRoute>[NewRoutineRoute(), edits]) {
      for (final MapEntry(key: how, value: leaves) in ways.entries) {
        testWidgets('${page.hash} by $how asks when something was written', (tester) async {
          final (_, history) = await open(tester, page);
          await leaves(tester, history);
          await tester.pumpAndSettle();
          expect((isAsked(), tester.router.value == page), (false, false), reason: 'nothing was written');
          await tester.go(page);
          await tester.write(what, 'Não perca isto.');
          await leaves(tester, history);
          await tester.pumpAndSettle();
          expect((isAsked(), tester.router.value), (true, page));
          await tester.does(button(stay));
          expect((isAsked(), writtenIn(tester, what)), (false, 'Não perca isto.'));
          await leaves(tester, history);
          await tester.pumpAndSettle();
          await tester.pump(const Duration(milliseconds: 1100));
          await tester.does(button(leave));
          expect(tester.router.value, isNot(page));
          await tester.go(page);
          expect(writtenIn(tester, what), isNot('Não perca isto.'));
        });
      }
    }

    testWidgets('the browser asks too, while something is written', (tester) async {
      final device = TestDevice();
      await open(tester, const NewRoutineRoute(), device: device);
      expect(device.holds, isFalse);
      await tester.write(what, 'Não perca isto.');
      expect(device.holds, isTrue);
      await tester.write(what, '');
      expect(device.holds, isFalse);
    });

    testWidgets('while it is saved asks nothing, and a refusal finds the owner with what they wrote', (tester) async {
      final (client, _) = await open(tester, edits);
      await tester.write(what, 'Não perca isto.');
      await tester.does(button('Salvar'));
      await tester.go(TalkRoute(talkWith('Vega')));
      expect(tester.router.value, TalkRoute(talkWith('Vega')));
      client.reject(client.idOf<ChangeRoutine>(), CommandRejectionKnown.spaceFull);
      await tester.pumpAndSettle();
      expect(find.textContaining('A rotina não foi salva.'), findsOneWidget);
      await tester.go(edits);
      expect(writtenIn(tester, what), 'Não perca isto.');
      await tester.hushed();
    });
  });

  testWidgets('a keyboard alone chooses the days, and a screen reader hears them', (tester) async {
    await open(tester, const NewRoutineRoute());
    final handle = tester.ensureSemantics();
    expect(
      find.semantics.byLabel('segunda').evaluate().first,
      isSemantics(isButton: false, hasCheckedState: true, isChecked: true),
    );
    // The keyboard comes to it, and Space checks it.
    await tester.entersOn(button('sábado'));
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pumpAndSettle();
    await tester.write(what, 'x');
    await tester.does(button(RegExp('^Testes')));
    sees(tester, 'Seg, ter, qua, qui, sex e sáb às 9h');
    handle.dispose();
  });

  for (final size in const [Size(320, 700), phone, halves, side, three]) {
    testWidgets('cuts nothing at ${size.width}, with letters twice as large', (tester) async {
      for (final page in const <AppRoute>[NewRoutineRoute(), edits]) {
        await tester.pumpWidget(const SizedBox.shrink());
        final (client, _) = await open(tester, page, size: size, textScale: 2);
        expect(tester.takeException(), isNull, reason: page.hash);
        await tester.write(what, 'Conte tudo o que mudou desde ontem no projeto inteiro.');
        client.event(RoutineChanged(routine: morning(revision: 2, text: 'De lá.')));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: page.hash);
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(isAsked(), isTrue);
        expect(tester.takeException(), isNull, reason: 'the question of ${page.hash}');
      }
    });
  }
}
