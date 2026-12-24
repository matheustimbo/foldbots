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
}
