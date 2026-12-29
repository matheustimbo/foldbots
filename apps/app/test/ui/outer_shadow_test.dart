import 'dart:ui' as ui;

import 'package:app/ui/glass.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// How bright it is under [one], along a line down from the middle of its edge, each half pixel from the edge on.
Future<List<int>> under(WidgetTester tester, Widget one) async {
  const all = Key('all');
  // A test draws a shadow with no blur unless it says so.
  debugDisableShadows = false;
  try {
    await showWidget(
      tester,
      RepaintBoundary(
        key: all,
        child: ColoredBox(
          color: const Color(0xFFFFFFFF),
          child: Padding(padding: const EdgeInsets.all(40), child: one),
        ),
      ),
    );
    final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(all));
    final end = tester.getRect(find.byWidget(one)).shift(-tester.getTopLeft(find.byKey(all)));
    final (bytes, width) = (await tester.runAsync(() async {
      final ui.Image image = await boundary.toImage(pixelRatio: 2);
      final data = await image.toByteData();
      final width = image.width;
      image.dispose();
      return (data!, width);
    }))!;
    final x = (end.center.dx * 2).round();
    final from = (end.bottom * 2).round();
    return [for (var y = from + 1; y < from + 24; y++) bytes.getUint8((y * width + x) * 4)];
  } finally {
    debugDisableShadows = true;
  }
}

void main() {
  const round = BorderRadius.all(Radius.circular(22));
  final cases = <String, Widget>{
    'a control of glass': const Glass(radius: round, child: SizedBox(width: 44, height: 44)),
    'the button of a page': const MainFace('Salvar'),
  };
  for (final MapEntry(key: name, value: one) in cases.entries) {
    testWidgets('$name has one shadow, which is darkest at its edge and only gets lighter', (tester) async {
      final light = await under(tester, one);
      expect(light.first, lessThan(255), reason: 'the shadow begins at the edge: $light');
      for (var n = 1; n < light.length; n++) {
        expect(light[n], greaterThanOrEqualTo(light[n - 1]), reason: 'no lighter ring under it: $light');
      }
    });
  }
}
