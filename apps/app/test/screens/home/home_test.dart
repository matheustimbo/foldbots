import 'package:app/routes/route.dart';
import 'package:app/screens/home/favorites.dart';
import 'package:app/screens/home/home_list.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/home/talk_row.dart';
import 'package:app/screens/new_bot/first_bot.dart';
import 'package:app/shell/empty_side.dart';
import 'package:app/ui/still.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../../app_kit.dart';
import '../../demo/scenes.dart';

/// The list, on made-up spaces.
void main() {
  setUpAll(loadFonts);

  /// The names on the rows, from top to bottom, by the id of their conversation.
  List<String> rows(WidgetTester tester) {
    final found = [
      for (final element in find.byType(TalkRow).evaluate())
        ((element.widget as TalkRow).id.channelId.value, tester.getTopLeft(find.byWidget(element.widget)).dy),
    ]..sort((a, b) => a.$2.compareTo(b.$2));
    return [for (final (id, _) in found) id.replaceFirst('talk-', '')];
  }

  Finder row(String name) =>
      find.byWidgetPredicate((widget) => widget is TalkRow && widget.id.channelId == talkWith(name));
  Finder inRow(String name, String text) => find.descendant(of: row(name), matching: find.text(text));
  String? focused() => FocusManager.instance.primaryFocus?.context
      ?.findAncestorWidgetOfExactType<TalkRow>()
      ?.id
      .channelId
      .value
      .replaceFirst('talk-', '');
  Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyEvent(key);
    await tester.pumpAndSettle();
  }

  double topOf(WidgetTester tester, Finder finder) => tester.getTopLeft(finder).dy;
  ScrollPosition scroll(WidgetTester tester) => tester.state<ScrollableState>(find.byType(Scrollable).first).position;

  testWidgets('opens the conversation of a row pressed by a finger that takes its time', (tester) async {
    for (final name in ['Bento', 'Pipa', 'Tuca', 'Caju']) {
      await showApp(tester, client: FakeClient(ordinary()));
      final finger = await tester.startGesture(tester.getCenter(row(name)));
      for (var i = 0; i < 20; i++) {
        await tester.pump(const Duration(milliseconds: 16));
      }
      await finger.up();
      await tester.pumpAndSettle();
      expect(tester.router.value, TalkRoute(talkWith(name)), reason: name);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('says who needs the owner first, who works, and then the conversations', (tester) async {
    await showApp(tester, client: FakeClient(ordinary()));
    expect(rows(tester), ['Bento', 'Pipa', 'Coral', 'Nino', 'Tuca', 'Lila', 'Caju', 'casa']);
    expect(inRow('Bento', 'Posso enviar os 48 convites agora?'), findsOneWidget);
    expect(find.descendant(of: row('Bento'), matching: find.bySemanticsLabel(RegExp(t.home.question))), findsOneWidget);
    expect(inRow('Pipa', t.home.stopped), findsOneWidget);
    expect(inRow('Nino', t.activity(BotActivityKnown.rateLimited)), findsOneWidget);
    expect(inRow('Tuca', t.home.finished), findsOneWidget);
    expect(
      find.descendant(of: row('Tuca'), matching: find.bySemanticsLabel(RegExp(t.home.unreadLabel(2)))),
      findsOneWidget,
    );
    expect(inRow('Tuca', 'Lista pronta: 12 itens, em compras.md'), findsOneWidget);
    expect(inRow('Lila', t.activity(BotActivityKnown.paused)), findsOneWidget);
  });

  testWidgets('closes and opens a group, and says what is in one that is closed', (tester) async {
    await showApp(tester, client: FakeClient(ordinary()));
    await tester.tap(find.text(t.home.working).first);
    await tester.pumpAndSettle();
    expect(rows(tester), ['Bento', 'Pipa', 'Tuca', 'Lila', 'Caju', 'casa']);
    expect(find.text('\u2068Fotos\u2069 e \u2068Nino\u2069'), findsOneWidget);
    await tester.tap(find.text(t.home.talks));
    await tester.pumpAndSettle();
    expect(rows(tester), ['Bento', 'Pipa']);
    expect(find.text('${t.home.finishedCount(1)}, ${t.home.newCount(3)}'), findsOneWidget);
    await tester.tap(find.text(t.home.working).first);
    await tester.pumpAndSettle();
    expect(rows(tester), ['Bento', 'Pipa', 'Coral', 'Nino']);
  });

  testWidgets('a closed group still shows the conversation that is open beside it', (tester) async {
    final client = FakeClient(ordinary());
    final history = await showApp(tester, client: client, size: side, at: TalkRoute(talkWith('Coral')).hash);
    await tester.tap(find.text(t.home.working).first);
    await tester.pumpAndSettle();
    expect(rows(tester), contains('Coral'));
    expect(rows(tester), isNot(contains('Nino')));
    await tester.tap(row('Caju'));
    await tester.pumpAndSettle();
    expect(history.hash, TalkRoute(talkWith('Caju')).hash);
    expect(rows(tester), isNot(contains('Coral')));
  });

  group('the bots that the owner pinned', () {
    ClientState pinned() => space([
      bot('Bento', job: 'Convites', activity: BotActivityKnown.awaitingApproval, pinned: true),
      bot('Pipa', job: 'Site'),
      bot('Coral', pinned: true),
    ]);
    Finder shortcut(String name) => find.descendant(of: find.byType(Favorites), matching: find.bySemanticsLabel(name));

    testWidgets('stand over the list, and in their groups too', (tester) async {
      await showApp(tester, client: FakeClient(pinned()));
      expect(shortcut('Convites, Bento'), findsOneWidget);
      expect(shortcut('Coral'), findsOneWidget);
      expect(shortcut('Site, Pipa'), findsNothing);
      expect(rows(tester).toSet(), {'Bento', 'Pipa', 'Coral'});
      await tester.tap(shortcut('Coral'));
      await tester.pumpAndSettle();
      expect(tester.router.value, TalkRoute(talkWith('Coral')));
    });

    testWidgets('are not there while the owner looks for something, or with none', (tester) async {
      await showApp(tester, client: FakeClient(pinned()));
      await tester.enterText(find.byType(EditableText), 'coral');
      await tester.pumpAndSettle();
      expect(shortcut('Coral'), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await showApp(tester, client: FakeClient(ordinary()));
      expect(tester.getSize(find.byType(Favorites)).height, 0);
    });
  });

  testWidgets('a bot that asks in a channel has a row for it, with the name of the channel', (tester) async {
    final state = space(
      [bot('Bento', activity: BotActivityKnown.asking), bot('Pipa')],
      channels: [
        channel('casa', 'casa', ['Bento', 'Pipa']),
      ],
      requests: [
        asks('Bento', 'Posso?', channelId: const ChannelId('casa')),
        asks('Bento', 'E isto?', channelId: const ChannelId('casa'), id: '2'),
      ],
    );
    final client = FakeClient(state);
    await showApp(tester, client: client);
    expect(find.text(t.home.inChannel(t.channel.named('casa'), 'Posso?')), findsOneWidget);
    expect(find.text(t.home.requestCount(2)), findsOneWidget);
    const id = BotRequestId('ask-Bento');
    Future<void> answered(Delivery status) async {
      client.change(
        (state) => state.copyWith(
          answers: {id: Answer(commandId: const CommandId('c'), reply: const RequestReplyDeny(), status: status)},
        ),
      );
      await tester.pump();
    }

    await answered(const Sending());
    expect(find.text(t.request.sending), findsOneWidget);
    await answered(const Accepted());
    expect(find.text(t.request.accepted), findsOneWidget);
    await answered(const Failed(Unheard.noAnswer));
    expect(find.text(t.request.notAnswered(t.devices.noAnswer)), findsOneWidget);
  });

  testWidgets('brings a group that opens out of view to its start', (tester) async {
    await showApp(
      tester,
      client: FakeClient(
        space([
          for (var i = 0; i < 8; i++) bot('P$i', activity: BotActivityKnown.error),
          for (var i = 0; i < 12; i++) bot('T$i', activity: BotActivityKnown.working),
          for (var i = 0; i < 30; i++) bot('C$i'),
        ]),
      ),
    );
    final name = find.text(t.home.working).first;
    await tester.tap(name);
    await tester.pumpAndSettle();
    await tester.tap(name);
    await tester.pumpAndSettle();
    // Right under the title, and not under the buttons.
    expect(topOf(tester, row('T0')), closeTo(76 + 44, 0.5));
  });

  group('the search', () {
    Future<void> look(WidgetTester tester, String text) async {
      await tester.enterText(find.descendant(of: find.byType(HomeScreen), matching: find.byType(EditableText)), text);
      await tester.pumpAndSettle();
    }

    testWidgets('finds a bot by its name or what it does, in every group', (tester) async {
      await showApp(tester, client: FakeClient(ordinary()));
      await look(tester, '@NI');
      expect(rows(tester), ['Nino']);
      await tester.enterText(
        find.descendant(of: find.byType(HomeScreen), matching: find.byType(EditableText)),
        'convi',
      );
      await tester.pumpAndSettle();
      expect(rows(tester), ['Bento']);
      await tester.enterText(
        find.descendant(of: find.byType(HomeScreen), matching: find.byType(EditableText)),
        '#casa',
      );
      await tester.pumpAndSettle();
      expect(rows(tester), ['Caju', 'casa']);
      await tester.enterText(find.descendant(of: find.byType(HomeScreen), matching: find.byType(EditableText)), 'nada');
      await tester.pumpAndSettle();
      expect(find.text(t.home.noMatch('\u2068nada\u2069')), findsOneWidget);
    });

    testWidgets('Escape empties it and leaves it', (tester) async {
      final history = await showApp(
        tester,
        client: FakeClient(ordinary()),
        size: side,
        at: TalkRoute(talkWith('Caju')).hash,
      );
      await look(tester, 'nino');
      await press(tester, LogicalKeyboardKey.escape);
      expect(find.text('nino'), findsNothing);
      expect(rows(tester), hasLength(8));
      expect(history.hash, TalkRoute(talkWith('Caju')).hash);
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the name of the space');
    });

    testWidgets('a button clears the search by touch, with a full touch target', (tester) async {
      await showApp(tester, client: FakeClient(ordinary()));
      final clear = find.bySemanticsLabel(t.home.closeSearch);
      expect(clear, findsNothing);
      await look(tester, 'nino');
      expect(rows(tester), ['Nino']);
      expect(clear, findsOneWidget);
      expect(tester.getSize(clear).shortestSide, greaterThanOrEqualTo(44));
      await tester.tap(clear);
      await tester.pumpAndSettle();
      expect(find.text('nino'), findsNothing);
      expect(rows(tester), hasLength(8));
      expect(clear, findsNothing);
    });
  });

  group('the keyboard', () {
    testWidgets('walks the list with the arrows, and goes to its ends', (tester) async {
      await showApp(tester, client: FakeClient(many()), size: side);
      await tester.tap(find.text(t.home.working).first);
      await tester.pumpAndSettle();
      focusIn(tester, row('Bot 1'));
      await tester.pump();
      for (var i = 0; i < 20; i++) {
        await press(tester, LogicalKeyboardKey.arrowDown);
      }
      final low = focused()!;
      final list = tester.getRect(find.byType(CustomScrollView));
      expect(tester.getRect(row(low)).bottom, lessThanOrEqualTo(list.bottom - 94 + 0.5));
      for (var i = 0; i < 15; i++) {
        await press(tester, LogicalKeyboardKey.arrowUp);
      }
      // Nor is a row under the title.
      expect(tester.getRect(row(focused()!)).top, greaterThanOrEqualTo(list.top + 76 - 0.5));
      await press(tester, LogicalKeyboardKey.end);
      expect(focused(), 'Bot 500');
      await press(tester, LogicalKeyboardKey.home);
      expect(scroll(tester).pixels, 0);
      expect(focused(), isNull);
    });

    testWidgets('goes on from the row with the focus when that was scrolled away', (tester) async {
      await showApp(tester, client: FakeClient(many()), size: side);
      await tester.tap(find.text(t.home.working).first);
      await tester.pumpAndSettle();
      focusIn(tester, row('Bot 3'));
      await tester.pump();
      scroll(tester).jumpTo(9000);
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.arrowDown);
      expect(focused(), 'Bot 4');
      expect(scroll(tester).pixels, lessThan(400));
    });

    testWidgets('keeps the focus on a row that goes to another group', (tester) async {
      final client = FakeClient(space([bot('Bento'), bot('Pipa'), bot('Coral')]));
      await showApp(tester, client: client, size: side);
      focusIn(tester, row('Pipa'));
      await tester.pump();
      client.change((state) => doing(state, 'Pipa', BotActivityKnown.error));
      await tester.pumpAndSettle();
      expect(focused(), 'Pipa');
      client.change((state) => doing(state, 'Pipa', BotActivityKnown.working));
      await tester.pumpAndSettle();
      expect(focused(), 'Pipa');
      await tester.tap(find.text(t.home.working).first);
      await tester.pumpAndSettle();
      // Its group is closed.
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the name of the space');
    });

    testWidgets('has the focus on the row that was opened, back from its conversation', (tester) async {
      final client = FakeClient(space([bot('Bento'), bot('Pipa')]));
      await showApp(tester, client: client);
      await tester.tap(row('Pipa'));
      await tester.pumpAndSettle();
      expect(focused(), isNull);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(focused(), 'Pipa');
    });
  });

  testWidgets('what happened while the owner was away asks before it goes', (tester) async {
    final client = FakeClient(
      ordinary().copyWith(
        away: (
          AwayNotice(
            since: minutesBefore(300),
            counts: const [AwayCount(kind: AwayKindKnown.messages, count: 4)],
            dismissed: false,
          ),
        ),
      ),
    );
    await showApp(tester, client: client);
    expect(find.textContaining(t.away.counts(AwayKindKnown.messages, 4)), findsOneWidget);
    await tester.tap(find.bySemanticsLabel(t.away.dismiss));
    await tester.pump();
    expect(client.commandsOf<DismissAway>(), isEmpty);
    await tester.pump();
    await tester.pump(answerGuard);
    await tester.tap(find.bySemanticsLabel(t.confirm.asks(t.away.dismiss)));
    await tester.pumpAndSettle();
    expect(client.commandsOf<DismissAway>(), hasLength(1));
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'the name of the space');
  });

  testWidgets('says that a bot is silent after a while, and not before', (tester) async {
    final client = FakeClient();
    final now = DateTime.fromMillisecondsSinceEpoch(client.serviceNow(), isUtc: true);
    client.put(
      space(
        [bot('Bento')],
        talks: [
          talk(
            'Bento',
            last: MessagePreview(
              messageId: const MessageId('m'),
              author: const PersonAuthor(personId: owner),
              text: 'oi',
              sentAt: Timestamp(now.subtract(const Duration(seconds: 100)).toIso8601String()),
            ),
          ),
        ],
      ),
    );
    await showApp(tester, client: client);
    expect(find.text(t.home.you('oi')), findsOneWidget);
    await tester.pump(const Duration(seconds: 21));
    expect(find.text(t.silent.hint), findsOneWidget);
  });

  testWidgets('an empty space, a full one, and older conversations to ask for', (tester) async {
    final client = FakeClient(space(const []).copyWith());
    await showApp(tester, client: client);
    expect(find.byType(NoBotYet), findsOneWidget);
    expect(find.text(t.home.noneWaiting), findsNothing);
    resize(tester, halves);
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.byType(EmptySide), matching: find.byType(NoBotYet)), findsOneWidget);
    expect(find.byType(NoBotYet), findsOneWidget, reason: 'beside it, the list says it in a sentence');
    expect(find.descendant(of: find.byType(HomeList), matching: find.text(t.newBot.emptySpace.says)), findsOneWidget);
    resize(tester, phone);
    client.put(space([bot('Bento')]).copyWith(spaceFull: (true,), olderRemoved: true));
    await tester.pumpAndSettle();
    expect(find.text(t.home.noneWaiting), findsOneWidget);
    expect(find.text(t.app.spaceFull), findsOneWidget);
    expect(find.text(t.conversation.older), findsOneWidget);
  });

  testWidgets('a screen reader hears a row whole, with how many are not read', (tester) async {
    final handle = tester.ensureSemantics();
    await showApp(tester, client: FakeClient(ordinary()), size: side, at: TalkRoute(talkWith('Tuca')).hash);
    final node = tester.getSemantics(find.descendant(of: row('Tuca'), matching: find.byType(RowFrame)));
    expect(node.label, allOf(contains('Compras'), contains(t.home.finished), contains(t.home.unreadLabel(2))));
    expect(node.label, isNot(contains(t.home.newCount(2))));
    expect(node, isSemantics(isButton: true, isSelected: true, hasTapAction: true));
    expect(
      tester.getSemantics(find.text(t.home.working).first),
      isSemantics(isHeader: true, isButton: true, hasExpandedState: true, isExpanded: true),
    );
    handle.dispose();
  });

  testWidgets('of 500 conversations it builds only those that are seen, and reaches the last', (tester) async {
    await showApp(tester, client: FakeClient(many()));
    expect(find.byType(TalkRow, skipOffstage: false).evaluate().length, lessThan(30));
    scroll(tester).jumpTo(scroll(tester).maxScrollExtent);
    await tester.pump();
    expect(row('Bot 500'), findsOneWidget);
    expect(find.byType(TalkRow, skipOffstage: false).evaluate().length, lessThan(30));
  });

  for (final (name, size) in const [('phone', phone), ('halves', halves), ('side', side), ('three', three)]) {
    for (final scale in const [1.0, 2.0, 3.0]) {
      testWidgets('has room for its text at $name, $scale times as large', (tester) async {
        await showApp(tester, client: FakeClient(ordinary()), size: size, textScale: scale);
        await tester.scrollUntilVisible(row('Coral'), 120, scrollable: find.byType(Scrollable).first);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        final rects = [for (final row in find.byType(TalkRow).evaluate()) tester.getRect(find.byWidget(row.widget))];
        expect(rects.every((rect) => rect.height >= 58), isTrue);
      });
    }
  }

  for (final (where, size) in [('on a phone', phone), ('beside the list', three)]) {
    testWidgets('takes the focus when a channel goes that its address had opened, $where', (tester) async {
      final client = FakeClient(
        space(
          [bot('Bento')],
          channels: [
            channel('site', 'site', ['Bento']),
          ],
        ),
      );
      await showApp(tester, client: client, size: size, at: '#/c/site/editar');
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      await tester.pumpAndSettle();
      client.change((state) => state.copyWith(channels: [talk('Bento')], recent: [talkWith('Bento')]));
      tester.router.go(FixedRoute.home, beside: true);
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the name of the space');
    });
  }
}
