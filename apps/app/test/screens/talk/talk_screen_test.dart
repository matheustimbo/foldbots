import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/home/talk_row.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/letter.dart';
import 'package:app/screens/talk/log.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/screens/talk/talk_header.dart';
import 'package:app/screens/talk/talk_log.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'talk_kit.dart';

// The conversation as a page: the four widths, the largest text, what an event builds again, the keys, and what a screen
// reader finds. `ui.test.tsx`, "the layout, by the width of the window" and "the connection, as the owner sees it".

Message fromBento(String id, String text, {MessageState state = MessageStateKnown.complete}) =>
    aMessage(id, channel: 'c1', bot: 'bento', text: text, state: state);

void main() {
  setUpAll(loadFonts);

  FakeClient full() => bento(
    others: [aBot('vega', name: 'Vega', job: 'Medições')],
    channels: [
      aChannel('team', name: 'Equipe', bots: ['bento', 'vega']),
    ],
    messages: [
      fromBento('m1', '**Pronto**: `resize.rs` mudou.\n\n- um\n- dois'),
      aMessage('m2', channel: 'c1', text: 'Obrigado. Pode enviar quando os testes passarem?'),
      fromBento('m3', 'Medi três vezes. A média ficou em', state: MessageStateKnown.failed),
    ],
    requests: [push(reason: 'O branch tem 1 commit com a fila em resize.rs.')],
  );

  group('the layout, by the width of the window', () {
    for (final (size, beside) in [(phone, false), (halves, true), (side, true), (three, true)]) {
      testWidgets('at ${size.width.round()}, ${beside ? 'beside the list' : 'alone, with a way back'}', (tester) async {
        await openTalk(tester, full(), size: size);
        expect(find.byType(TalkScreen), findsOneWidget);
        expect(hears(tester, t.conversation.back) == null, beside);
        expect(tester.getSize(find.byType(Composer)).width, lessThanOrEqualTo(730));
        expect(find.text('Aprovar').evaluate(), isNotEmpty);
        expect(tester.takeException(), isNull);
      });

      testWidgets('at ${size.width.round()}, with the text at 200%, nothing is cut', (tester) async {
        for (final request in [push(reason: 'O branch tem 1 commit.'), plural(), labels()]) {
          final client = full()..change((state) => state.copyWith(requests: [summaryAs(request)]));
          client.change(
            (state) => state.copyWith(
              details: {askId: RequestDetailRead(request: request, approvalToken: sampleTokenOf(askId))},
            ),
          );
          await tester.pumpWidget(const SizedBox());
          await openTalk(tester, client, size: size, textScale: 2);
          await write(tester, 'Um texto que ainda não foi enviado');
          expect(tester.takeException(), isNull);
          for (final place in [find.byType(TalkLogView), find.byType(Composer)]) {
            for (final text in find.descendant(of: place, matching: find.byType(RichText)).evaluate()) {
              final paragraph = text.renderObject! as RenderParagraph;
              final says = paragraph.text.toPlainText();
              // Over the field, the start of a question is enough to know it by: all of it is in the letter.
              if (says.startsWith('Resposta para')) continue;
              expect(paragraph.didExceedMaxLines, isFalse, reason: says);
            }
          }
        }
      });
    }

    testWidgets('keeps the open conversation, and what the owner is writing, while a device opens and closes', (
      tester,
    ) async {
      await openTalk(tester, bento(requests: [push()]));
      await write(tester, 'Pode');
      final field = tester.state(composerField);
      for (final size in [halves, three, phone]) {
        resize(tester, size);
        await tester.pumpAndSettle();
        expect(tester.state(composerField), same(field), reason: '$size');
        expect(inField(tester), 'Pode');
        expect(isInField(tester), isTrue);
      }
    });

    testWidgets('a short window gives its room to the request', (tester) async {
      await openTalk(tester, bento(requests: [push()]), size: const Size(844, 390));
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(TalkLogView)).height, greaterThan(200));
    });
  });

  group('the field', () {
    double tall(WidgetTester tester) => tester.getSize(find.byType(Composer)).height;

    testWidgets('grows with what is written, up to four lines, and stands on its foot', (tester) async {
      await openTalk(tester, bento());
      expect(
        tester.getRect(find.byType(Composer)),
        Rect.fromLTRB(13, phone.height - 63, phone.width - 13, phone.height - 13),
      );
      await write(tester, 'Uma linha\nduas');
      expect(tall(tester), 72);
      await write(tester, List.filled(12, 'linha').join('\n'));
      expect(tall(tester), 116);
      expect(tester.getRect(find.byType(Composer)).bottom, phone.height - 13);
      await send(tester);
      expect(tall(tester), 50);
    });

    testWidgets('takes the end of the conversation up with it', (tester) async {
      await openTalk(tester, full());
      double last() => tester.getRect(find.byType(LogView)).bottom - tester.getRect(find.text('Negar')).bottom;
      final was = last();
      await write(tester, 'Uma linha\nduas');
      expect(last() - was, 22);
    });

    testWidgets('Shift and Enter begin a line, and Enter sends them all', (tester) async {
      final client = bento();
      await openTalk(tester, client, size: side);
      await write(tester, 'Uma');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await key(tester, LogicalKeyboardKey.enter);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      expect(inField(tester), 'Uma\n');
      await types(tester, 'e outra');
      await key(tester, LogicalKeyboardKey.enter);
      expect(postedIn(client), ['Uma\ne outra']);
      expect(inField(tester), '');
    }, variant: TargetPlatformVariant.desktop());
  });

  group('the conversation goes on under what floats over it', () {
    final many = [for (var at = 0; at < 40; at++) fromBento('m$at', 'Mensagem $at')];

    testWidgets('from the top of the page to its foot', (tester) async {
      await openTalk(tester, bento(messages: many));
      expect(tester.getRect(find.byType(LogView)), Offset.zero & phone);
      expect(tester.getRect(inLog('Mensagem 39')).bottom, lessThan(tester.getRect(find.byType(Composer)).top));
    });

    testWidgets('and a button far from the end goes back to it', (tester) async {
      await openTalk(tester, bento(messages: many));
      expect(hears(tester, t.conversation.toEnd), isNull);
      await tester.drag(find.byType(LogView), const Offset(0, 400));
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel(t.conversation.toEnd));
      await tester.pumpAndSettle();
      expect(inLog('Mensagem 39').hitTestable(), findsOneWidget);
      expect(hears(tester, t.conversation.toEnd), isNull);
    });

    testWidgets('and the keyboard goes through the header, the log and the field, in that order', (tester) async {
      await openTalk(tester, bento());
      final went = <String?>[];
      for (var i = 0; i < 5; i++) {
        await key(tester, LogicalKeyboardKey.tab);
        went.add(FocusManager.instance.primaryFocus?.debugLabel);
      }
      expect(
        went,
        containsAllInOrder([
          'the actions of a conversation',
          'the log of a conversation',
          'the field of a conversation',
        ]),
      );
    });
  });

  testWidgets('keeps a text not sent yet for the owner to come back to', (tester) async {
    final client = full();
    await openTalk(tester, client, size: side);
    await write(tester, 'Espere o');
    await goTo(tester, 'team');
    expect(inField(tester), '');
    await goTo(tester, 'c1');
    expect(inField(tester), 'Espere o');
  });

  group('the keys', () {
    testWidgets('opening a conversation moves the focus to its title', (tester) async {
      await openTalk(tester, bento());
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the title of a conversation');
    });

    testWidgets('goes back with Escape: first to the open row, and then the conversation closes', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client, size: side);
      await tester.tap(composerField);
      await tester.pumpAndSettle();
      await key(tester, LogicalKeyboardKey.escape);
      final row = FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<TalkRow>();
      expect(row?.id.channelId, talkId);
      expect(find.byType(TalkScreen), findsOneWidget);
      await key(tester, LogicalKeyboardKey.escape);
      expect(find.byType(TalkScreen), findsNothing);
      expect(answersIn(client), isEmpty);
    });

    testWidgets('on a phone Escape and the back of the device go to the list, and keep the text', (tester) async {
      await openTalk(tester, bento());
      for (final back in [() => key(tester, LogicalKeyboardKey.escape), () async => tester.binding.handlePopRoute()]) {
        await write(tester, 'Meio escrito');
        await back();
        await tester.pumpAndSettle();
        expect(find.byType(TalkScreen), findsNothing);
        await goTo(tester, 'c1');
        expect(inField(tester), 'Meio escrito');
      }
    });

    testWidgets('beside the list, what is typed with the conversation in focus goes to its field', (tester) async {
      final client = bento();
      await openTalk(tester, client, size: side);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyA, character: 'a');
      await tester.pumpAndSettle();
      expect(inField(tester), 'a');
      expect(isInField(tester), isTrue);
    });

    testWidgets('and goes there where the caret was left', (tester) async {
      await openTalk(tester, bento(), size: side);
      await write(tester, 'abcd');
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(text: 'abcd', selection: TextSelection(baseOffset: 1, extentOffset: 3)),
      );
      await tester.pump();
      focusIn(tester, find.descendant(of: find.byType(TalkHeader), matching: find.byType(Press)).first);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.keyX, character: 'x');
      await tester.pumpAndSettle();
      expect(isInField(tester), isTrue);
      expect([inField(tester), selectedInField(tester)], ['axd', const TextSelection.collapsed(offset: 2)]);
      await types(tester, 'y');
      expect(inField(tester), 'axyd');
    }, variant: TargetPlatformVariant.desktop());

    testWidgets('Enter on a computer sends, and the owner goes on writing', (tester) async {
      final client = bento();
      await openTalk(tester, client, size: side);
      await writeAndSend(tester, 'Pode');
      expect(postedIn(client), ['Pode']);
      expect(isInField(tester), isTrue);
      expect(inField(tester), '');
    });
  });

  group('what an event builds again', () {
    testWidgets('one that this screen does not show: nothing of it', (tester) async {
      final client = full();
      await openTalk(tester, client, size: three);
      final inTeam = aMessage('t1', channel: 'team', bot: 'vega', text: 'Medi.');
      for (final event in <Event>[
        MessageCreated(message: inTeam),
        const UnreadChanged(channelId: ChannelId('team'), unread: 1, readUpTo: null),
        const BotActivityChanged(botId: BotId('vega'), activity: BotActivityKnown.working),
      ]) {
        final rebuilt = await rebuiltBy(tester, () => client.event(event));
        final screen = find.byType(TalkScreen).evaluate().toSet();
        final here = [
          for (final element in rebuilt)
            if (!outside([element], find.byType(TalkScreen)).contains(element) || screen.contains(element))
              element.widget,
        ];
        expect(here, isEmpty, reason: '$event');
      }
    });

    testWidgets('a word of an answer that streams: that message, and no other', (tester) async {
      final client = bento(
        messages: [
          for (var at = 0; at < 8; at++) fromBento('m$at', 'Mensagem $at'),
          fromBento('s', 'Vou', state: MessageStateKnown.writing),
        ],
      );
      await openTalk(tester, client);
      final other = <Element>{};
      final rebuilt = await rebuiltBy(
        tester,
        () => client.event(
          const MessageAppended(messageId: MessageId('s'), channelId: talkId, offset: 3, text: ' medir'),
        ),
      );
      expect(inLog('Vou medir'), findsOneWidget);
      for (final element in rebuilt) {
        element.visitAncestorElements((above) {
          final widget = above.widget;
          if (widget is MessageView && widget.message.messageId.value != 's') other.add(element);
          return widget is! MessageView;
        });
      }
      expect(other, isEmpty);
      expect(rebuilt.where((element) => element.widget is MessageView), hasLength(1));
      expect(
        outside(rebuilt, find.byType(TalkLogView)).where((e) => e.findAncestorWidgetOfExactType<TalkScreen>() != null),
        isEmpty,
      );
    });

    testWidgets('a letter of the owner in the field: nothing of the log', (tester) async {
      await openTalk(tester, bento(requests: [push()]));
      await write(tester, 'P');
      final rebuilt = await rebuiltBy(tester, () => tester.testTextInput.enterText('Po'));
      expect(inField(tester), 'Po');
      final log = find.byType(TalkLogView);
      expect(rebuilt.length - outside(rebuilt, log).length, 0);
    });
  });

  group('the connection, as the owner sees it', () {
    testWidgets('keeps the conversation on screen while it reconnects, and says so under the name', (tester) async {
      final client = bento(requests: [push()]);
      await openTalk(tester, client);
      final log = tester.getRect(find.byType(TalkLogView));
      client.change((state) => state.copyWith(status: ConnectionStatus.offline));
      await tester.pumpAndSettle();
      expect(texts(tester, find.byType(TalkHeader)), contains(t.app.reconnecting));
      expect(tester.getRect(find.byType(TalkLogView)), log);
      expect(inLog('O que vamos fazer'), findsOneWidget);
      client.change((state) => state.copyWith(status: ConnectionStatus.live));
      await tester.pumpAndSettle();
      expect(find.text(t.app.reconnecting), findsNothing);
    });

    testWidgets('beside the list, the list says it', (tester) async {
      final client = bento();
      await openTalk(tester, client, size: side);
      client.change((state) => state.copyWith(status: ConnectionStatus.offline));
      await tester.pumpAndSettle();
      expect(texts(tester, find.byType(TalkHeader)), isNot(contains(t.app.reconnecting)));
      expect(find.text(t.app.reconnecting), findsOneWidget);
    });
  });

  testWidgets('a screen reader finds the title, who speaks, the letter and the field, each by its name', (
    tester,
  ) async {
    await openTalk(tester, full(), size: const Size(390, 1200));
    expect(hears(tester, 'Mensagens com Bento'), isNotNull);
    final title = heard(tester).firstWhere((node) => node.flagsCollection.isHeader);
    expect(title.label, 'Bento');
    expect(hears(tester, 'Pedido de Bento. Posso rodar este comando?'), isNotNull);
    expect(hears(tester, 'Respostas'), isNotNull);
    expect(hears(tester, 'Mensagem para Bento')?.flagsCollection.isTextField, isTrue);
    for (final name in [t.conversation.back, 'Sobre Bento', t.places.actions, 'Aprovar', t.conversation.send]) {
      final node = heard(tester).firstWhere((node) => node.label == name);
      expect(isButton(node), isTrue, reason: name);
    }
    expect(find.descendant(of: find.byType(Letter), matching: find.text('Aprovar')), findsOneWidget);
  });

  testWidgets('the actions lead to the page that edits the bot, and coming back lands on them', (tester) async {
    await openTalk(tester, bento());
    final router = RouterScope.of(tester.element(find.byType(TalkScreen)));
    await tester.tap(find.bySemanticsLabel(t.places.actions));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Editar Bento'));
    await tester.pumpAndSettle();
    expect(router.value, isA<EditBotRoute>().having((route) => route.back, 'back', talkId));
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'the actions of a conversation');
  });

  testWidgets('what the bot does, or since when it waits, is heard with its name', (tester) async {
    final client = bento(activity: BotActivityKnown.working);
    await openTalk(tester, client);
    expect(hears(tester, 'Trabalhando'), isNotNull);
    client.event(BotRequestOpened(request: summaryAs(push())));
    await tester.pumpAndSettle();
    expect(hears(tester, 'Espera sua resposta'), isNotNull);
    await goTo(tester, null);
  });
}
