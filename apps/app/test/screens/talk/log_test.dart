import 'package:app/screens/talk/boxes.dart';
import 'package:app/screens/talk/log.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

/// The place that a log keeps, with rows and letters of known heights in a log 600 px tall.
void main() {
  late TalkLog log;
  late List<(String, double)> rows;
  late List<(String, double, bool)> letters;
  late double height;

  /// What floats over the log, at its top and at its foot.
  late (double, double) covered;
  final seen = <String>[];
  var older = 0;

  setUp(() {
    rows = [for (var i = 0; i < 40; i++) ('m$i', 100)];
    letters = [];
    height = 600;
    covered = (0, 0);
    seen.clear();
    older = 0;
    log = TalkLog(onOlder: () => older++, onSeen: (id) => seen.add(id.value));
    addTearDown(log.dispose);
  });

  Future<void> show(WidgetTester tester, {int unread = 0}) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 900);
    addTearDown(tester.view.reset);
    log.tell(
      requests: [for (final (id, _, _) in letters) BotRequestId(id)],
      newest: MessageId(rows.last.$1),
      hasUnread: unread > 0,
    );
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            height: height,
            child: LogRoom(
              height: height - covered.$1 - covered.$2,
              top: covered.$1,
              foot: covered.$2,
              child: LogView(
                log: log,
                slivers: [
                  SliverToBoxAdapter(
                    child: Column(
                      children: [
                        for (final (id, height, answerable) in letters)
                          LogLetter(
                            log: log,
                            requestId: BotRequestId(id),
                            child: SizedBox(
                              height: height,
                              width: 400,
                              child: answerable
                                  ? Align(
                                      alignment: Alignment.bottomCenter,
                                      child: LogAnswers(
                                        log: log,
                                        requestId: BotRequestId(id),
                                        child: const SizedBox(height: 50, width: 100),
                                      ),
                                    )
                                  : null,
                            ),
                          ),
                      ],
                    ),
                  ),
                  SliverList.builder(
                    itemCount: rows.length,
                    findChildIndexCallback: (key) {
                      final at = rows.indexWhere((row) => ValueKey(row.$1) == key);
                      return at < 0 ? null : rows.length - 1 - at;
                    },
                    itemBuilder: (_, at) {
                      final (id, height) = rows[rows.length - 1 - at];
                      return LogRow(
                        key: ValueKey(id),
                        log: log,
                        messageId: MessageId(id),
                        isWhole: !id.startsWith('w'),
                        child: SizedBox(height: height, width: 400, child: Text(id)),
                      );
                    },
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
  }

  double topOf(WidgetTester tester, String id) => tester.getTopLeft(find.byKey(ValueKey(id))).dy;
  Rect letterAt(WidgetTester tester) => tester.getRect(find.byType(LogLetter).first);
  Future<void> drag(WidgetTester tester, double by) async {
    await tester.drag(find.byType(LogView), Offset(0, by));
    await tester.pumpAndSettle();
  }

  testWidgets('opens at its end, and builds only what is near it', (tester) async {
    rows = [for (var i = 0; i < 5000; i++) ('m$i', 100)];
    await show(tester);
    expect(tester.getBottomLeft(find.text('m4999')).dy, 600);
    expect(find.byType(LogRow, skipOffstage: false).evaluate().length, lessThan(20));
  });

  testWidgets('a conversation shorter than the log stands at the bottom of it', (tester) async {
    rows = [('m0', 100), ('m1', 100)];
    await show(tester);
    expect(topOf(tester, 'm0'), 400);
    await drag(tester, 200);
    expect(topOf(tester, 'm0'), 400);
  });

  testWidgets('follows its end, and leaves the owner where they scrolled', (tester) async {
    await show(tester);
    rows.last = ('m39', 160);
    rows.add(('m40', 100));
    await show(tester);
    expect(topOf(tester, 'm40'), 500);
    await drag(tester, 300);
    final was = topOf(tester, 'm36');
    rows.last = ('m40', 260);
    rows.add(('m41', 100));
    await show(tester);
    expect(topOf(tester, 'm36'), was);
    expect(log.news.value, News.message);
  });

  testWidgets('keeps the place while older messages come and text above grows', (tester) async {
    await show(tester);
    await drag(tester, 300);
    final was = topOf(tester, 'm34');
    rows = [for (var i = 0; i < 20; i++) ('old$i', 70), ...rows];
    await show(tester);
    expect(topOf(tester, 'm34'), was);
  });

  testWidgets('an open letter stays exactly where it is, whatever arrives above it or below it', (tester) async {
    letters = [('r1', 200, true)];
    await show(tester);
    final was = letterAt(tester);
    expect(was.bottom, 600);
    rows.add(('m40', 100));
    await show(tester);
    expect(letterAt(tester), was);
    letters.add(('r2', 80, true));
    await show(tester);
    expect(letterAt(tester), was);
    expect(log.news.value, News.request);
    log.toNews();
    await tester.pumpAndSettle();
    expect(letterAt(tester).bottom, 520);
    expect(log.news.value, isNull);
  });

  testWidgets('a letter keeps its place also where the conversation is shorter than the log', (tester) async {
    rows = [('m0', 100)];
    letters = [('r1', 200, true)];
    await show(tester);
    final was = letterAt(tester);
    letters.add(('r2', 80, true));
    await show(tester);
    await tester.pumpAndSettle();
    expect(letterAt(tester), was);
    letters.removeLast();
    await show(tester);
    await tester.pumpAndSettle();
    expect(letterAt(tester), was);
  });

  testWidgets('stays at its end while a request is still being read, and then keeps it', (tester) async {
    letters = [('r1', 60, false)];
    await show(tester);
    letters = [('r1', 300, true)];
    await show(tester);
    expect(letterAt(tester).bottom, 600);
    rows.add(('m40', 100));
    letters.add(('r2', 40, false));
    await show(tester);
    expect(letterAt(tester).bottom, 600);
  });

  testWidgets('leaves the owner where they scrolled while a request is being read', (tester) async {
    letters = [('r1', 60, false)];
    await show(tester);
    await drag(tester, 300);
    final was = topOf(tester, 'm36');
    letters = [('r1', 300, true)];
    await show(tester);
    expect(topOf(tester, 'm36'), was);
  });

  testWidgets('a letter whose answers the owner had time to see stays while another is still on its way', (
    tester,
  ) async {
    letters = [('r1', 200, true), ('r2', 50, false)];
    await show(tester);
    await tester.pump(const Duration(seconds: 1));
    final was = letterAt(tester);
    letters = [('r1', 200, true), ('r2', 300, true)];
    await show(tester);
    expect(letterAt(tester), was);
  });

  testWidgets('a letter the owner opens is brought into view, whole', (tester) async {
    letters = [('r1', 200, true), ('r2', 50, false)];
    await show(tester);
    await tester.pump(const Duration(seconds: 1));
    log.toLetter(const BotRequestId('r2'));
    letters = [('r1', 200, true), ('r2', 300, true)];
    await show(tester);
    expect(tester.getRect(find.byType(LogLetter).last), const Rect.fromLTWH(0, 300, 400, 300));
  });

  testWidgets('one taller than the log is brought to its start', (tester) async {
    letters = [('r1', 200, true), ('r2', 50, false)];
    await show(tester);
    await tester.pump(const Duration(seconds: 1));
    log.toLetter(const BotRequestId('r2'));
    letters = [('r1', 200, true), ('r2', 900, true)];
    await show(tester);
    expect(tester.getRect(find.byType(LogLetter).last).top, 14);
  });

  testWidgets('a field that takes room from the log leaves its end in view, and gives back what it took', (
    tester,
  ) async {
    letters = [('r1', 200, true)];
    await show(tester);
    log.makeRoom();
    height = 540;
    await show(tester);
    expect(letterAt(tester).bottom, 540);
  });

  testWidgets('what takes room by itself moves no letter', (tester) async {
    letters = [('r1', 200, true)];
    await show(tester);
    final was = letterAt(tester);
    height = 540;
    await show(tester);
    expect(letterAt(tester), was);
  });

  testWidgets('marks read only up to the newest whole message on screen', (tester) async {
    rows.add(('writing', 100));
    await show(tester, unread: 3);
    expect(seen.last, 'm39');
    seen.clear();
    await drag(tester, 250);
    expect(seen.last, 'm37');
  });

  testWidgets('reads older messages near the start, and only when the owner scrolls there', (tester) async {
    rows = [for (var i = 0; i < 7; i++) ('m$i', 100)];
    await show(tester);
    expect(older, 0);
    await drag(tester, 200);
    expect(older, greaterThan(0));
  });

  group('under what floats over it', () {
    setUp(() => covered = (100, 60));

    testWidgets('its last message stands over the field, and scrolls under it', (tester) async {
      await show(tester);
      expect(tester.getBottomLeft(find.text('m39')).dy, 540);
      await drag(tester, 100);
      expect(topOf(tester, 'm39'), 540);
      expect(tester.getSize(find.byType(LogView)).height, 600);
    });

    testWidgets('the first one goes down to under the header', (tester) async {
      rows = [for (var i = 0; i < 7; i++) ('m$i', 100)];
      await show(tester);
      await drag(tester, 900);
      expect(topOf(tester, 'm0'), 100);
    });

    testWidgets('a letter the owner opens is brought between them, and a tall one to its start', (tester) async {
      for (final (tall, at) in [(300.0, 240.0), (900.0, 114.0)]) {
        letters = [('r1', 200, true), ('r2', 50, false)];
        await show(tester);
        await tester.pump(const Duration(seconds: 1));
        log.toLetter(const BotRequestId('r2'));
        letters = [('r1', 200, true), ('r2', tall, true)];
        await show(tester);
        expect(tester.getRect(find.byType(LogLetter).last).top, at);
        log.toEnd();
      }
    });

    testWidgets('a field that grows takes the end up with it, and by itself moves no letter', (tester) async {
      letters = [('r1', 200, true)];
      await show(tester);
      final was = letterAt(tester);
      expect(was.bottom, 540);
      covered = (100, 90);
      await show(tester);
      expect(letterAt(tester), was);
      log.makeRoom();
      covered = (100, 120);
      await show(tester);
      expect(letterAt(tester).bottom, 480);
    });

    testWidgets('what says something over it moves nothing', (tester) async {
      letters = [('r1', 200, true)];
      await show(tester);
      final was = letterAt(tester);
      covered = (140, 60);
      await show(tester);
      expect(letterAt(tester), was);
    });

    testWidgets('a message behind the field was not read', (tester) async {
      await show(tester, unread: 3);
      expect(seen.last, 'm39');
      seen.clear();
      await drag(tester, 50);
      expect(seen.last, 'm38');
    });

    testWidgets('the owner who scrolls away can go back to the end, unless answers are there', (tester) async {
      await show(tester);
      expect(log.isAway.value, isFalse);
      await drag(tester, 70);
      expect(log.isAway.value, isFalse);
      await drag(tester, 20);
      expect(log.isAway.value, isTrue);
      letters = [('r1', 200, true)];
      await show(tester);
      log.toEnd();
      await tester.pumpAndSettle();
      await drag(tester, 90);
      expect(log.isAway.value, isFalse, reason: 'the letter is where the button would be');
      await drag(tester, 200);
      expect(log.isAway.value, isTrue);
    });

    testWidgets('what the keyboard goes to is not left behind them', (tester) async {
      await show(tester);
      await drag(tester, 1000);
      final at = tester.renderObject(find.text('m30'));
      for (final (alignment, edge) in [(0.0, 540.0), (1.0, 200.0)]) {
        await log.scroll.position.ensureVisible(at, alignment: alignment);
        await tester.pumpAndSettle();
        expect(tester.getBottomLeft(find.byKey(const ValueKey('m30'))).dy, edge);
      }
    });
  });
}
