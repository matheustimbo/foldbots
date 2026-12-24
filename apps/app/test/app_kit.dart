import 'package:app/app.dart';
import 'package:app/platform/device.dart';
import 'package:app/routes/history_memory.dart';
import 'package:app/store/stand_in.dart';
import 'package:app/theme/theme.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

export 'kit.dart';

/// A device that keeps things in memory, and notes the themes it was told of.
final class TestDevice implements Device {
  TestDevice([Map<String, String>? kept]) : kept = {...?kept};
  final Map<String, String> kept;
  final List<FoldTheme> shown = [];
  void Function()? keptElsewhere;

  @override
  String? read(String key) => kept[key];
  @override
  void keep(String key, String value) => kept[key] = value;
  @override
  void onKeptElsewhere(void Function() changed) => keptElsewhere = changed;
  @override
  void showTheme(FoldTheme theme) => shown.add(theme);
  @override
  void Function()? get reload => null;
}

/// The sizes the tests look at, one for each layout.
const phone = Size(390, 844);
const halves = Size(720, 800);
const side = Size(1000, 800);
const three = Size(1300, 900);

/// The whole app in a window of [size], on [client].
Future<MemoryHistory> showApp(
  WidgetTester tester, {
  required StandInClient client,
  Size size = phone,
  String at = '#/',
  TestDevice? device,
  double textScale = 1,
}) async {
  resize(tester, size);
  tester.platformDispatcher.textScaleFactorTestValue = textScale;
  addTearDown(tester.platformDispatcher.clearAllTestValues);
  final history = MemoryHistory(at);
  await tester.pumpWidget(FoldBotsApp(client: client, history: history, device: device ?? TestDevice()));
  await tester.pumpAndSettle();
  return history;
}

void resize(WidgetTester tester, Size size) {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = size;
  addTearDown(tester.view.reset);
}

/// Loads the app's own fonts, so that text has its real width. Call it in `setUpAll`.
Future<void> loadFonts() async {
  const files = {
    'Figtree': ['figtree-400', 'figtree-600'],
    'Bricolage Grotesque': ['bricolage-grotesque-800'],
    'Geist Mono': ['geist-mono-400'],
  };
  for (final MapEntry(key: family, value: names) in files.entries) {
    final loader = FontLoader(family);
    for (final name in names) {
      loader.addFont(rootBundle.load('assets/fonts/$name.ttf'));
    }
    await loader.load();
  }
}

/// What [event] makes the app build again: every widget that was on screen before it and was rebuilt.
///
/// A screen's test asks this of each event it hears, and expects only what shows the change.
Future<List<Element>> rebuiltBy(WidgetTester tester, void Function() event) async {
  final before = tester.allElements.toSet();
  final rebuilt = <Element>[];
  debugOnRebuildDirtyWidget = (element, _) {
    if (before.contains(element)) rebuilt.add(element);
  };
  try {
    event();
    await tester.pump();
  } finally {
    debugOnRebuildDirtyWidget = null;
  }
  return rebuilt;
}

/// Those of [elements] that are neither [finder]'s own nor under it.
List<Element> outside(List<Element> elements, Finder finder) {
  final inside = finder.evaluate().toSet();
  return [
    for (final element in elements)
      if (!inside.contains(element) && !_isUnder(element, inside)) element,
  ];
}

bool _isUnder(Element element, Set<Element> above) {
  var found = false;
  element.visitAncestorElements((each) => !(found = above.contains(each)));
  return found;
}
