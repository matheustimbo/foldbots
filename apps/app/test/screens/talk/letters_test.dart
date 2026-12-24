import 'package:app/screens/talk/letter.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/screens/talk/talk_header.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'talk_kit.dart';

// `ui.test.tsx`: a request that arrives while the conversation is open, buttons that move, what cannot be taken back,
// a bot that stopped, an answer the service rejects, and how a request ends.

void main() {
  setUpAll(loadFonts);

  final force = push(id: 'force', command: 'git push --force');

  group('a request that arrives while the conversation is open', () {
    testWidgets('is closed until the owner opens it: no answer, nothing read, and one button', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client, size: const Size(1000, 1200));
      await comes(tester, client, force);
      expect(find.byType(ClosedLetter), findsOneWidget);
      expect(find.text('Aprovar'), findsOneWidget);
      expect(find.text('git push --force'), findsNothing);
      expect(client.commandsOf<ReadRequest>(), isEmpty);
      final closed = heard(tester).lastWhere((node) => isButton(node) && node.label.contains('Pedido de'));
      expect(closed.flagsCollection.isExpanded.toBoolOrNull(), isFalse);
      await steady(tester);
      await focusOn(tester, t.request.open);
      await key(tester, LogicalKeyboardKey.enter);
      expect(client.commandsOf<ReadRequest>().single.requestId, force.requestId);
      await reads(tester, client, force);
      expect(find.byType(ClosedLetter), findsNothing);
      expect(find.text('git push --force'), findsOneWidget);
      expect(find.text('Negar'), findsNWidgets(2));
      // The button is gone. The focus is on the letter it opened.
      final focused = FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<Letter>();
      expect(focused?.request.requestId, force.requestId);
    });

    testWidgets('is closed with nothing else open too, and open when the owner comes back', (tester) async {
      final client = bento(
        channels: [
          aChannel('other', name: 'Outro', bots: ['bento']),
        ],
      );
      await openTalk(tester, client);
      await comes(tester, client, force);
      expect(find.byType(ClosedLetter), findsOneWidget);
      await goTo(tester, 'other');
      await goTo(tester, 'c1');
      await reads(tester, client, force);
      expect(find.text('git push --force'), findsOneWidget);
    });
  });

  group('buttons that move', () {
    testWidgets('do nothing for a second after a letter arrives or leaves, by pointer or keyboard, and then work', (
      tester,
    ) async {
      final client = bento(requests: [push()]);
      await showApp(tester, client: client, at: '#/c/c1');
      Future<void> nothing() async {
        await press(tester, 'Negar');
        await focusOn(tester, 'Negar');
        await key(tester, LogicalKeyboardKey.enter);
        expect(visible(tester, 'Negar?'), isFalse);
      }

      await nothing();
      await steady(tester);
      await comes(tester, client, force);
      await nothing();
      await steady(tester);
      // Another device answers the new one: the letters move again.
      resolves(client, const ResolutionWithdrawn(), id: 'force');
      await tester.pumpAndSettle();
      await nothing();
      await steady(tester);
      await pressTwice(tester, 'Negar');
      expect(answeredIn(client), ['ask']);
    });

    testWidgets('say that they wait, and a press on one says why nothing happened', (tester) async {
      await showApp(
        tester,
        client: bento(requests: [push()]),
        at: '#/c/c1',
      );
      final why = t.refused.steadying;
      expect(find.text(why), findsNothing);
      await press(tester, 'Negar');
      expect(find.descendant(of: find.byType(TalkHeader), matching: find.text(why)), findsOneWidget);
      expect(hears(tester, why)?.flagsCollection.isLiveRegion, isTrue);
      await tester.pump(const Duration(seconds: 4));
      await tester.pumpAndSettle();
      expect(find.text(why), findsNothing);
    });

    testWidgets('include the options of a form', (tester) async {
      await showApp(
        tester,
        client: bento(requests: [labels()]),
        at: '#/c/c1',
        size: const Size(1000, 1400),
      );
      await press(tester, 'bug');
      await focusOn(tester, 'bug');
      await key(tester, LogicalKeyboardKey.space);
      expect(isChecked(tester, 'bug'), isFalse);
      await steady(tester);
      await press(tester, 'bug');
      expect(isChecked(tester, 'bug'), isTrue);
    });

    testWidgets('take one choice of several with the arrows, once they stand still', (tester) async {
      await showApp(
        tester,
        client: bento(requests: [labels()]),
        at: '#/c/c1',
        size: const Size(1000, 1400),
      );
      await focusOn(tester, 'Sim');
      await key(tester, LogicalKeyboardKey.arrowDown);
      expect(isChecked(tester, 'Não'), isFalse);
      await steady(tester);
      await focusOn(tester, 'Sim');
      await key(tester, LogicalKeyboardKey.arrowDown);
      expect(isChecked(tester, 'Não'), isTrue);
      expect(isChecked(tester, 'Sim'), isFalse);
    });

    testWidgets('include what takes a choice back', (tester) async {
      await showApp(
        tester,
        client: bento(requests: [labels()]),
        at: '#/c/c1',
        size: const Size(1000, 1400),
      );
      await steady(tester);
      await tester.tap(find.text('Sim'));
      await tester.pumpAndSettle();
      // The letter grew by it, and moved.
      await press(tester, t.request.clear);
      expect(isChecked(tester, 'Sim'), isTrue);
      await steady(tester);
      await press(tester, t.request.clear);
      expect(isChecked(tester, 'Sim'), isFalse);
    });

    testWidgets('an answer the client does not take yet is said at the top, and no longer than it is true', (
      tester,
    ) async {
      final client = bento(requests: [push(), force]);
      await openTalk(tester, client, size: const Size(1000, 1200));
      await pressTwice(tester, 'Negar');
      ends(client, RequestAnswerKnown.deny);
      await steady(tester); // the letters stand still: only the client's own guard is left
      await pressTwice(tester, 'Negar');
      expect(answeredIn(client), ['ask']);
      expect(find.descendant(of: find.byType(TalkHeader), matching: find.text(t.refused.notTaken)), findsOneWidget);
      await tester.pump(const Duration(seconds: 4));
      await tester.pumpAndSettle();
      expect(find.text(t.refused.notTaken), findsNothing);
    });
  });

  group('what cannot be taken back', () {
    final acts = <(String, String, BotRequest, Object)>[
      ('denies', 'Negar', push(), {'answer': 'deny'}),
      ('cancels the task', 'Cancelar a tarefa', push(), {'answer': 'cancelTask'}),
      ('cancels the task of a question', 'Cancelar a tarefa', plural(), {'answer': 'cancelTask'}),
      ('dismisses a question', 'Dispensar a pergunta', plural(), {'answer': 'dismiss'}),
      ('dismisses a form', 'Dispensar a pergunta', labels(), {'answer': 'dismiss'}),
    ];
    for (final (name, says, request, answer) in acts) {
      testWidgets('$name only at the second press, on the control that asked', (tester) async {
        final client = bento(requests: [request]);
        await openTalk(tester, client, size: const Size(1000, 1400));
        await press(tester, says);
        expect(visible(tester, '$says?'), isTrue);
        expect(answersIn(client), isEmpty);
        await key(tester, LogicalKeyboardKey.escape);
        expect(visible(tester, '$says?'), isFalse);
        expect(find.byType(Letter), findsOneWidget); // Escape took the question back, and not the conversation
        await steady(tester);
        await pressTwice(tester, says);
        expect(answersIn(client), [answer]);
      });
    }

    testWidgets('discards a text that was not sent only at the second press', (tester) async {
      final client = bento();
      await openTalk(tester, client);
      await writeAndSend(tester, 'Texto recusado');
      client.reject(client.idOf<PostMessage>(), CommandRejectionKnown.invalid);
      await steady(tester);
      await press(tester, 'Descartar');
      expect(ownBalloons(tester), ['Texto recusado']);
      await steady(tester);
      await press(tester, 'Descartar?');
      expect(ownBalloons(tester), isEmpty);
    });

    testWidgets('asks again when the request is no longer the one it asked about', (tester) async {
      final client = bento(requests: [push(approvals: const [])]);
      await openTalk(tester, client);
      await press(tester, 'Cancelar a tarefa');
      expect(visible(tester, 'Cancelar a tarefa?'), isTrue);
      // As long as the one before, and with nothing to approve: nothing moves, and only what it says is another.
      final other = push(command: 'git push origin fix/heic-arm65', approvals: const []);
      client.change(
        (state) => state.copyWith(
          details: {
            for (final MapEntry(:key, :value) in state.details.entries)
              key: RequestDetailRead(request: other, approvalToken: value.approvalToken),
          },
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('git push origin fix/heic-arm65'), findsOneWidget);
      expect(visible(tester, 'Cancelar a tarefa?'), isFalse);
      expect(answersIn(client), isEmpty);
    });

    testWidgets('asks again when the note is no longer the one it asked about', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      final note = find.descendant(of: find.byType(Letter), matching: find.byType(EditableText));
      await press(tester, 'Negar com um recado');
      await write(tester, 'Espere o CI', into: note);
      await steady(tester);
      await press(tester, t.request.sendNote);
      expect(visible(tester, '${t.request.sendNote}?'), isTrue);
      await write(tester, 'Pode seguir', into: note);
      expect(visible(tester, '${t.request.sendNote}?'), isFalse);
      expect(answersIn(client), isEmpty);
    });

    testWidgets('everything else takes one press', (tester) async {
      for (final (request, says, answer) in [(push(), 'Aprovar', 'approveOnce'), (plural(), 'Curta', 'reply')]) {
        final client = bento(requests: [request]);
        await tester.pumpWidget(const SizedBox());
        await openTalk(tester, client);
        await press(tester, says);
        expect(answersIn(client).single['answer'], answer);
      }
    });
  });

  group('a bot that stopped', () {
    testWidgets('and asks nothing says so in a letter with nothing to press', (tester) async {
      await openTalk(tester, bento(activity: BotActivityKnown.error));
      expect(hears(tester, 'Tarefa interrompida. A tarefa parou antes do fim'), isNotNull);
      final letter = find.byType(StoppedLetter);
      expect(texts(tester, letter), contains('Escreva abaixo o que fazer agora.'));
      expect(find.descendant(of: letter, matching: find.byType(Press)), findsNothing);
      expect(texts(tester, find.byType(TalkHeader)), contains('Parou'));
    });

    testWidgets('and asks heads its request so, with the answers it offers', (tester) async {
      await openTalk(tester, bento(activity: BotActivityKnown.error, requests: [push()]));
      expect(hears(tester, 'Tarefa interrompida. Posso rodar este comando?'), isNotNull);
      expect(find.text('Cancelar a tarefa'), findsOneWidget);
      expect(find.byType(StoppedLetter), findsNothing);
    });
  });

  group('an answer the service rejects', () {
    // The reason, its sentence, and whether the owner can answer again.
    for (final (reason, sentence, again) in <(CommandRejection, String, bool)>[
      (CommandRejectionKnown.unknownCommand, 'O serviço não conhece essa ação.', true),
      (CommandRejectionKnown.helloFirst, 'A conexão com o serviço ainda não estava pronta.', true),
      (CommandRejectionKnown.notFound, 'O serviço não encontrou o destino.', false),
      (CommandRejectionKnown.notOffered, 'Esse pedido não aceita essa resposta.', true),
      (CommandRejectionKnown.requestEnded, 'O pedido já tinha terminado.', false),
      (CommandRejectionKnown.notShown, 'O serviço precisa que você leia o pedido de novo antes de aprovar.', true),
      (CommandRejectionKnown.idReused, 'O serviço confundiu essa ação com outra.', true),
      (CommandRejectionKnown.invalid, 'O serviço não aceitou o conteúdo.', true),
      (
        const CommandRejectionUnknown('quotaExceeded'),
        'O serviço recusou por um motivo que esta versão não conhece.',
        true,
      ),
    ]) {
      testWidgets('${reason.toJson()}: says so in its own sentence', (tester) async {
        final client = bento(requests: [push()]);
        await openTalk(tester, client);
        await press(tester, 'Aprovar');
        client.reject(client.idOf<AnswerBotRequest>(), reason);
        await steady(tester, client);
        expect(texts(tester, find.byType(Letter)), contains('Sua resposta não foi aceita. $sentence'));
        expect(find.text('Negar').evaluate().isNotEmpty, again);
        if (reason != CommandRejectionKnown.notShown) return;
        // The request is read again, and only then can be approved.
        await reads(tester, client, push());
        await steady(tester, client);
        await press(tester, 'Aprovar');
        expect(answersIn(client), hasLength(2));
      });
    }

    testWidgets('keeps what the owner filled in', (tester) async {
      final client = bento(requests: [labels()]);
      await openTalk(tester, client, size: const Size(1000, 1400));
      await press(tester, 'triagem');
      await press(tester, 'Enviar resposta');
      client.reject(client.idOf<AnswerBotRequest>(), CommandRejectionKnown.invalid);
      await steady(tester, client);
      expect(saysOnScreen(tester, 'Sua resposta não foi aceita'), isTrue);
      expect(isChecked(tester, 'triagem'), isTrue);
      await press(tester, 'Enviar resposta');
      expect(answersIn(client), hasLength(2));
    });

    testWidgets('keeps a note not sent yet when the owner leaves the conversation', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      final note = find.descendant(of: find.byType(Letter), matching: find.byType(EditableText));
      await press(tester, 'Negar com um recado');
      await write(tester, 'Espere o CI', into: note);
      expect(wouldLose(tester), isTrue);
      await key(tester, LogicalKeyboardKey.escape);
      expect(find.byType(Letter), findsNothing);
      await goTo(tester, 'c1');
      expect(tester.widget<EditableText>(note).controller.text, 'Espere o CI');
    });

    testWidgets('keeps the note, and the words from the field, where the owner sees them', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      final note = find.descendant(of: find.byType(Letter), matching: find.byType(EditableText));
      await press(tester, 'Negar com um recado');
      await write(tester, 'Espere o CI', into: note);
      await steady(tester);
      await pressTwice(tester, t.request.sendNote);
      client.reject(client.idOf<AnswerBotRequest>(), CommandRejectionKnown.invalid);
      await tester.pumpAndSettle();
      expect(tester.widget<EditableText>(note).controller.text, 'Espere o CI');

      final asked = bento(requests: [plural()]);
      await tester.pumpWidget(const SizedBox());
      await openTalk(tester, asked);
      await writeAndSend(tester, 'A curta no celular');
      asked.reject(asked.idOf<AnswerBotRequest>(), CommandRejectionKnown.invalid);
      await tester.pumpAndSettle();
      final kept = tester.widget<OwnBalloon>(find.byType(OwnBalloon));
      expect((kept.text, kept.isFailed), ('A curta no celular', true));
    });
  });

  group('how a request ends', () {
    const other = ClientId('client-phone');
    const me = ClientId('client-this');
    for (final (resolution, head, answer) in <(Resolution, String, String?)>[
      (
        const ClientAnswer(clientId: me, answer: RequestAnswerKnown.approveForSession),
        'Respondido',
        'Aprovar nesta sessão',
      ),
      (const ClientAnswer(clientId: me, answer: RequestAnswerKnown.cancelTask), 'Respondido', 'Cancelar a tarefa'),
      (const ClientAnswer(clientId: me, answer: RequestAnswerKnown.dismiss), 'Respondido', 'Dispensar a pergunta'),
      (
        const ClientAnswer(clientId: other, answer: RequestAnswerKnown.approveOnce),
        'Respondido em outro aparelho',
        'Aprovar',
      ),
      (
        const ClientAnswer(clientId: other, answer: RequestAnswerUnknown('snooze')),
        'Respondido em outro aparelho',
        null,
      ),
      (const EngineAnswer(answer: RequestAnswerKnown.deny), 'Respondido fora do FoldBots', 'Negar'),
      (const ResolutionExpired(), 'O prazo do pedido acabou', null),
      (const ResolutionWithdrawn(), 'O bot retirou o pedido', null),
      (const ResolutionTaskCancelled(), 'A tarefa foi cancelada', null),
      (const ResolutionUnknown({'by': 'merged'}), 'O pedido terminou de um jeito que esta versão não conhece', null),
    ]) {
      testWidgets('$head, ${answer ?? 'with no answer'} (${resolution.toJson()['by']})', (tester) async {
        final client = bento(requests: [push()]);
        await openTalk(tester, client);
        resolves(client, resolution);
        await tester.pumpAndSettle();
        expect(texts(tester, find.byType(EndedLetter)), containsAllInOrder([head, 'Posso rodar este comando?']));
        expect(ownBalloons(tester), [?answer]);
        expect(heard(tester).any((node) => node.flagsCollection.isLiveRegion), isTrue);
        // The answers the owner was looking at are gone with it.
        expect(find.byType(Letter), findsNothing);
        expect(find.text('Aprovar'), answer == 'Aprovar' ? findsOneWidget : findsNothing);
      });
    }

    testWidgets('leaves the line where the request ended while the conversation goes on, and takes the focus once', (
      tester,
    ) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      await focusOn(tester, 'Aprovar');
      await key(tester, LogicalKeyboardKey.enter);
      ends(client, RequestAnswerKnown.approveOnce);
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<EndedLetter>(), isNotNull);
      client.event(
        MessageCreated(
          message: aMessage('m2', channel: 'c1', bot: 'bento', text: 'Vou esperar então.'),
        ),
      );
      await tester.pumpAndSettle();
      double top(Finder finder) => tester.getTopLeft(finder).dy;
      final ended = top(find.byType(EndedLetter));
      expect(top(inLog('O que vamos fazer')), lessThan(ended));
      expect(top(inLog('Vou esperar')), greaterThan(ended));
    });

    testWidgets('is still there, at the place where the bot asked, for a page that opens later', (tester) async {
      final client = bento(
        messages: [
          aMessage('m1', channel: 'c1', bot: 'bento', text: 'Testes passaram'),
          aMessage('m2', channel: 'c1', bot: 'bento', text: 'Enviado.', sentAt: sampleTime(90)),
        ],
      );
      final was = summaryAs(push()).toJson()..['place'] = {'after': 'm1'};
      client.change(
        (state) => state.copyWith(
          endedPages: {
            talkId: EndedPage(
              requests: [
                EndedRequest(
                  request: RequestSummary.fromJson(was),
                  resolution: const ClientAnswer(clientId: me, answer: RequestAnswerKnown.approveOnce),
                ),
              ],
              hasOlder: false,
              isStale: false,
            ),
          },
        ),
      );
      await openTalk(tester, client);
      double top(Finder finder) => tester.getTopLeft(finder).dy;
      final ended = top(find.byType(EndedLetter));
      expect(top(inLog('Testes passaram')), lessThan(ended));
      expect(top(inLog('Enviado.')), greaterThan(ended));
      expect(ownBalloons(tester), ['Aprovar']);
      // It is history: it takes no focus and is not read out as news.
      expect(FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<EndedLetter>(), isNull);
      final line = heard(tester).firstWhere((node) => node.label.startsWith('Respondido. '));
      expect(line.flagsCollection.isLiveRegion, isFalse);
    });

    testWidgets('says only that it ended when the service does not say how', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      final gone = client.state.requests.single;
      client.change(
        (state) => state.copyWith(
          requests: [],
          ended: [WatchedEnd(request: gone, resolution: null, after: const MessageId('m1'))],
        ),
      );
      await tester.pumpAndSettle();
      expect(saysOnScreen(tester, 'O pedido terminou enquanto você estava sem conexão'), isTrue);
      expect(find.text('Aprovar'), findsNothing);
    });
  });
}
