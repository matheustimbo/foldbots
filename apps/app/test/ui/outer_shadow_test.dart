import 'dart:ui' as ui;

import 'package:app/routes/history_memory.dart';
import 'package:app/routes/router.dart';
import 'package:app/ui/glass.dart';
import 'package:app/ui/menu.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// How bright it is under [one], along a line down from the middle of its edge, each half pixel from the edge on.
///
/// [opens]: what is done before [of] is there. [inside]: down from its upper edge, and not from its lower one.
Future<List<int>> under(
  WidgetTester tester,
  Widget one, {
  Finder? of,
  Future<void> Function()? opens,
  bool inside = false,
}) async {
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
    await opens?.call();
    final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(all));
    final end = tester.getRect(of ?? find.byWidget(one)).shift(-tester.getTopLeft(find.byKey(all)));
    final (bytes, width) = (await tester.runAsync(() async {
      final ui.Image image = await boundary.toImage(pixelRatio: 2);
      final data = await image.toByteData();
      final width = image.width;
      image.dispose();
      return (data!, width);
    }))!;
    final x = (end.center.dx * 2).round();
    final from = ((inside ? end.top : end.bottom) * 2).round();
    return [for (var y = from + 1; y < from + 24; y++) bytes.getUint8((y * width + x) * 4)];
  } finally {
    debugDisableShadows = true;
  }
}

void onlyGetsLighter(List<int> light) {
  expect(light.first, lessThan(light.last), reason: 'the shadow begins at the edge: $light');
  for (var n = 1; n < light.length; n++) {
    expect(light[n], greaterThanOrEqualTo(light[n - 1]), reason: 'no lighter ring under it: $light');
  }
}

void main() {
  const round = BorderRadius.all(Radius.circular(22));
  final missing = MainButton('Criar bot', faint: true, onPress: () {});
  final cases = <String, Widget>{
    'a control of glass': const Glass(radius: round, child: SizedBox(width: 44, height: 44)),
    'the button of a page': const MainFace('Salvar'),
    'a button where something is missing': missing,
  };
  for (final MapEntry(key: name, value: one) in cases.entries) {
    testWidgets('$name has one shadow, which is darkest at its edge and only gets lighter', (tester) async {
      onlyGetsLighter(await under(tester, one));
    });
  }

  testWidgets('no shadow shows through a button where something is missing', (tester) async {
    final light = await under(tester, missing, inside: true);
    // Down to the words, and past the edge itself.
    expect(light.skip(1).take(12).toSet(), hasLength(1), reason: 'one ground all over: $light');
  });

  testWidgets('a menu that is open has one shadow, which is darkest at its edge and only gets lighter', (tester) async {
    final router = AppRouter(MemoryHistory());
    addTearDown(router.dispose);
    final opener = FocusNode();
    addTearDown(opener.dispose);
    final page = RouterScope(
      router: router,
      child: MenuLayer(
        child: Align(
          alignment: Alignment.topLeft,
          child: Focus(focusNode: opener, child: const SizedBox(width: 44, height: 44)),
        ),
      ),
    );
    onlyGetsLighter(
      await under(
        tester,
        page,
        of: find.byType(Glass),
        opens: () async {
          tester
              .state<MenuLayerState>(find.byType(MenuLayer))
              .open(opener: opener, label: 'Ações', rows: (_) => const SizedBox(width: 200, height: 150));
          await tester.pumpAndSettle();
        },
      ),
    );
  });
}
