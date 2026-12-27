import 'package:app/routes/route.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/task_strip.dart';
import 'package:app/screens/tasks/task_ring.dart';
import 'package:app/words/time.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../talk/talk_kit.dart';
import '../update_kit.dart' show updates;
import 'tasks_kit.dart';

/// What a conversation has of its tasks, and what the profile and the page of updates have.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = noon.toLocal);
  tearDown(() => deviceNow = DateTime.now);

  const vega = '#/c/talk-vega';
  final strip = find.descendant(of: find.byType(TaskStrip), matching: find.byType(TaskRing));
  Future<void> toggle(WidgetTester tester) async {
    await tester.tap(strip);
    await tester.pumpAndSettle();
  }

  testWidgets('the strip has the step that the bot is at, and opens on all of them', (tester) async {
    await openTalk(tester, FakeClient(withTasks([suite()])), at: vega);
    expect(texts(tester, find.byType(TaskStrip)), [suiteSteps[2], 'Passo 3 de 4 · Rodar a suíte web']);
    await toggle(tester);
    expect(texts(tester, find.byType(TaskStrip)), containsAll([...suiteSteps, 'Ver a tarefa', 'Cancelar a tarefa']));
    await toggle(tester);
    expect(find.text('Ver a tarefa'), findsNothing);
  });

  testWidgets('Escape closes it before it leaves the conversation', (tester) async {
    await openTalk(tester, FakeClient(withTasks([suite()])), at: vega);
    focusIn(tester, find.byType(TaskStrip));
    await tester.pump();
    await key(tester, LogicalKeyboardKey.enter);
    expect(find.text('Ver a tarefa'), findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    expect(
      (find.text('Ver a tarefa').evaluate().length, tester.router.value),
      (0, const TalkRoute(ChannelId('talk-vega'))),
    );
  });

  testWidgets('leads to the task, which goes back to the conversation', (tester) async {
    await openTalk(tester, FakeClient(withTasks([suite()])), at: '#/');
    await goTo(tester, 'talk-vega');
    await toggle(tester);
    await press(tester, 'Ver a tarefa');
    expect(tester.router.value, const TaskRoute(TaskId('suite')));
    await tester.tap(find.bySemanticsLabel('Voltar à conversa'));
    await tester.pumpAndSettle();
    expect(tester.router.value, const TalkRoute(ChannelId('talk-vega')));
  });

  testWidgets('is there for none that ended, none that did not begin, and none of another conversation', (
    tester,
  ) async {
    for (final task in [
      suite(outcome: const TaskOutcomeDone()),
      suite(done: 0, state: const TaskStateWaiting()),
      drawn().first,
    ]) {
      await openTalk(tester, FakeClient(withTasks([task])), at: vega);
      expect(strip, findsNothing);
    }
  });

  testWidgets('of several has the first, whose it is, and how many more there are', (tester) async {
    const casa = ChannelId('casa');
    final client = FakeClient(
      withTasks(
        [
          taskOf('a', 'vega', 'Rodar tudo', suiteSteps, done: 1, began: 30, channel: casa),
          taskOf('b', 'nilo', 'Corrigir', ['x'], state: waits(SuspendReasonKnown.stepsLeft), began: 20, channel: casa),
        ],
        channels: [
          aChannel('casa', name: 'casa', bots: ['vega', 'nilo']),
        ],
      ),
    );
    await openTalk(tester, client, at: '#/c/casa');
    expect(texts(tester, find.byType(TaskStrip)), [suiteSteps[1], 'Vega · Passo 2 de 4 · Rodar tudo · mais 1']);
  });

  testWidgets('cancels from the strip, and the conversation says how it ended', (tester) async {
    final client = FakeClient(withTasks([suite()]));
    await openTalk(tester, client, at: vega);
    await toggle(tester);
    await press(tester, 'Cancelar a tarefa');
    expect(saysOnScreen(tester, 'Cancelar “Rodar a suíte web”?'), isTrue);
    await steady(tester);
    await press(tester, 'Cancelar a tarefa');
    client.accept(client.idOf<CancelTask>());
    client.event(TaskChanged(task: suite(outcome: const TaskOutcomeCancelled())));
    await tester.pumpAndSettle();
    expect(strip, findsNothing);
    expect(find.text('Tarefa cancelada.'), findsOneWidget);
    expect(saysOnScreen(tester, 'Cancelada · Rodar a suíte web'), isTrue);
    await tester.pump(const Duration(seconds: 4));
  });

  testWidgets('the line at the end leads to the task', (tester) async {
    for (final (outcome, says) in const <(TaskOutcome, String)>[
      (TaskOutcomeDone(), 'Tarefa concluída · Rodar a suíte web'),
      (FailedTask(why: TaskFailureKnown.botFailed), 'Não deu certo · Rodar a suíte web'),
      (TaskOutcomeUnknown({'how': 'merged'}), 'Tarefa terminada · Rodar a suíte web'),
    ]) {
      await openTalk(tester, FakeClient(withTasks([suite(outcome: outcome)])), at: vega);
      expect(saysOnScreen(tester, says), isTrue, reason: '$says in ${texts(tester)}');
    }
    await tester.tap(find.byType(TaskEnd));
    await tester.pumpAndSettle();
    expect(tester.router.value, const TaskRoute(TaskId('suite')));
  });

  testWidgets('a step that ends builds nothing outside the strip', (tester) async {
    final client = FakeClient(withTasks([suite()]));
    await openTalk(tester, client, at: vega);
    final rebuilt = await rebuiltBy(tester, () => client.event(TaskChanged(task: suite(done: 3))));
    expect(rebuilt, isNotEmpty);
    expect(outside(rebuilt, find.byType(TaskStrip)), isEmpty);
  });

  testWidgets('leaves room for the field, with the steps open, large letters and a short window', (tester) async {
    for (final (size, scale) in const [(phone, 1.0), (phone, 2.0), (Size(844, 390), 1.0), (Size(844, 390), 2.0)]) {
      await openTalk(tester, FakeClient(withTasks([suite()])), at: vega, size: size, textScale: scale);
      await toggle(tester);
      expect(tester.takeException(), isNull, reason: '$size at $scale');
      final field = tester.getRect(find.byType(Composer));
      expect((Offset.zero & size).contains(field.bottomCenter), isTrue);
      expect(tester.getRect(find.byType(TaskStrip)).top, greaterThan(0), reason: '$size at $scale');
    }
  });

  testWidgets('the profile says how many go on, and leads to them', (tester) async {
    await openTalk(tester, FakeClient(withTasks(drawn())), at: vega, size: three);
    expect(find.text('1 em andamento'), findsOneWidget);
    await press(tester, 'Tarefas');
    expect(tester.router.value, const TaskRoute(TaskId('suite'), of: BotId('vega')));
  });

  testWidgets('the page of updates says which it would cut', (tester) async {
    Future<void> at(List<Task> tasks) => showApp(
      tester,
      client: FakeClient(withTasks(tasks).copyWith(update: updates['offer']!())),
      at: '#/ajustes/atualizacao',
    );
    await at(drawn());
    expect(find.text('2 tarefas vão parar e continuar depois'), findsOneWidget);
    await at([suite()]);
    expect(find.text('1 tarefa vai parar e continuar depois'), findsOneWidget);
    await tester.ensureVisible(find.text('Ver as tarefas'));
    await tester.pumpAndSettle();
    await press(tester, 'Ver as tarefas');
    expect(tester.router.value, const TasksRoute());
    await at([suite(state: waits(SuspendReasonKnown.stepsLeft))]);
    expect(find.text('Ver as tarefas'), findsNothing);
  });
}
