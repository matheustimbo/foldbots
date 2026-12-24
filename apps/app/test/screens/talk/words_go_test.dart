import 'package:app/screens/talk/composer.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'talk_kit.dart';

// `ui.test.tsx`, "where the owner's text goes".

const often = 'Quantas vezes eu repito a medição?';
const erase = 'Apago os dados antigos?';
const inWords = 'Responder com suas palavras';
const toWrite = 'Escrever uma mensagem';

BotRequest asksFor(String prompt, {String id = 'ask', String bot = 'bento', String channel = 'c1'}) =>
    wonders([question(prompt)], id: id, bot: bot, channel: channel);

/// Where the text goes, as the screen says it over the field or in it.
String? line(WidgetTester tester) => texts(
  tester,
  find.byType(Composer),
).where((text) => text.startsWith('Resposta para') || text == t.conversation.goesAsMessage).firstOrNull;

String? placeholder(WidgetTester tester) => texts(
  tester,
  find.byType(Composer),
).where((text) => text.startsWith('Mensagem para') || text.startsWith('Ou ')).firstOrNull;

List<String?> ownWordsIn(FakeClient client) => [
  for (final answer in client.commandsOf<AnswerBotRequest>())
    if (answer.reply case Replies(:final replies)) replies.first.ownWords,
];

void main() {
  setUpAll(loadFonts);

  testWidgets('a message stays a message when a request arrives while it is written', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await write(tester, 'Espere, não publique');
    await comes(tester, client, asksFor('Posso publicar agora?'));
    expect(line(tester), t.conversation.goesAsMessage);
    expect(hears(tester, '${t.conversation.goesAsMessage} ${t.conversation.notAnAnswer}'), isNotNull);
    await send(tester);
    // Nor does the next one become an answer by itself.
    await writeAndSend(tester, 'Obrigado');
    expect(postedIn(client), ['Espere, não publique', 'Obrigado']);
    expect(answersIn(client), isEmpty);
  });

  testWidgets('an answer stays with its question when another question arrives while it is written', (tester) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await write(tester, 'Três vezes');
    await comes(tester, client, asksFor(erase, id: 'second'));
    expect(line(tester), contains(often));
    await steady(tester);
    await send(tester);
    expect(answeredIn(client), ['ask']);
    expect(ownWordsIn(client), ['Três vezes']);
    expect(postedIn(client), isEmpty);
  });

  testWidgets('a text for an answer stays one when another request arrives after the owner went to the field', (
    tester,
  ) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await tester.tap(composerField);
    await tester.pumpAndSettle();
    await comes(tester, client, asksFor(erase, id: 'second'));
    expect(line(tester), contains(often));
    await steady(tester);
    await writeAndSend(tester, 'Três vezes');
    expect(answeredIn(client), ['ask']);
    expect(postedIn(client), isEmpty);
  });

  testWidgets('a text for a message stays one when a question comes whole after the owner went to the field', (
    tester,
  ) async {
    final client = bento(requests: [asksFor(often)])..change((state) => state.copyWith(details: {}));
    await openTalk(tester, client);
    expect(placeholder(tester), startsWith('Mensagem para'));
    await tester.tap(composerField);
    await tester.pumpAndSettle();
    await reads(tester, client, asksFor(often));
    await steady(tester);
    expect(find.text(inWords), findsOneWidget);
    expect(line(tester), t.conversation.goesAsMessage);
    await writeAndSend(tester, 'bom dia');
    expect(postedIn(client), ['bom dia']);
    expect(answersIn(client), isEmpty);
  });

  testWidgets('a field the owner left empty goes where it is offered next', (tester) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await tester.tap(composerField);
    await tester.pumpAndSettle();
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    await comes(tester, client, asksFor(erase, id: 'second'));
    expect(placeholder(tester), startsWith('Mensagem para'));
  });

  testWidgets('an answer whose question changed goes nowhere, and says why', (tester) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await write(tester, 'Três');
    client.change((state) => state.copyWith(details: {}));
    await tester.pumpAndSettle();
    await reads(tester, client, asksFor('Apago tudo?'));
    await steady(tester);
    expect(saysOnScreen(tester, 'A pergunta mudou. O seu texto continua aqui.'), isTrue);
    await send(tester);
    expect([postedIn(client), answersIn(client), inField(tester)], [<String>[], <Object>[], 'Três']);
  });

  testWidgets('a text left for later comes back with where it was going', (tester) async {
    final client = bento(
      channels: [
        aChannel('other', name: 'Outro', bots: ['bento']),
      ],
    );
    await openTalk(tester, client);
    await write(tester, 'Feche as repetidas');
    await goTo(tester, 'other');
    expect(inField(tester), '');
    await comes(tester, client, asksFor('Posso publicar agora?'));
    await goTo(tester, 'c1');
    await reads(tester, client, asksFor('Posso publicar agora?'));
    await steady(tester);
    expect(inField(tester), 'Feche as repetidas');
    await tester.tap(composerField);
    await tester.pumpAndSettle();
    await send(tester);
    expect(postedIn(client), ['Feche as repetidas']);
    expect(answersIn(client), isEmpty);
  });

  testWidgets('an answer whose question is gone goes nowhere, and the owner may send it as a message', (tester) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await write(tester, 'Três');
    resolves(client, const ResolutionWithdrawn());
    await tester.pumpAndSettle();
    expect(find.text(t.conversation.sendAsMessage), findsNothing);
    await writeAndSend(tester, 'Três vezes');
    expect([postedIn(client), answersIn(client), inField(tester)], [<String>[], <Object>[], 'Três vezes']);
    expect(saysOnScreen(tester, 'O bot retirou o pedido. O seu texto continua aqui.'), isTrue);
    expect(saysOnScreen(tester, 'Nada foi enviado.'), isTrue);
    await steady(tester);
    await press(tester, t.conversation.sendAsMessage);
    expect(postedIn(client), ['Três vezes']);
    expect([answersIn(client), inField(tester)], [<Object>[], '']);
  });

  testWidgets('what the owner tried for one question offers nothing for another that is gone by itself', (
    tester,
  ) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await write(tester, 'Três');
    resolves(client, const ResolutionWithdrawn());
    await tester.pumpAndSettle();
    await send(tester);
    expect(find.text(t.conversation.sendAsMessage), findsOneWidget);
    // They choose another question for the same text, and that one goes too.
    await comes(tester, client, asksFor('E onde guardo?', id: 'second'));
    await steady(tester);
    await press(tester, t.request.open);
    await reads(tester, client, asksFor('E onde guardo?', id: 'second'));
    await steady(tester);
    await press(tester, inWords);
    resolves(client, const ResolutionWithdrawn(), id: 'second');
    await steady(tester);
    expect(saysOnScreen(tester, 'O bot retirou o pedido'), isTrue);
    expect(find.text(t.conversation.sendAsMessage), findsNothing);
    expect(inField(tester), 'Três');
    await send(tester);
    expect(find.text(t.conversation.sendAsMessage), findsOneWidget);
    expect(postedIn(client), isEmpty);
  });

  testWidgets('a button that writes a message never becomes one that sends it', (tester) async {
    final client = bento(requests: [asksFor(often)]);
    await openTalk(tester, client);
    await write(tester, 'Três');
    ends(client, RequestAnswerKnown.dismiss, by: const ClientId('client-phone'));
    await steady(tester);
    expect(find.text(t.conversation.sendAsMessage), findsNothing);
    await press(tester, toWrite);
    expect([postedIn(client), inField(tester), line(tester)], [<String>[], 'Três', null]);
    await send(tester);
    expect(postedIn(client), ['Três']);
  });

  testWidgets('says where the text goes from its first letter on, after the question was answered by a button', (
    tester,
  ) async {
    final client = bento(requests: [plural()]);
    await openTalk(tester, client);
    await press(tester, inWords);
    await press(tester, 'Curta');
    expect(answeredIn(client), ['ask']);
    expect(placeholder(tester), startsWith('Mensagem para'));
    await write(tester, 'O');
    expect(hears(tester, 'Mensagem para Bento'), isNotNull);
    await writeAndSend(tester, 'Obrigado');
    expect(postedIn(client), ['Obrigado']);
  });

  testWidgets('keeps the request the owner chose when they leave with nothing written', (tester) async {
    final client = bento(
      requests: [
        asksFor(often),
        asksFor(erase, id: 'second'),
      ],
      channels: [
        aChannel('other', name: 'Outro', bots: ['bento']),
      ],
    );
    await openTalk(tester, client, size: const Size(1000, 1200));
    await press(tester, inWords);
    await goTo(tester, 'other');
    await goTo(tester, 'c1');
    expect(line(tester), contains(often));
  });

  group('a text in the field is whole when a button gives the field the focus back:', () {
    /// The next letter goes at the end of [draft], and takes the place of nothing.
    Future<void> goesOn(WidgetTester tester, String draft) async {
      expect(isInField(tester), isTrue);
      expect([inField(tester), selectedInField(tester)], [draft, TextSelection.collapsed(offset: draft.length)]);
      await types(tester, '!');
      expect(inField(tester), '$draft!');
    }

    testWidgets('the one that writes a message', (tester) async {
      final client = bento(requests: [asksFor(often)]);
      await openTalk(tester, client);
      await write(tester, 'Três vezes');
      ends(client, RequestAnswerKnown.dismiss, by: const ClientId('client-phone'));
      await steady(tester);
      await press(tester, toWrite);
      await goesOn(tester, 'Três vezes');
    }, variant: TargetPlatformVariant.desktop());

    testWidgets('the one that answers in words', (tester) async {
      final client = bento(
        requests: [
          asksFor(often),
          asksFor(erase, id: 'second'),
        ],
      );
      await openTalk(tester, client, size: const Size(1000, 1200));
      await write(tester, 'Três vezes');
      await steady(tester);
      await press(tester, inWords);
      expect(line(tester), contains(often));
      await goesOn(tester, 'Três vezes');
    }, variant: TargetPlatformVariant.desktop());

    testWidgets('the one that sends it as a message, when the bot takes no more', (tester) async {
      final client = bento(requests: [asksFor(often)]);
      await openTalk(tester, client);
      await write(tester, 'Três vezes');
      resolves(client, const ResolutionWithdrawn());
      await tester.pumpAndSettle();
      await send(tester);
      client.change(
        (state) => state.copyWith(
          bots: [for (final bot in state.bots) Bot.fromJson(bot.toJson()..['paused'] = true)],
          waitingFull: {const ChannelId('c1')},
        ),
      );
      await steady(tester);
      await press(tester, t.conversation.sendAsMessage);
      expect(postedIn(client), isEmpty);
      await goesOn(tester, 'Três vezes');
    }, variant: TargetPlatformVariant.desktop());
  });

  testWidgets('with two questions open it answers neither until the owner chooses one, the older too', (tester) async {
    final client = bento(
      requests: [
        asksFor(often),
        asksFor(erase, id: 'second'),
      ],
    );
    await openTalk(tester, client, size: const Size(1000, 1200));
    expect(placeholder(tester), startsWith('Mensagem para'));
    await press(tester, inWords);
    expect(isInField(tester), isTrue);
    expect(line(tester), contains(often));
    await steady(tester);
    await press(tester, inWords, at: 1);
    expect(line(tester), contains(erase));
    await steady(tester);
    await press(tester, inWords);
    await steady(tester);
    await writeAndSend(tester, 'Três');
    expect(answeredIn(client), ['ask']);
    // The other question waits, and what the owner writes next is not its answer.
    await writeAndSend(tester, 'Bom trabalho');
    expect(postedIn(client), ['Bom trabalho']);
    expect(answersIn(client), hasLength(1));
  });

  for (final (at, id, prompt, bot) in [
    (0, 'first', 'Uso o texto curto?', 'Traduções'),
    (1, 'second', 'Apago o rascunho?', 'Documentação'),
  ]) {
    testWidgets('in a channel, goes to the bot whose letter the owner chose: $bot', (tester) async {
      final client = bento(
        others: [
          aBot('jade', job: 'Traduções'),
          aBot('musgo', job: 'Documentação'),
        ],
        channels: [
          aChannel('release', name: 'Versão', bots: ['jade', 'musgo']),
        ],
        requests: [
          asksFor('Uso o texto curto?', id: 'first', bot: 'jade', channel: 'release'),
          asksFor('Apago o rascunho?', id: 'second', bot: 'musgo', channel: 'release'),
        ],
      );
      await openTalk(tester, client, at: '#/c/release', size: const Size(1000, 1200));
      await press(tester, inWords, at: at);
      expect(line(tester), allOf(contains(bot), contains(prompt)));
      await steady(tester);
      await writeAndSend(tester, 'Sim, pode');
      expect(answeredIn(client), [id]);
      expect(ownWordsIn(client), ['Sim, pode']);
    });
  }

  testWidgets('the owner may write a message while a question waits', (tester) async {
    final client = bento(requests: [plural()]);
    await openTalk(tester, client);
    expect(line(tester), contains(shortOrLong));
    await press(tester, toWrite);
    expect(isInField(tester), isTrue);
    await writeAndSend(tester, 'Já respondo');
    expect(postedIn(client), ['Já respondo']);
    expect(answersIn(client), isEmpty);
    expect(hears(tester, shortOrLong), isNotNull);
  });

  testWidgets('never answers a request to do something', (tester) async {
    final client = bento(requests: [push()]);
    await openTalk(tester, client);
    expect(find.text(inWords), findsNothing);
    await write(tester, 'Sim, aprovo');
    expect(line(tester), t.conversation.goesAsMessage);
    await send(tester);
    expect(postedIn(client), ['Sim, aprovo']);
    expect(answersIn(client), isEmpty);
  });
}
