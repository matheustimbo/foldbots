import 'package:app/screens/talk/boxes.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/draft.dart';
import 'package:app/screens/talk/letter.dart';
import 'package:app/screens/talk/request_detail.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'owner_picture_test.dart' show button, gives, tap;
import 'talk_kit.dart';

// `ui.test.tsx`, "a request" and "a request that asks one thing".

void main() {
  setUpAll(loadFonts);

  const all = ['Aprovar', 'Aprovar nesta sessão', 'Negar', 'Negar com um recado', 'Cancelar a tarefa'];
  List<String> offered(WidgetTester tester) => [
    for (final says in [...all, 'Enviar resposta', 'Dispensar a pergunta'])
      if (find.text(says).evaluate().isNotEmpty) says,
  ];

  group('a request', () {
    testWidgets("heads each kind in the owner's language, whatever the service's own heading says", (tester) async {
      for (final (kind, heading) in [
        (RequestKindKnown.runCommand, 'Posso rodar este comando?'),
        (RequestKindKnown.readFiles, 'Posso ler estes arquivos?'),
        (RequestKindKnown.changeFiles, 'Posso mudar estes arquivos?'),
        (RequestKindKnown.appPermission, 'Posso usar este app?'),
        (RequestKindKnown.appAccess, 'Posso acessar este app?'),
        // A service that says no kind says it only in its own language, which the owner may not read.
        (null, 'Preciso de uma decisão sua'),
        (const RequestKindUnknown('dance'), 'Preciso de uma decisão sua'),
      ]) {
        await tester.pumpWidget(const SizedBox());
        await openTalk(tester, bento(requests: [push()])..kindIs(kind));
        expect(hears(tester, heading)?.flagsCollection.isHeader, isTrue, reason: heading);
        expect(saysOnScreen(tester, 'May I'), isFalse);
      }
    });

    testWidgets("shows the heading, and the bot's line as the bot's words", (tester) async {
      await openTalk(tester, bento(requests: [push()]));
      expect(
        texts(tester, find.byType(Letter)),
        containsAllInOrder([
          'Pedido de Bento',
          'Posso rodar este comando?',
          'Bento diz Posso enviar a correção de HEIC?',
        ]),
      );
    });

    testWidgets("is approved with that read's token, and shrinks to a line with the answer as the owner's", (
      tester,
    ) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      await press(tester, 'Aprovar');
      final sent = client.commandsOf<AnswerBotRequest>().single.reply.toJson();
      expect(sent, {'answer': 'approveOnce', 'approvalToken': sampleTokenOf(askId).value});
      expect(saysOnScreen(tester, t.request.sending), isTrue);
      expect(ownBalloons(tester), ['Aprovar']);
      ends(client, RequestAnswerKnown.approveOnce);
      await tester.pumpAndSettle();
      expect(find.byType(Letter), findsNothing);
      expect(
        texts(tester, find.byType(EndedLetter)),
        containsAllInOrder(['Respondido', 'Posso rodar este comando?', 'Aprovar']),
      );
      expect(ownBalloons(tester), ['Aprovar']);
    });

    testWidgets('puts the whole request before the answers, in a region the keyboard reaches', (tester) async {
      await openTalk(tester, bento(requests: [push()]));
      final order = [for (final node in heard(tester)) plain(node.label)];
      final region = order.indexOf('O que Bento pede, inteiro');
      expect(region, isNonNegative);
      final said = order.indexOf('git push origin fix/heic-arm64');
      expect(said, greaterThan(region));
      for (final answer in all) {
        expect(order.indexWhere((label) => label.startsWith(answer)), greaterThan(said), reason: answer);
      }
      expect(offered(tester), all);
      final detail = Focus.of(tester.element(find.byType(RequestDetailView)));
      expect(detail.canRequestFocus && !detail.skipTraversal, isTrue);
    });

    testWidgets('a letter that is on screen stays there when a keyboard comes and goes', (tester) async {
      await openTalk(tester, bento(requests: [push()]));
      await tester.pump(const Duration(seconds: 1));
      final field = tester.getRect(find.byType(Composer));
      // A phone says each step of it.
      Future<void> keyboard(List<double> steps) async {
        for (final tall in steps) {
          tester.view.viewInsets = FakeViewPadding(bottom: tall);
          await tester.pump(const Duration(milliseconds: 16));
        }
        await tester.pumpAndSettle();
      }

      final foot = tester.getRect(find.byType(Letter)).bottom;
      await keyboard([60, 180, 300]);
      expect(tester.getRect(find.byType(Composer)).bottom, field.bottom - 300);
      expect(tester.getRect(find.byType(Letter)).bottom, foot - 300);
      await keyboard([200, 80, 0]);
      expect(tester.getRect(find.byType(Letter)).bottom, foot);
    });

    testWidgets('gives every answer of an approval the same weight, also when the service recommends one', (
      tester,
    ) async {
      final client = bento(
        requests: [push(recommended: const Recommendation(question: 0, option: 'Aprovar'))],
      );
      await openTalk(tester, client);
      final colors = {
        for (final says in all)
          tester.widget<Text>(find.text(says)).style?.color ??
              DefaultTextStyle.of(tester.element(find.text(says))).style.color,
      };
      expect(colors, hasLength(1));
      expect(saysOnScreen(tester, t.request.recommended), isFalse);
    });

    testWidgets('offers no answer before the whole request arrived', (tester) async {
      final client = bento(requests: [push()])..change((state) => state.copyWith(details: {}));
      await openTalk(tester, client);
      expect(saysOnScreen(tester, t.request.loading), isTrue);
      expect(offered(tester), isEmpty);
      client.reject(client.idOf<ReadRequest>(), CommandRejectionKnown.invalid);
      await steady(tester);
      expect(saysOnScreen(tester, 'O pedido inteiro não veio. O serviço não aceitou o conteúdo.'), isTrue);
      expect(offered(tester), isEmpty);
      await press(tester, 'Tentar de novo');
      expect(client.commandsOf<ReadRequest>(), hasLength(2));
      await reads(tester, client, push());
      expect(offered(tester), all);
    });

    testWidgets('offers an approval only after all of it was on screen, and a refusal at once', (tester) async {
      final client = bento(requests: [push(command: List.generate(80, (at) => 'linha $at').join('; '))]);
      await openTalk(tester, client);
      expect(saysOnScreen(tester, t.request.readToEnd), isTrue);
      expect(isOffered(tester, 'Aprovar'), isFalse);

      await press(tester, 'Aprovar');
      expect(answersIn(client), isEmpty);
      // What shows it, and not the detail itself, whose middle may be out of sight.
      final region = find.ancestor(of: find.byType(RequestDetailView), matching: find.byType(KeyScroll)).first;
      for (var i = 0; i < 30; i++) {
        await tester.drag(region, const Offset(0, -120), warnIfMissed: false);
        await tester.pumpAndSettle();
      }
      expect(saysOnScreen(tester, t.request.readToEnd), isFalse);
      await steady(tester);
      await press(tester, 'Aprovar');
      expect(answersIn(client).single, {'answer': 'approveOnce'});
    });

    testWidgets('says why it cannot be approved while disconnected, and takes a refusal', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      await drops(tester, client);
      await steady(tester);
      expect(saysOnScreen(tester, t.request.offline), isTrue);
      expect(isOffered(tester, 'Aprovar'), isFalse);
      await pressTwice(tester, 'Negar');
      expect(saysOnScreen(tester, t.request.sending), isTrue);
      expect(answersIn(client).single, {'answer': 'deny'});
    });

    testWidgets('does not approve the next request with the second click of a double click', (tester) async {
      final client = bento(
        requests: [
          push(command: 'ls'),
          push(id: 'second', command: 'pwd'),
        ],
      );
      await openTalk(tester, client, size: const Size(1000, 1400));
      expect(find.text('Aprovar').hitTestable(), findsNWidgets(2));
      await press(tester, 'Aprovar');
      ends(client, RequestAnswerKnown.approveOnce);
      await tester.pumpAndSettle();
      await press(tester, 'Aprovar');
      expect(answeredIn(client), ['ask']);
      await steady(tester, client);
      await press(tester, 'Aprovar', at: 0);
    });

    for (final says in ['Negar', 'Cancelar a tarefa']) {
      testWidgets('does not give the next request one more click on $says', (tester) async {
        final client = bento(
          requests: [
            push(command: 'ls'),
            push(id: 'second', command: 'pwd'),
          ],
        );
        await openTalk(tester, client, size: const Size(1000, 1400));
        await pressTwice(tester, says, at: 1);
        expect(answeredIn(client), ['second']);
        ends(client, RequestAnswerKnown.deny, id: 'second');
        await tester.pumpAndSettle();
        await press(tester, says);
        await steady(tester, client);
        expect(answersIn(client), hasLength(1));
      });
    }

    testWidgets('shows every part of each kind, facts apart from what the bot says', (tester) async {
      Future<List<String>> shown(RequestDetail detail, [String? reason]) async {
        await tester.pumpWidget(const SizedBox());
        await openTalk(
          tester,
          bento(
            requests: [push(detail: detail, reason: reason)],
          ),
        );
        return texts(tester, find.byType(RequestDetailView));
      }

      expect(
        await shown(
          const RunCommand(
            command: CommandLine('git push'),
            directory: ClaimedPath('~/lume'),
            destination: [ClaimedName('torre'), ClaimedName('origin')],
          ),
          'O branch tem 1 commit.',
        ),
        [
          'Comando que vai rodar', 'git push', //
          'Bento diz', 'Pasta', '~/lume', 'Destino', 'torre', '·', 'origin', 'Motivo', 'O branch tem 1 commit.',
        ],
      );
      expect(
        await shown(const ChangeFiles(files: [FileChange(path: FilePath('CHANGELOG.md'), added: 1, removed: 0)])),
        ['1 arquivo que vai mudar', 'CHANGELOG.md', '+1 −0'],
      );
      expect(hears(tester, RegExp('1 linha a mais, 0 linhas a menos')), isNotNull);
      expect(await shown(const ReadFiles(paths: [FilePath('a.json'), FilePath('b.json')])), [
        '2 arquivos que vão ser lidos', 'a.json', 'b.json', //
      ]);
      expect(await shown(const AppPermission(app: ClaimedName('Grafana'), action: ClaimedAction('Ler o estado'))), [
        'Bento diz', 'App', 'Grafana', 'O que quer fazer', 'Ler o estado', //
      ]);
      expect(await shown(const AppAccess(app: null, action: ClaimedAction('Ler os alertas'))), [
        'Bento diz', 'App', 'Não disse qual', 'O que quer acessar', 'Ler os alertas', //
      ]);
    });

    testWidgets('offers only the refusals of a kind it does not know, and says why', (tester) async {
      final client = bento(
        requests: [
          push(detail: const RequestDetailUnknown({'kind': 'dance'})),
        ],
      );
      await openTalk(tester, client);
      expect(saysOnScreen(tester, t.request.unknownKind), isTrue);
      expect(offered(tester), ['Negar', 'Negar com um recado', 'Cancelar a tarefa']);
      await pressTwice(tester, 'Negar');
      expect(answersIn(client).single, {'answer': 'deny'});
    });

    testWidgets('offers no answer this build cannot name', (tester) async {
      final odd = push(
        approvals: const [ApprovalUnknown('approveForever'), ApprovalKnown.approveOnce],
        refusals: const [RefusalUnknown('denyForever'), RefusalKnown.deny],
      );
      await openTalk(tester, bento(requests: [odd]));
      expect(offered(tester), ['Aprovar', 'Negar']);
      expect(saysOnScreen(tester, 'Forever'), isFalse);
    });

    testWidgets('refuses with a note the owner writes, and goes back to the answers without one', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      final note = find.descendant(of: find.byType(Letter), matching: find.byType(EditableText));
      await press(tester, 'Negar com um recado');
      expect(tester.widget<EditableText>(note).focusNode.hasFocus, isTrue);
      await steady(tester);
      expect(isOffered(tester, t.request.sendNote), isFalse);
      await write(tester, ' \u0085', into: note); // blank for the contract, and not for `trim`
      await steady(tester);
      await press(tester, t.request.sendNote);
      expect(visible(tester, '${t.request.sendNote}?'), isFalse);
      await write(tester, 'Espere', into: note);
      await steady(tester);
      await press(tester, 'Voltar às respostas');
      expect(Focus.of(tester.element(find.text('Negar com um recado'))).hasFocus, isTrue);
      await steady(tester);
      await press(tester, 'Negar com um recado');
      // Going back is one tap, so it throws nothing away.
      expect(tester.widget<EditableText>(note).controller.text, 'Espere');
      await write(tester, 'Espere o CI', into: note);
      await steady(tester);
      await pressTwice(tester, t.request.sendNote);
      expect(answersIn(client).single, {'answer': 'denyWithNote', 'note': 'Espere o CI'});
      expect(ownBalloons(tester), ['Negar\nEspere o CI']);
    });

    testWidgets("asks the bot's questions as fields, and sends one reply for each", (tester) async {
      final client = bento(requests: [labels()]);
      await openTalk(tester, client, size: const Size(1000, 1400));
      expect(hears(tester, 'Bento diz'), isNotNull);
      await press(tester, 'Enviar resposta');
      // The first must be answered: it says so and takes the focus. The second may stay empty.
      expect(find.text(t.request.mustAnswer), findsOneWidget);
      expect(answersIn(client), isEmpty);
      expect(Focus.of(tester.element(find.text('bug'))).hasFocus, isTrue);
      await steady(tester);
      await press(tester, 'android');
      await steady(tester); // the line that said what is missing is gone, and the letter moved
      await press(tester, 'bug');
      await write(
        tester,
        'heic',
        into: find.descendant(of: find.byType(Letter), matching: find.byType(EditableText)),
      );
      expect(find.text(t.request.mustAnswer), findsNothing);
      await steady(tester);
      await press(tester, 'Sim');
      await steady(tester);
      await press(tester, 'Não');
      expect(isChecked(tester, 'Não'), isTrue);
      expect(isChecked(tester, 'Sim'), isFalse);
      await steady(tester);
      await press(tester, 'Enviar resposta');
      expect(answersIn(client).single, {
        'answer': 'reply',
        'replies': [
          {
            'chosen': ['bug', 'android'],
            'ownWords': 'heic',
          },
          {
            'chosen': ['Não'],
          },
        ],
      });
      expect(ownBalloons(tester), ['bug, android, heic\nNão']);
    });

    testWidgets("takes no blank for the owner's words, a next line included", (tester) async {
      final client = bento(requests: [labels()]);
      await openTalk(tester, client, size: const Size(1000, 1400));
      await write(
        tester,
        ' \u0085',
        into: find.descendant(of: find.byType(Letter), matching: find.byType(EditableText)),
      );
      await steady(tester);
      await press(tester, 'Enviar resposta');
      expect(find.text(t.request.mustAnswer), findsOneWidget);
      await steady(tester);
      await press(tester, 'bug');
      await steady(tester);
      await press(tester, 'Enviar resposta');
      expect(answersIn(client).single, {
        'answer': 'reply',
        'replies': [
          {
            'chosen': ['bug'],
          },
          {'chosen': <String>[]},
        ],
      });
    });

    testWidgets('marks the option the bot recommends, and chooses none for the owner', (tester) async {
      for (final (recommended, marks) in [
        (const Recommendation(question: 1, option: 'Sim'), 1),
        // An option that is not there, or is in another question, is no mark at all.
        (const Recommendation(question: 0, option: 'Sim'), 0),
        (const Recommendation(question: 1, option: 'sim'), 0),
        (const Recommendation(question: 7, option: 'Sim'), 0),
      ]) {
        await tester.pumpWidget(const SizedBox());
        await openTalk(
          tester,
          bento(requests: [labels(recommended: recommended)]),
          size: side,
        );
        expect(find.text(t.request.recommended), findsNWidgets(marks));
        expect(isChecked(tester, 'Sim'), isFalse);
      }
      await tester.pumpWidget(const SizedBox());
      await openTalk(
        tester,
        bento(
          requests: [labels(recommended: const Recommendation(question: 1, option: 'Sim'))],
        ),
        size: side,
      );
      expect(hears(tester, 'Sim, ${t.request.recommended}'), isNotNull);
    });

    testWidgets('writes out what could hide or reorder a command', (tester) async {
      final evil = push(
        command: 'ls\n\u202Erm -rf ~\u200B <img src=x>',
        summary: '<b>Aprovado</b>\u2066',
        reason: '👩\u200D💻 e 👩\u{E0041}',
      );
      await openTalk(tester, bento(requests: [evil]));
      expect(find.text(r'ls\u{A}\u{202E}rm -rf ~\u{200B} <img src=x>'), findsOneWidget);
      expect(find.text('👩\u200D💻 e 👩\\u{E0041}'), findsOneWidget);
      expect(saysOnScreen(tester, r'<b>Aprovado</b>\u{2066}'), isTrue);
    });

    testWidgets('writes out what could hide or reorder a question', (tester) async {
      await openTalk(
        tester,
        bento(
          requests: [
            wonders([
              question('Apago\u202E tudo?', options: ['Sim', 'Não']),
            ]),
          ],
        ),
      );
      expect(saysOnScreen(tester, r'Apago\u{202E} tudo?'), isTrue);
      expect(find.textContaining('\u202E', findRichText: true), findsNothing);
    });

    testWidgets('answers from the keyboard', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client, size: side);
      await focusOn(tester, 'Negar');
      await key(tester, LogicalKeyboardKey.enter);
      expect(visible(tester, 'Negar?'), isTrue);
      expect(answersIn(client), isEmpty);
      await steady(tester);
      await key(tester, LogicalKeyboardKey.enter);
      expect(answersIn(client).single, {'answer': 'deny'});
      // The buttons are gone: the focus lands on what says how it went.
      expect(FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<Letter>(), isNotNull);
    });

    testWidgets('in a channel says which bot asks, by what it does', (tester) async {
      final client = bento(
        others: [aBot('vega', name: 'Vega', job: 'Medições')],
        channels: [
          aChannel('release', name: 'Versão', bots: ['bento', 'vega']),
        ],
        requests: [push(channel: 'release', bot: 'vega')],
      );
      await openTalk(tester, client, at: '#/c/release');
      expect(texts(tester, find.byType(Letter)).first, 'Pedido de Medições Vega');
      expect(hears(tester, 'Pedido de Medições, Vega. Posso rodar este comando?'), isNotNull);
    });
  });

  group('a request that asks one thing', () {
    testWidgets("is the letter's question, and an answer goes at once", (tester) async {
      final client = bento(requests: [plural()]);
      await openTalk(tester, client);
      expect(hears(tester, shortOrLong)?.flagsCollection.isHeader, isTrue);
      await press(tester, 'Completa');
      expect(answeredIn(client), ['ask']);
      expect(answersIn(client).single, {
        'answer': 'reply',
        'replies': [
          {
            'chosen': ['Completa'],
          },
        ],
      });
      expect(ownBalloons(tester), ['Completa']);
    });

    testWidgets('marks only the answer the bot recommends, to a screen reader too', (tester) async {
      await openTalk(tester, bento(requests: [plural()]));
      expect(hears(tester, 'Curta, Recomendada pelo bot'), isNotNull);
      expect(hears(tester, 'Completa')?.label, isNot(contains('Recomendada')));
      Color? of(String says) => DefaultTextStyle.of(tester.element(find.text(says))).style.color;
      expect(of('Curta'), isNot(of('Completa')));
    });

    testWidgets("takes the owner's own words from the conversation's field, which then writes messages again", (
      tester,
    ) async {
      final client = bento(requests: [plural()]);
      await openTalk(tester, client);
      expect(hears(tester, 'Responder com suas palavras: $shortOrLong'), isNotNull);
      await writeAndSend(tester, 'A curta no celular');
      expect(answersIn(client).single, {
        'answer': 'reply',
        'replies': [
          {'chosen': <String>[], 'ownWords': 'A curta no celular'},
        ],
      });
      expect(postedIn(client), isEmpty);
      expect(hears(tester, 'Mensagem para Bento'), isNotNull);
      expect(inField(tester), '');
      expect(isInField(tester), isTrue);
      await writeAndSend(tester, 'Obrigado');
      expect(postedIn(client), ['Obrigado']);
    });

    testWidgets('takes no empty field for an answer while a picture waits for a message', (tester) async {
      final client = bento(requests: [plural()]);
      await gives(tester, 1);
      await openTalk(tester, client);
      final draft = tester.state<ComposerState>(find.byType(Composer)).widget.talk.draft;
      final asked = draft.to;
      expect(asked, isA<AnswerTo>());
      draft.point(const ToTalk());
      await tester.pumpAndSettle();
      await tap(tester, 'Adicionar imagem');
      expect(button('Remover imagem 1'), findsOneWidget);
      draft.point(asked);
      await tester.pumpAndSettle();
      await tester.tap(find.descendant(of: find.byType(Composer), matching: find.byType(EditableText)));
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(answersIn(client), isEmpty);
      expect(postedIn(client), isEmpty);
    });

    testWidgets("keeps the owner's words, and says why, when they cannot go yet", (tester) async {
      final client = bento(requests: [plural(options: const [])]);
      await openTalk(tester, client);
      await writeAndSend(tester, 'a' * 4001);
      expect(saysOnScreen(tester, t.conversation.tooLongAnswer('4.000')), isTrue);
      await drops(tester, client);
      await tester.pumpAndSettle();
      await writeAndSend(tester, 'Três');
      expect(
        find.descendant(of: find.byType(ComposerNote), matching: find.text(t.request.offlineReply)),
        findsOneWidget,
      );
      expect(inField(tester), 'Três');
      expect(answersIn(client), isEmpty);
    });

    testWidgets('can go without an answer when it may stay without one', (tester) async {
      final client = bento(requests: [plural(needed: false)]);
      await openTalk(tester, client);
      await press(tester, 'Enviar resposta');
      expect(answersIn(client).single, {
        'answer': 'reply',
        'replies': [
          {'chosen': <String>[]},
        ],
      });
    });

    testWidgets("writes out in the owner's balloon what an option hides", (tester) async {
      final client = bento(
        requests: [
          plural(options: ['Não\u202Emis']),
        ],
      );
      await openTalk(tester, client);
      await press(tester, r'Não\u{202E}mis');
      expect(ownBalloons(tester), [r'Não\u{202E}mis']);
    });

    testWidgets('can be left, or have its task stopped, like any other question', (tester) async {
      for (final (says, answer) in [('Dispensar a pergunta', 'dismiss'), ('Cancelar a tarefa', 'cancelTask')]) {
        final client = bento(requests: [plural()]);
        await tester.pumpWidget(const SizedBox());
        await openTalk(tester, client);
        await pressTwice(tester, says);
        expect(answersIn(client).single, {'answer': answer});
        expect(ownBalloons(tester), [says]);
      }
    });
  });
}
