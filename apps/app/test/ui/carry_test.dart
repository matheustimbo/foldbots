import 'package:app/theme/theme.dart';
import 'package:app/ui/carry.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// A face that goes from one place to another, over a page that changes under it.
void main() {
  const red = Color(0xFFFF0000);
  Widget face(FacePlace place, double size, Offset at) => Positioned(
    left: at.dx,
    top: at.dy,
    width: size,
    height: size,
    child: CarryPoint(
      id: 'nilo',
      place: place,
      child: SizedBox.square(
        dimension: size,
        child: const ColoredBox(color: red),
      ),
    ),
  );
  late CarryLayerState layer;
  Future<void> show(WidgetTester tester, List<Widget> faces) => showWidget(
    tester,
    CarryLayer(
      child: Builder(
        builder: (context) {
          layer = CarryLayer.maybeOf(context)!;
          return Stack(children: faces);
        },
      ),
    ),
  );
  final row = face(FacePlace.row, 40, const Offset(10, 600));
  final head = face(FacePlace.head, 44, const Offset(180, 20));

  /// How many faces are painted.
  int seen(WidgetTester tester) => find.byType(ColoredBox).evaluate().where((element) {
    var hidden = false;
    element.renderObject!.visitChildren((_) {});
    for (RenderObject? child = element.renderObject, above = child!.parent; above != null;) {
      if (!above.paintsChild(child!)) hidden = true;
      child = above;
      above = above.parent;
    }
    return !hidden;
  }).length;

  Future<void> go(WidgetTester tester) async {
    await show(tester, [row]);
    final from = layer.rectOf('nilo', const [FacePlace.row]);
    expect(from, const Rect.fromLTWH(10, 600, 40, 40));
    await show(tester, [head]);
    layer.carry('nilo', from: from, places: const [FacePlace.head], time: Motion.carry);
    await tester.pump();
  }

  testWidgets('is one face on its way, and stands in its place at the end', (tester) async {
    await go(tester);
    expect(layer.carries, isTrue);
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 60));
      expect(seen(tester), 1, reason: 'after ${(i + 1) * 60} ms');
    }
    await tester.pumpAndSettle();
    expect((layer.carries, seen(tester)), (false, 1));
  });

  testWidgets('one that turns back on its way starts from where it is seen', (tester) async {
    await go(tester);
    await tester.pump(const Duration(milliseconds: 16));
    await tester.pump(const Duration(milliseconds: 80));
    final seen = layer.rectOf('nilo', const [FacePlace.head])!;
    expect(seen.center.dy, inExclusiveRange(60, 610), reason: 'neither at its start nor at its end');
  });

  testWidgets('stops when the page it goes to is gone, or the window changes', (tester) async {
    await go(tester);
    await tester.pump(const Duration(milliseconds: 100));
    await show(tester, [row]);
    await tester.pump(const Duration(milliseconds: 16));
    await tester.pump();
    expect((layer.carries, seen(tester)), (false, 1));
    await go(tester);
    await tester.pump(const Duration(milliseconds: 100));
    resize(tester, halves);
    await tester.pump();
    expect((layer.carries, seen(tester)), (false, 1));
  });

  testWidgets('goes nowhere with less motion, from out of sight, or to where nothing is', (tester) async {
    await go(tester);
    layer.stop();
    await tester.pump();
    layer.carry('nilo', from: null, places: const [FacePlace.head], time: Motion.carry);
    await tester.pump();
    expect(layer.carries, isFalse);
    layer.carry('nilo', from: Rect.zero, places: const [FacePlace.profile], time: Motion.carry);
    await tester.pump();
    expect(layer.carries, isFalse);
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(reduceMotion: true);
    await tester.pump();
    layer.carry('nilo', from: Rect.zero, places: const [FacePlace.head], time: Motion.carry);
    await tester.pump();
    expect((layer.carries, seen(tester)), (false, 1));
  });
}
