import 'package:app/screens/panel/panel_screen.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/ui/press.dart';
import 'package:flutter_test/flutter_test.dart';

import '../talk/talk_kit.dart';

// `ui.test.tsx`: "says in the third column what each answer does, and who is in a channel".

void main() {
  setUpAll(loadFonts);

  final panel = find.byType(PanelScreen);
  Finder inPanel(Finder finder) => find.descendant(of: panel, matching: finder);

  FakeClient client({BotRequest? request}) => bento(
    others: [
      aBot('pipa', name: 'Pipa', activity: BotActivityKnown.error),
      aBot('vega', name: 'Vega'),
    ],
    channels: [
      aChannel('team', name: 'Equipe', bots: ['bento', 'pipa', 'vega']),
      aChannel('p1', bots: ['pipa']),
    ],
    requests: [?request],
  );

  testWidgets('stands beside the conversation from 1200 px, and not before', (tester) async {
    await openTalk(tester, client(), size: side);
    expect(panel, findsNothing);
    resize(tester, three);
    await tester.pumpAndSettle();
    expect(panel, findsOneWidget);
    expect(hears(tester, 'Sobre Bento'), isNotNull);
  });

  testWidgets('says what each answer does, and answers nothing', (tester) async {
    await openTalk(tester, client(request: push()), size: three);
    final said = texts(tester, panel);
    expect(
      said,
      containsAllInOrder(['Answers what is asked of it', 'Este pedido', 'Posso enviar a correção de HEIC?']),
    );
    expect(said, contains('No computador lume'));
    expect(
      said,
      containsAllInOrder([
        'O que cada resposta faz', //
        'Aprovar', 'Libera só este pedido.', //
        'Aprovar nesta sessão', 'Negar', 'Negar com um recado', 'Cancelar a tarefa', //
      ]),
    );
    // It explains. It does not answer: what there is to press edits the bot, and opens the channel it is in.
    expect(
      [for (final press in inPanel(find.byType(Press)).evaluate()) texts(tester, find.byWidget(press.widget)).join()],
      ['Editar Bento', contains('Tarefas'), contains('Rotinas'), contains('Equipe')],
    );
  });

  testWidgets('of a question, says what the options and the refusals do', (tester) async {
    final asked = wonders([
      const Question(
        header: '',
        prompt: shortOrLong,
        options: [
          QuestionOption(label: 'Curta', description: 'Cabe no celular'),
          QuestionOption(label: 'Completa', description: ''),
        ],
        multiple: false,
        ownWords: true,
        required_: true,
      ),
    ]);
    expect(whatAnswersDo(asked).map((each) => each.$1), ['Curta', 'Dispensar a pergunta', 'Cancelar a tarefa']);
    await openTalk(tester, client(request: asked), size: three);
    expect(texts(tester, panel), containsAllInOrder(['Curta', 'Cabe no celular', 'Dispensar a pergunta']));
  });

  testWidgets('leads to the channels of the bot, and says who is in one, each with its sign', (tester) async {
    await openTalk(tester, client(request: push()), size: three);
    await tester.ensureVisible(inPanel(find.textContaining('Equipe')));
    await tester.pumpAndSettle();
    await tester.tap(inPanel(find.textContaining('Equipe')));
    await tester.pumpAndSettle();
    expect(hears(tester, 'Sobre #Equipe'), isNotNull);
    final said = texts(tester, panel);
    expect(
      said,
      containsAllInOrder([
        'Quem está aqui',
        'Bento',
        'Posso enviar a correção de HEIC?',
        'Pergunta',
        'Pipa',
        'Parou',
        'Vega',
      ]),
    );
    await tester.tap(inPanel(find.text('Pipa')));
    await tester.pumpAndSettle();
    expect(tester.widget<TalkScreen>(find.byType(TalkScreen)).channelId, const ChannelId('p1'));
  });

  testWidgets('a bot with no conversation of its own opens nothing', (tester) async {
    await openTalk(tester, client(), size: three, at: '#/c/team');
    expect(inPanel(find.byType(Press)), findsNWidgets(2));
  });

  testWidgets('with the text at 200%, nothing of a request is cut', (tester) async {
    await openTalk(tester, client(request: push()), size: three, textScale: 2);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an event it does not show builds nothing of it again', (tester) async {
    final shown = client(request: push());
    await openTalk(tester, shown, size: three);
    for (final event in <Event>[
      MessageCreated(
        message: aMessage('t1', channel: 'team', bot: 'vega', text: 'Medi.'),
      ),
      MessageCreated(
        message: aMessage('m2', channel: 'c1', bot: 'bento', text: 'Oi de novo.'),
      ),
      const BotActivityChanged(botId: BotId('lila'), activity: BotActivityKnown.working),
    ]) {
      final rebuilt = await rebuiltBy(tester, () => shown.event(event));
      final faces = {
        for (final e in rebuilt)
          if (e.findAncestorWidgetOfExactType<PanelScreen>() != null) e.widget,
      };
      expect(faces, isEmpty, reason: '$event');
    }
  });
}
