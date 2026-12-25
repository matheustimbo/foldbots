import 'package:app/screens/talk/boxes.dart';
import 'package:app/screens/talk/log.dart';
import 'package:app/screens/talk/seen.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../app_kit.dart';

/// A request in a room of 300 px, in a log of 400 px.
void main() {
  late SeenWhole seen;
  late ScrollController outer;
  late ScrollController inner;

  Future<void> show(
    WidgetTester tester, {
    required double line,
    int lines = 6,
    double room = 300,
    double over = 0,
  }) async {
    seen = SeenWhole();
    outer = ScrollController();
    inner = ScrollController();
    addTearDown(seen.dispose);
    addTearDown(outer.dispose);
    addTearDown(inner.dispose);
    await showWidget(
      tester,
      SizedBox(
        height: 400,
        child: SingleChildScrollView(
          controller: outer,
          child: Column(
            children: [
              SizedBox(height: over),
              SizedBox(
                height: room,
                child: SingleChildScrollView(
                  controller: inner,
                  child: Column(
                    key: seen.region,
                    children: [for (var i = 0; i < lines; i++) SizedBox(height: line, width: 200)],
                  ),
                ),
              ),
              const SizedBox(height: 800),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> to(WidgetTester tester, ScrollController scroll, double at) async {
    scroll.jumpTo(at);
    await tester.pump();
  }

  testWidgets('all of it in its own room, and not only its two ends', (tester) async {
    await show(tester, line: 150);
    seen.watch('a read');
    await tester.pump();
    expect(seen.isWhole, isFalse);
    await to(tester, inner, 600);
    expect(seen.isWhole, isFalse);
    await to(tester, inner, 300);
    expect(seen.isWhole, isTrue);
  });

  testWidgets('also the middle of a line taller than its room', (tester) async {
    await show(tester, line: 900, lines: 1);
    seen.watch('a read');
    await tester.pump();
    await to(tester, inner, 600);
    expect(seen.isWhole, isFalse);
    await to(tester, inner, 320);
    expect(seen.isWhole, isFalse);
    await to(tester, inner, 290);
    expect(seen.isWhole, isTrue);
  });

  testWidgets('and not cut by the conversation around it', (tester) async {
    await show(tester, line: 100, lines: 3, over: 250);
    seen.watch('a read');
    await tester.pump();
    expect(seen.isWhole, isFalse);
    await to(tester, outer, 200);
    expect(seen.isWhole, isTrue);
  });

  testWidgets('since it was last read: another read starts over', (tester) async {
    await show(tester, line: 50, lines: 3);
    seen.watch('a read');
    await tester.pump();
    expect(seen.isWhole, isTrue);
    seen.watch(null);
    expect(seen.isWhole, isFalse);
    await to(tester, outer, 140);
    seen.watch('another');
    await tester.pump();
    expect(seen.isWhole, isFalse);
  });

  testWidgets('nothing in an app the owner cannot see', (tester) async {
    await show(tester, line: 50, lines: 3);
    for (final state in [AppLifecycleState.inactive, AppLifecycleState.hidden]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    seen.watch('a read');
    expect(seen.lookNow(), isFalse);
    for (final state in [AppLifecycleState.inactive, AppLifecycleState.resumed]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pump();
    expect(seen.isWhole, isTrue);
  });

  testWidgets('nor what has another page over it', (tester) async {
    final seen = SeenWhole();
    addTearDown(seen.dispose);
    final isHidden = ValueNotifier(false);
    addTearDown(isHidden.dispose);
    Future<void> put({required bool isBehind}) => showWidget(
      tester,
      Behind(
        isBehind: isBehind,
        isHidden: isHidden,
        child: SizedBox(key: seen.region, height: 100, width: 200),
      ),
    );
    await put(isBehind: true);
    seen.watch('a read');
    await put(isBehind: true);
    tester.binding.scheduleFrame();
    await tester.pump();
    expect(seen.isWhole, isFalse);
    await put(isBehind: false);
    await tester.pump();
    expect(seen.isWhole, isTrue);
  });

  testWidgets('nor what floats over the conversation', (tester) async {
    final log = TalkLog(onOlder: () {}, onSeen: (_) {});
    addTearDown(log.dispose);
    final seen = SeenWhole();
    addTearDown(seen.dispose);
    Future<void> put({required double top, required double foot}) => showWidget(
      tester,
      SizedBox(
        height: 400,
        child: LogRoom(
          height: 400 - top - foot,
          top: top,
          foot: foot,
          child: LogView(
            log: log,
            slivers: [
              SliverToBoxAdapter(
                child: Column(
                  key: seen.region,
                  children: [for (var i = 0; i < 3; i++) const SizedBox(height: 100, width: 200)],
                ),
              ),
              const SliverToBoxAdapter(child: SizedBox(height: 800)),
            ],
          ),
        ),
      ),
    );
    await put(top: 80, foot: 60);
    seen.watch('a read');
    await tester.pump();
    expect(seen.isWhole, isFalse, reason: 'its first line is behind the header');
    log.scroll.jumpTo(20);
    await tester.pump();
    expect(seen.isWhole, isFalse, reason: 'half of what was hidden of it still is');
    log.scroll.jumpTo(40);
    await tester.pump();
    expect(seen.isWhole, isTrue);
    seen.watch('another');
    await tester.pump();
    expect(seen.isWhole, isFalse, reason: 'its last line is behind the field');
    log.scroll.jumpTo(0);
    await tester.pump();
    expect(seen.isWhole, isTrue);
  });
}
