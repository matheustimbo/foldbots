import 'package:app/routes/route.dart';
import 'package:app/screens/tasks/task_ring.dart';
import 'package:app/screens/tasks/tasks_screen.dart';
import 'package:app/text/names.dart';
import 'package:app/ui/avatar.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/toast.dart';
import 'package:app/words/tasks_pt_br.dart';
import 'package:app/words/time.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../talk/talk_kit.dart';
import 'tasks_kit.dart';

/// The list of the tasks, and one of them, as the owner uses them.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = noon.toLocal);
  tearDown(() => deviceNow = DateTime.now);

  Finder rows() => find.descendant(
    of: find.byType(TasksScreen),
    matching: find.byWidgetPredicate((widget) => widget is Press && widget.selected != null),
  );

  group('with a service that does not offer tasks', () {
    testWidgets('nothing of them shows, and nothing is asked of it', (tester) async {
      final client = FakeClient(withTasks(drawn(), offered: false));
      await openTalk(tester, client, at: '#/c/talk-vega', size: three);
      for (final says in ['Tarefa', 'Passo', suiteSteps[2], 'Rodar a suíte web', 'Cancelar']) {
        expect(saysOnScreen(tester, says), isFalse, reason: says);
      }
      for (final hash in ['#/tarefas', '#/tarefas/suite', '#/ajustes/atualizacao']) {
        await showApp(tester, client: client, at: hash);
        expect(saysOnScreen(tester, RegExp('[Tt]arefa')), isFalse, reason: hash);
      }
      expect(client.commandsOf<ReadTasks>(), isEmpty);
      expect(client.commandsOf<ReadTask>(), isEmpty);
    });

    testWidgets('and the drawer says that they do not exist yet', (tester) async {
      await showApp(tester, client: FakeClient(withTasks(const [], offered: false)));
      await tester.tap(find.bySemanticsLabel(t.places.label));
      await tester.pumpAndSettle();
      await press(tester, 'Tarefas');
      expect(find.text(t.places.notYet('Tarefas')), findsOneWidget);
      expect(tester.router.value, FixedRoute.home);
      await tester.pump(const Duration(seconds: 6));
    });
  });

  group('the list', () {
    testWidgets('comes from the drawer, and goes back to the bots', (tester) async {
      await showApp(tester, client: FakeClient(withTasks(drawn())));
      await tester.tap(find.bySemanticsLabel(t.places.label));
      await tester.pumpAndSettle();
      await press(tester, 'Tarefas');
      expect(tester.router.value, const TasksRoute());
      expect(find.text('Espera você'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel(t.conversation.back));
      await tester.pumpAndSettle();
      expect(tester.router.value, FixedRoute.home);
    });

    testWidgets('has those that wait first, then those that go on, then those that ended', (tester) async {
      await showApp(tester, client: FakeClient(withTasks(drawn())), at: '#/tarefas', size: const Size(390, 1500));
      final all = texts(tester);
      final order = [
        'Espera você', 'Preservar o limite zero', 'Devolver o foco ao menu', //
        'Em andamento', 'Rodar a suíte web', 'Comparar os índices da busca', 'Gerar o pacote do cliente',
        'Organizar os scripts da agenda',
        'Terminadas', 'Revisar o diff da busca', 'Trocar a ordem dos filtros', 'Reescrever os exemplos',
      ].map(all.indexOf).toList();
      expect(order, [...order]..sort());
      expect(order, isNot(contains(-1)));
      expect(all, containsAll(['Vega · Passo 3 de 4', 'Nilo · Espera sua resposta', 'Lola · Espera a vez']));
      expect(all, contains('Nilo · Não deu certo · ${noticedAt(drawn()[7].since, noon.toLocal())}'));
    });

    testWidgets('has the tasks of one bot, once the owner chooses it', (tester) async {
      final client = FakeClient(withTasks(drawn()));
      await showApp(tester, client: client, at: '#/tarefas');
      await press(tester, 'Todos os bots');
      await tester.tap(find.bySemanticsLabel('Interface, Pipa').last);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TasksRoute(of: BotId('pipa')));
      expect(
        (find.text('Devolver o foco ao menu').evaluate().length, find.text('Rodar a suíte web').evaluate().length),
        (1, 0),
      );
      expect(rows(), findsNWidgets(2));
      await tester.tap(find.bySemanticsLabel(t.conversation.back));
      await tester.pumpAndSettle();
      expect(tester.router.value, FixedRoute.home, reason: 'the choice is no page of its own');
    });

    testWidgets('says that there is none, and none of a bot', (tester) async {
      await showApp(tester, client: FakeClient(withTasks(const [])), at: '#/tarefas');
      expect(find.text('Nenhuma tarefa ainda'), findsOneWidget);
      await showApp(tester, client: FakeClient(withTasks(drawn())), at: '#/tarefas?bot=lola');
      expect(find.text('Organizar os scripts da agenda'), findsOneWidget);
    });

    testWidgets('of a bot with none says so', (tester) async {
      await showApp(tester, client: FakeClient(withTasks([suite()])), at: '#/tarefas?bot=lola');
      expect(texts(tester), contains('Nada de Lola aqui'));
    });

    testWidgets('says why it did not come, and asks again', (tester) async {
      final client = FakeClient(withTasks(const []));
      const refused = Rejected(CommandRejectionKnown.invalid);
      client.change(
        (state) => state.copyWith(
          tasks: const HeldTasks(open: TaskPages(refusal: refused)),
        ),
      );
      await showApp(tester, client: client, at: '#/tarefas');
      expect(saysOnScreen(tester, 'As tarefas não vieram.'), isTrue);
      expect(find.text('Nenhuma tarefa ainda'), findsNothing);
      final asked = client.commandsOf<ReadTasks>().length;
      await press(tester, t.conversation.retry);
      expect(client.commandsOf<ReadTasks>().length, greaterThan(asked));
    });

    testWidgets('asks for older ones when there are', (tester) async {
      final client = FakeClient(withTasks(drawn()));
      client.change(
        (state) => state.copyWith(
          tasks: state.tasks.copyWith(ended: {null: const TaskPages(isRead: true, first: TaskId('exemplos'))}),
        ),
      );
      await showApp(tester, client: client, at: '#/tarefas', size: const Size(390, 1500));
      await press(tester, taskWords.older);
      expect(client.commandsOf<ReadTasks>().last.before, const TaskId('exemplos'));
    });

    testWidgets('stands beside the task that is open, and opens the first by itself', (tester) async {
      await showApp(tester, client: FakeClient(withTasks(drawn())), at: '#/tarefas', size: side);
      expect(tester.router.value, const TaskRoute(TaskId('limite')));
      expect(find.text('Seu pedido'), findsOneWidget);
      await press(tester, 'Rodar a suíte web');
      expect(tester.router.value, const TaskRoute(TaskId('suite')));
      final lit = tester.widgetList<Press>(rows()).where((row) => row.selected!);
      expect(lit, hasLength(1));
      await key(tester, LogicalKeyboardKey.escape);
      expect(tester.router.value, FixedRoute.home);
    });

    testWidgets('builds only the row of the task that changed', (tester) async {
      final client = FakeClient(withTasks(drawn()));
      await showApp(tester, client: client, at: '#/tarefas');
      final faces = find.byType(Avatar).evaluate().length;
      expect(faces, greaterThan(5));
      client.event(TaskChanged(task: suite(done: 3)));
      await tester.pumpAndSettle();
      expect(saysOnScreen(tester, 'Vega · Passo 4 de 4'), isTrue);
      final ring = tester.widgetList<TaskRing>(find.byType(TaskRing)).elementAt(2);
      expect((ring.done, ring.of), (3, 4));
    });

    testWidgets('back from a task on a phone, the focus is on its row', (tester) async {
      await showApp(tester, client: FakeClient(withTasks(drawn())), at: '#/tarefas');
      await press(tester, 'Rodar a suíte web');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TasksRoute());
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TaskRoute(TaskId('suite')));
    });
  });

  group('the page of a task', () {
    Future<FakeClient> open(
      WidgetTester tester,
      Task task, {
      List<BotRequest> requests = const [],
      Size size = phone,
    }) async {
      final client = FakeClient(withTasks([task], requests: requests));
      await showApp(tester, client: client, at: '#/tarefas/${task.taskId.value}', size: size);
      return client;
    }

    testWidgets('has who does it, what was asked, and each step with its hour', (tester) async {
      await open(tester, suite());
      expect(texts(tester), containsAll(['Tarefa', 'Rodar a suíte web', requestsOfDrawn['suite'], ...suiteSteps]));
      expect(saysOnScreen(tester, 'Vega · Testes · desde '), isTrue);
      expect(texts(tester), containsAll(['Passos, contados por Vega', '2 de 4 feitos', 'agora']));
      expect(find.text('Abrir a conversa'), findsOneWidget);
      expect(hears(tester, 'Escrever o resumo')!.label, contains('falta'));
      expect(hears(tester, suiteSteps[0])!.label, contains('feito'));
    });

    final boxes = <String, (Task, List<String>, String?)>{
      'left': (
        suite(state: waits(SuspendReasonKnown.stepsLeft)),
        ['Faltam 2 passos', 'Vega parou antes do fim.'],
        'Abrir a conversa',
      ),
      'limit': (
        suite(state: waits(SuspendReasonKnown.rateLimited)),
        ['O limite do Claude acabou', 'Você não precisa fazer nada.'],
        null,
      ),
      'turn': (
        suite(done: 0, state: const TaskStateWaiting()),
        ['Espera a vez', 'Esta tarefa começa em seguida.'],
        null,
      ),
      'again': (
        suite(state: const TaskStateWaiting(), attempt: 2),
        ['Vai tentar de novo', 'Vega tenta de novo em seguida.'],
        null,
      ),
      'paused': (suite(state: waits(SuspendReasonKnown.botPaused)), ['Vega está em pausa'], 'Retomar Vega'),
      'offline': (
        suite(state: waits(SuspendReasonKnown.serverOffline)),
        ['O computador não responde', 'Veja se está ligado.'],
        null,
      ),
      'unknown': (
        suite(state: waits(const SuspendReasonUnknown('sunspots'))),
        ['A tarefa está parada'],
        'Abrir a conversa',
      ),
      'done': (
        suite(done: 4, outcome: const TaskOutcomeDone()),
        ['Concluída', 'O resultado está na conversa.'],
        'Ver o resultado',
      ),
      'failed': (
        suite(outcome: const FailedTask(why: TaskFailureKnown.botFailed, saidWhy: false), attempt: 3),
        ['Não deu certo', 'Vega tentou 3 vezes e parou no passo 3.', 'Os 2 passos feitos ficaram na pasta.'],
        'Perguntar o que houve',
      ),
      'failed once': (
        suite(done: 1, outcome: const FailedTask(why: TaskFailureKnown.interrupted, saidWhy: false)),
        ['Vega parou no passo 2. O passo feito ficou na pasta.'],
        'Perguntar o que houve',
      ),
      'cancelled': (
        suite(outcome: const TaskOutcomeCancelled()),
        ['Cancelada', 'O resto não foi feito.'],
        'Abrir a conversa',
      ),
      'ended': (suite(outcome: const TaskOutcomeUnknown({'how': 'merged'})), ['A tarefa terminou'], 'Abrir a conversa'),
    };
    for (final MapEntry(key: name, value: (task, says, act)) in boxes.entries) {
      testWidgets('says how it is: $name', (tester) async {
        await open(tester, task);
        for (final each in says) {
          expect(saysOnScreen(tester, each), isTrue, reason: '$each in ${texts(tester)}');
        }
        if (act != null) expect(saysOnScreen(tester, act), isTrue, reason: act);
        expect(find.text('Cancelar a tarefa').evaluate().length, isTaskOpen(task) ? 1 : 0);
      });
    }

    testWidgets('of one that ended as done with a step undone says so of the step', (tester) async {
      await open(tester, suite(done: 3, outcome: const TaskOutcomeDone()));
      expect(texts(tester), containsAll(['Concluída', '3 de 4 feitos']));
      expect(hears(tester, suiteSteps[2])!.label, contains('feito'));
      expect(hears(tester, suiteSteps[3])!.label, allOf(contains('falta'), isNot(contains('feito'))));
    });

    testWidgets('has the question that it waits for, and the way to answer it', (tester) async {
      final asks = taskOf('limite', 'nilo', 'Preservar', [
        'a',
        'b',
      ], state: waits(SuspendReasonKnown.awaitingAuthorization));
      final client = await open(
        tester,
        asks,
        requests: [
          wonders([question(shortOrLong)], bot: 'nilo', channel: 'talk-nilo'),
        ],
      );
      client.change(
        (state) => state.copyWith(
          requests: [
            summaryAs(wonders([question(shortOrLong)], bot: 'nilo', channel: 'talk-nilo')),
          ],
        ),
      );
      await tester.pumpAndSettle();
      expect(saysOnScreen(tester, '“$shortOrLong” A tarefa continua assim que você responder.'), isTrue);
      await press(tester, 'Responder');
      expect(tester.router.value, const TalkRoute(ChannelId('talk-nilo')));
    });

    testWidgets('takes up a bot that is paused', (tester) async {
      final client = await open(tester, suite(state: waits(SuspendReasonKnown.botPaused)));
      client.change((state) => state.copyWith(abilities: {...state.abilities, AbilityKnown.pauseBots}));
      await tester.pumpAndSettle();
      await press(tester, taskWords.resume(isolate('Vega')));
      expect(client.commands.last.toJson().toString(), contains('vega'));
    });

    testWidgets('of one that is not there any more says so', (tester) async {
      final client = FakeClient(withTasks(const []));
      await showApp(tester, client: client, at: '#/tarefas/gone');
      client.reject(client.idOf<ReadTask>(), CommandRejectionKnown.taskNotFound);
      await tester.pumpAndSettle();
      expect(find.text(taskWords.gone), findsOneWidget);
    });

    testWidgets('says when the bot went on after it was cut', (tester) async {
      await open(tester, drawn()[4]);
      expect(saysOnScreen(tester, 'Retomada às '), isTrue);
    });

    testWidgets('shows nothing that hides or reorders of what a bot wrote', (tester) async {
      await open(tester, taskOf('t', 'vega', 'Nome\u202Eoutro', ['\u200B', 'Ler\u202Etudo']));
      final all = texts(tester).join('\n');
      expect(all, isNot(contains('\u202E')));
      expect(all, contains('Passo sem nome'));
    });

    group('cancels it', () {
      testWidgets('only at a second press, after it says what stays', (tester) async {
        final client = await open(tester, suite());
        await press(tester, 'Cancelar a tarefa');
        expect(client.commandsOf<CancelTask>(), isEmpty);
        expect(saysOnScreen(tester, 'Cancelar “Rodar a suíte web”?'), isTrue);
        expect(saysOnScreen(tester, 'Vega para agora, no meio do passo 3.'), isTrue);
        expect(saysOnScreen(tester, '“${suiteSteps[2]}” pode ficar pela metade.'), isTrue);
        await steady(tester);
        await press(tester, 'Cancelar a tarefa');
        expect(client.commandsOf<CancelTask>().single.taskId, const TaskId('suite'));
        expect(find.text('Cancelando…'), findsOneWidget);
        client.accept(client.idOf<CancelTask>());
        await tester.pumpAndSettle();
        expect(find.text('Tarefa cancelada.'), findsNothing, reason: 'it did not end yet');
        client.event(TaskChanged(task: suite(outcome: const TaskOutcomeCancelled())));
        await tester.pumpAndSettle();
        expect(find.text('Tarefa cancelada.'), findsOneWidget);
        expect(find.text('Cancelar a tarefa'), findsNothing);
        await tester.pump(const Duration(seconds: 4));
      });

      testWidgets('or not, when the owner lets it go on', (tester) async {
        final client = await open(tester, suite());
        await press(tester, 'Cancelar a tarefa');
        await steady(tester);
        await tester.ensureVisible(find.text('Deixar continuar'));
        await press(tester, 'Deixar continuar');
        expect(saysOnScreen(tester, 'Cancelar “'), isFalse);
        expect(client.commandsOf<CancelTask>(), isEmpty);
      });

      testWidgets('by the keyboard alone, and Escape takes it back', (tester) async {
        final client = await open(tester, suite());
        await focusOn(tester, 'Cancelar a tarefa');
        await key(tester, LogicalKeyboardKey.enter);
        expect(saysOnScreen(tester, 'Cancelar “'), isTrue);
        await key(tester, LogicalKeyboardKey.escape);
        expect((saysOnScreen(tester, 'Cancelar “'), tester.router.value), (false, const TaskRoute(TaskId('suite'))));
        await steady(tester);
        await key(tester, LogicalKeyboardKey.enter);
        await steady(tester);
        await key(tester, LogicalKeyboardKey.enter);
        expect(client.commandsOf<CancelTask>(), hasLength(1));
      });

      testWidgets('with all of the question and its answer on the screen, however many steps are done', (tester) async {
        final steps = [for (var i = 1; i <= 12; i++) 'Conferir a parte $i do pacote inteiro'];
        final client = await open(tester, taskOf('t', 'vega', 'Tudo', steps, done: 11, began: 90));
        await tester.ensureVisible(find.text('Cancelar a tarefa'));
        await tester.pumpAndSettle();
        await press(tester, 'Cancelar a tarefa');
        expect(saysOnScreen(tester, 'e mais 8 passos feitos'), isTrue);
        final head = tester.getRect(find.textContaining('Cancelar “'));
        expect(head.top, greaterThan(60));
        await steady(tester);
        await press(tester, 'Cancelar a tarefa');
        expect(client.commandsOf<CancelTask>(), hasLength(1));
      });

      testWidgets('asks anew when a step ended meanwhile', (tester) async {
        final client = await open(tester, suite());
        await press(tester, 'Cancelar a tarefa');
        await steady(tester);
        client.event(TaskChanged(task: suite(done: 3)));
        await tester.pumpAndSettle();
        expect(saysOnScreen(tester, 'Cancelar “'), isFalse);
      });

      testWidgets('and says why it was not', (tester) async {
        final client = await open(tester, suite());
        await press(tester, 'Cancelar a tarefa');
        await steady(tester);
        await press(tester, 'Cancelar a tarefa');
        client.reject(client.idOf<CancelTask>(), CommandRejectionKnown.invalid);
        await tester.pumpAndSettle();
        expect(saysOnScreen(tester, 'A tarefa não foi cancelada.'), isTrue);
        expect(find.text('Cancelar a tarefa'), findsOneWidget);
      });

      testWidgets('and one that ended by itself meanwhile is no problem to tell of', (tester) async {
        final client = await open(tester, suite());
        await press(tester, 'Cancelar a tarefa');
        await steady(tester);
        await press(tester, 'Cancelar a tarefa');
        client.event(TaskChanged(task: suite(done: 4, outcome: const TaskOutcomeDone())));
        client.reject(client.idOf<CancelTask>(), CommandRejectionKnown.taskEnded);
        await tester.pumpAndSettle();
        expect(Toaster.of(tester.element(find.text('Ver o resultado'))).value, isNull);
        expect(client.state.tasks.cancels, isEmpty);
      });

      testWidgets('and of one that is there no more says what was not done', (tester) async {
        final client = await open(tester, suite());
        await press(tester, 'Cancelar a tarefa');
        await steady(tester);
        await press(tester, 'Cancelar a tarefa');
        client.reject(client.idOf<CancelTask>(), CommandRejectionKnown.taskNotFound);
        await tester.pumpAndSettle();
        expect(saysOnScreen(tester, 'A tarefa não foi cancelada. '), isTrue);
        await tester.pump(const Duration(seconds: 4));
      });

      testWidgets('of one that did not begin says that nothing changed', (tester) async {
        await open(tester, taskOf('t', 'lola', 'Agenda', [], state: const TaskStateWaiting()));
        await press(tester, 'Cancelar a tarefa');
        expect(find.text(taskWords.notBegun), findsOneWidget);
        expect(find.text('Manter a tarefa'), findsOneWidget);
      });
    });
  });

  group('fits', () {
    for (final (name, size) in [('phone', phone), ('halves', halves), ('side', side), ('three', three)]) {
      for (final scale in [1.0, 2.0]) {
        testWidgets('the list and a task: $name at $scale', (tester) async {
          for (final hash in ['#/tarefas', '#/tarefas/filtros', '#/tarefas/limite']) {
            await showApp(tester, client: FakeClient(withTasks(drawn())), at: hash, size: size, textScale: scale);
            expect(tester.takeException(), isNull, reason: hash);
          }
        });
      }
    }
  });
}
