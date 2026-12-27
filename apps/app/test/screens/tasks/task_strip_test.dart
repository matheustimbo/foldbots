import 'package:app/routes/route.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/talk_header.dart';
import 'package:app/screens/talk/task_strip.dart';
import 'package:app/screens/tasks/task_facts.dart';
import 'package:app/screens/tasks/task_ring.dart';
import 'package:app/store/answerers.dart';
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
      final asks = waits(SuspendReasonKnown.awaitingAuthorization);
      await openTalk(
        tester,
        ofCasa([inCasa('vega', 'Rodar', state: asks, began: 40), inCasa('nilo', 'Corrigir', state: asks)]),
        at: '#/c/casa',
      );
      expect(texts(tester, find.byType(TaskStrip)), ['2 bots esperam sua resposta', 'Vega e Nilo']);
    });

    testWidgets('says of one that stopped before the end only that it stopped', (tester) async {
      final left = waits(SuspendReasonKnown.stepsLeft);
      final asks = waits(SuspendReasonKnown.awaitingAuthorization);
      Future<List<String>> says(List<Task> tasks) async {
        await openTalk(tester, ofCasa(tasks), at: '#/c/casa');
        return texts(tester, find.byType(TaskStrip));
      }

      expect(await says(allThree(nilo: left)), ['Nilo parou antes do fim', 'Mais 2 tarefas abertas']);
      final vega = inCasa('vega', 'Rodar', state: left, began: 40);
      expect(await says([vega, inCasa('nilo', 'Corrigir', state: left)]), [
        '2 bots pararam antes do fim',
        'Vega e Nilo',
      ]);
      // Who truly waits has the head, and the first row.
      expect(await says([vega, inCasa('nilo', 'Corrigir', state: asks)]), [
        'Nilo espera sua resposta',
        'Mais 1 tarefa aberta',
      ]);
      await tester.tap(find.byType(TaskStrip));
      await tester.pumpAndSettle();
      expect(texts(tester, find.byType(TaskStrip)).skip(2), [
        'Corrigir', 'Nilo · Espera sua resposta', //
        'Rodar', 'Vega · Parou com 2 passos por fazer',
      ]);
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
        if (size.height < 400 && scale > 1) {
          expect(tester.router.value.isTasks, isTrue, reason: 'with no room for a row it leads to them');
          continue;
        }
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

    final inChannel = taskOf(
      'c',
      'vega',
      'Rodar',
      suiteSteps, //
      done: 1,
      outcome: const FailedTask(why: TaskFailureKnown.interrupted, saidWhy: false),
      channel: casa,
    );
    const asksVega = 'Vega, o que houve? Veja se dá para continuar de onde parou.';
    FakeClient silentInCasa({List<BotRequest> requests = const []}) => FakeClient(
      withTasks(
        [inChannel],
        messages: [said('m1', 29, channel: 'casa')],
        requests: requests,
        channels: [
          aChannel('casa', name: 'casa', bots: ['vega', 'nilo', 'iris']),
        ],
      ),
    );

    testWidgets('in a channel the question goes to that bot alone, and it is seen before it goes', (tester) async {
      final client = silentInCasa();
      await openTalk(tester, client, at: '#/c/casa', device: TestDevice({Answerers.choiceKey: '{"casa":["nilo"]}'}));
      expect(saysOnScreen(tester, 'Só Nilo'), isTrue);
      await press(tester, 'Perguntar o que houve');
      expect(inField(tester), asksVega);
      expect(saysOnScreen(tester, 'Só Vega'), isTrue);
      expect(client.commandsOf<PostMessage>(), isEmpty);
      await send(tester);
      final sent = client.commandsOf<PostMessage>().single;
      expect(sent.text, asksVega);
      expect(sent.to, const [BotId('vega')]);
    });

    testWidgets('from its page, the question in a channel goes to that bot alone too', (tester) async {
      await showApp(tester, client: silentInCasa(), at: '#/tarefas/c');
      await press(tester, 'Perguntar o que houve');
      expect((inField(tester), saysOnScreen(tester, 'Só Vega')), (asksVega, true));
    });

    test('is not offered in a channel where a message goes to all, nor of a bot that is there no more', () {
      final state = silentInCasa().state;
      expect(canAskWhy(state, inChannel), isTrue);
      expect(canAskWhy(state.copyWith(serviceVersion: (4,)), inChannel), isFalse);
      expect(
        canAskWhy(
          state.copyWith(
            channels: [
              aChannel('casa', name: 'casa', bots: ['nilo', 'iris']),
            ],
          ),
          inChannel,
        ),
        isFalse,
      );
      expect(canAskWhy(FakeClient(withTasks([failed()])).state.copyWith(serviceVersion: (4,)), failed()), isTrue);
    });

    testWidgets('leaves an answer that the owner writes as it is, and who answers too', (tester) async {
      final asked = wonders([question(shortOrLong)], bot: 'nilo', channel: 'casa');
      final client = silentInCasa(requests: [asked]);
      client.change((state) => state.copyWith(requests: [summaryAs(asked)]));
      final device = TestDevice();
      await openTalk(tester, client, at: '#/c/casa', size: const Size(390, 2400), device: device);
      await write(tester, 'A completa');
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      await press(tester, 'Perguntar o que houve');
      expect((inField(tester), isInField(tester)), ('A completa', true));
      expect(device.kept[Answerers.choiceKey], isNull);
      await send(tester);
      expect(client.commandsOf<PostMessage>(), isEmpty);
      expect(answeredIn(client), ['ask']);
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

  group('with a keyboard up', () {
    // Each phone with its own.
    const phones = [
      (Size(320, 568), 253.0, 2.0),
      (Size(375, 667), 300.0, 2.0),
      (phone, 336.0, 2.0),
      (Size(320, 568), 253.0, 1.0),
    ];
    Future<void> keyboard(WidgetTester tester, double tall) async {
      tester.view.viewInsets = FakeViewPadding(bottom: tall);
      await tester.pumpAndSettle();
    }

    for (final (size, tall, scale) in phones) {
      for (final (at, client) in [
        (vega, () => FakeClient(withTasks([suite()]))),
        ('#/c/casa', () => ofCasa(allThree())),
      ]) {
        testWidgets('the field is whole at ${size.width.toInt()}x${size.height.toInt()}, letters $scale, $at', (
          tester,
        ) async {
          await openTalk(tester, client(), at: at, size: size, textScale: scale);
          await tester.tap(find.byType(TaskStrip));
          await tester.pumpAndSettle();
          await tester.showKeyboard(composerField);
          await keyboard(tester, tall);
          expect(tester.takeException(), isNull);
          final field = tester.getRect(find.byType(Composer));
          expect(field.bottom, lessThanOrEqualTo(size.height - tall));
          final head = tester.getRect(find.byType(TalkHeader)).bottom;
          expect(field.top, greaterThanOrEqualTo(head));
          final strip = tester.getRect(find.byType(TaskStrip));
          expect(strip.bottom, lessThanOrEqualTo(field.top));
          if (strip.height > 0) expect(strip.top, greaterThanOrEqualTo(head));
        });
      }
    }

    testWidgets('it closes with no room to be read, and a press makes the room', (tester) async {
      const size = Size(320, 568);
      await openTalk(tester, FakeClient(withTasks([suite()])), at: vega, size: size);
      await toggle(tester);
      await tester.showKeyboard(composerField);
      await keyboard(tester, 340);
      expect(find.text('Ver a tarefa'), findsNothing);
      await toggle(tester);
      expect(isInField(tester), isFalse);
      await keyboard(tester, 0);
      expect(find.text('Ver a tarefa'), findsOneWidget);
    });
  });

  testWidgets('in a window with no room for it open, it leads to the task', (tester) async {
    final client = ofCasa([inCasa('vega', 'Rodar tudo')]);
    await openTalk(tester, client, at: '#/c/casa', size: const Size(844, 390), textScale: 2);
    await toggle(tester);
    expect(tester.router.value, const TaskRoute(TaskId('casa-vega')));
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
