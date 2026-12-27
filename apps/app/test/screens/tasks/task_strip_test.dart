import 'package:app/routes/route.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/task_strip.dart';
import 'package:app/screens/tasks/task_ring.dart';
import 'package:app/ui/avatar.dart';
import 'package:app/words/time.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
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

  const casa = ChannelId('casa');
  Task inCasa(String bot, String title, {TaskState state = const TaskStateRunning(), int began = 30, int done = 2}) =>
      taskOf('casa-$bot', bot, title, suiteSteps, done: done, state: state, began: began, channel: casa);
  FakeClient ofCasa(List<Task> tasks, {List<Message>? messages}) => FakeClient(
    withTasks(
      tasks,
      messages: messages,
      channels: [
        aChannel('casa', name: 'casa', bots: ['vega', 'nilo', 'iris']),
      ],
    ),
  );
  List<Task> allThree({TaskState nilo = const TaskStateRunning()}) => [
    inCasa('vega', 'Rodar tudo', began: 40),
    inCasa('iris', 'Conferir', began: 30, done: 0),
    inCasa('nilo', 'Corrigir a busca', state: nilo, began: 20),
  ];

  testWidgets('in a channel the strip of one task says whose it is', (tester) async {
    await openTalk(tester, ofCasa([inCasa('vega', 'Rodar tudo')]), at: '#/c/casa');
    expect(texts(tester, find.byType(TaskStrip)), [suiteSteps[2], 'Vega · Passo 3 de 4 · Rodar tudo']);
  });

  group('of more than one bot', () {
    testWidgets('is one line with their faces, and opens on a row for each', (tester) async {
      await openTalk(tester, ofCasa(allThree()), at: '#/c/casa');
      final strip = find.byType(TaskStrip);
      expect(texts(tester, strip), ['3 bots com tarefas', 'Vega, Íris e Nilo']);
      expect(find.descendant(of: strip, matching: find.byType(Avatar)), findsNWidgets(3));
      await tester.tap(find.text('3 bots com tarefas'));
      await tester.pumpAndSettle();
      expect(texts(tester, strip).skip(2), [
        suiteSteps[2], 'Vega · Passo 3 de 4', //
        suiteSteps[0], 'Íris · Passo 1 de 4',
        suiteSteps[2], 'Nilo · Passo 3 de 4',
      ]);
      expect(find.text('Cancelar a tarefa'), findsNothing);
    });

    testWidgets('has the one that waits for the owner first', (tester) async {
      await openTalk(tester, ofCasa(allThree(nilo: waits(SuspendReasonKnown.awaitingAuthorization))), at: '#/c/casa');
      final strip = find.byType(TaskStrip);
      expect(texts(tester, strip).first, 'Nilo espera sua resposta');
      expect(saysOnScreen(tester, 'Mais 2 tarefas abertas'), isTrue);
      final faces = tester.widgetList<Avatar>(find.descendant(of: strip, matching: find.byType(Avatar)));
      expect(faces.first.bot.name, 'Nilo');
      await tester.tap(find.textContaining('espera sua resposta'));
      await tester.pumpAndSettle();
      expect(texts(tester, strip).skip(2).take(2), ['Corrigir a busca', 'Nilo · Espera sua resposta']);
    });

    testWidgets('says how many wait, when it is more than one', (tester) async {
      final left = waits(SuspendReasonKnown.stepsLeft);
      await openTalk(
        tester,
        ofCasa([inCasa('vega', 'Rodar', state: left, began: 40), inCasa('nilo', 'Corrigir', state: left)]),
        at: '#/c/casa',
      );
      expect(texts(tester, find.byType(TaskStrip)), ['2 bots esperam sua resposta', 'Vega e Nilo']);
    });

    testWidgets('leads from a row to its task by the keyboard, and Escape closes it', (tester) async {
      await openTalk(tester, ofCasa(allThree()), at: '#/');
      await goTo(tester, 'casa');
      focusIn(tester, find.byType(TaskStrip));
      await tester.pump();
      await key(tester, LogicalKeyboardKey.enter);
      expect(saysOnScreen(tester, 'Íris · Passo 1 de 4'), isTrue);
      await key(tester, LogicalKeyboardKey.escape);
      expect(saysOnScreen(tester, 'Íris · Passo 1 de 4'), isFalse);
      await key(tester, LogicalKeyboardKey.enter);
      await press(tester, suiteSteps[0]);
      expect(tester.router.value, const TaskRoute(TaskId('casa-iris')));
    });

    testWidgets('fits with large letters and in a short window', (tester) async {
      for (final (size, scale) in const [(phone, 2.0), (Size(844, 390), 1.0), (Size(844, 390), 2.0)]) {
        await openTalk(tester, ofCasa(allThree()), at: '#/c/casa', size: size, textScale: scale);
        await tester.tap(find.text('3 bots com tarefas'));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: '$size at $scale');
        expect(tester.getRect(find.byType(TaskStrip)).top, greaterThan(0), reason: '$size at $scale');
        await tester.tap(find.text('3 bots com tarefas'));
      }
    });
  });

  group('one that failed in silence', () {
    const asks = 'O que houve? Veja se dá para continuar de onde parou.';
    Task failed({bool? saidWhy = false}) => suite(
      outcome: FailedTask(why: TaskFailureKnown.botFailed, saidWhy: saidWhy),
      attempt: 3,
    );
    Message said(String id, int ago, {String text = 'Vou rodar tudo.', String channel = 'talk-vega'}) =>
        aMessage(id, channel: channel, bot: 'vega', text: text, sentAt: before(ago));

    testWidgets('says where the bot stopped, and only writes the question in the field', (tester) async {
      final client = FakeClient(withTasks([failed()], messages: [said('m1', 29)]));
      await openTalk(tester, client, at: vega);
      expect(find.text('Vega parou sem dizer por quê'), findsNothing, reason: 'its name is isolated');
      expect(saysOnScreen(tester, 'Vega parou sem dizer por quê'), isTrue);
      expect(
        saysOnScreen(
          tester,
          'Tentou 3 vezes e parou no passo 3, “${suiteSteps[2]}”. Os 2 passos feitos ficaram na pasta.',
        ),
        isTrue,
      );
      await press(tester, 'Perguntar o que houve');
      expect((inField(tester), isInField(tester)), (asks, true));
      expect(client.commandsOf<PostMessage>(), isEmpty);
      await press(tester, 'Perguntar o que houve');
      expect(inField(tester), asks, reason: 'once is enough');
    });

    testWidgets('keeps what the owner wrote', (tester) async {
      await openTalk(tester, FakeClient(withTasks([failed()], messages: [said('m1', 29)])), at: vega);
      await tester.enterText(composerField, 'Oi.');
      await press(tester, 'Perguntar o que houve');
      expect(inField(tester), 'Oi. $asks');
    });

    testWidgets('is not said of one that said why, nor when it is not known', (tester) async {
      for (final (said, motive) in [(true, true), (null, false)]) {
        final client = FakeClient(withTasks([failed(saidWhy: said)]));
        await openTalk(tester, client, at: vega);
        expect(saysOnScreen(tester, 'Não deu certo · Rodar a suíte web'), isTrue);
        expect(saysOnScreen(tester, 'sem dizer por quê'), isFalse);
        await tester.pumpWidget(const SizedBox());
        await showApp(tester, client: client, at: '#/tarefas/suite');
        expect(saysOnScreen(tester, 'motivo'), motive);
        expect(find.text('Ver o que houve'), findsOneWidget);
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('leaves the conversation once the bot wrote again', (tester) async {
      final client = FakeClient(
        withTasks(
          [failed()],
          messages: [
            said('m1', 29),
            said('m2', 1, text: 'Faltou algo.'),
          ],
        ),
      );
      await openTalk(tester, client, at: vega);
      expect(saysOnScreen(tester, 'Não deu certo · Rodar a suíte web'), isTrue);
      expect(saysOnScreen(tester, 'sem dizer por quê'), isFalse);
    });

    testWidgets('from its page leads to the conversation, with the question in the field', (tester) async {
      final client = FakeClient(withTasks([failed()], messages: [said('m1', 29)]));
      for (final size in [phone, three]) {
        await showApp(tester, client: client, at: '#/tarefas/suite', size: size);
        expect(saysOnScreen(tester, 'Não deixou mensagem com o motivo.'), isTrue);
        await press(tester, 'Perguntar o que houve');
        expect(tester.router.value, const TalkRoute(ChannelId('talk-vega')));
        expect((inField(tester), isInField(tester)), (asks, true));
        expect(client.commandsOf<PostMessage>(), isEmpty);
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('in a channel the question says whom', (tester) async {
      final task = taskOf(
        'c',
        'vega',
        'Rodar',
        suiteSteps, //
        done: 1,
        outcome: const FailedTask(why: TaskFailureKnown.interrupted, saidWhy: false),
        channel: casa,
      );
      await openTalk(
        tester,
        ofCasa([task], messages: [said('m1', 29, channel: 'casa')]),
        at: '#/c/casa',
      );
      await press(tester, 'Perguntar o que houve');
      expect(inField(tester), 'Vega, o que houve? Veja se dá para continuar de onde parou.');
    });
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
    // Vega and Tomé go on by themselves: only Lola may not, and Nilo waits.
    expect(find.text(t.update.offer.both(1, 1)), findsOneWidget);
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
