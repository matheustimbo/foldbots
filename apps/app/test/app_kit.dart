import 'package:app/app.dart';
import 'package:app/platform/device.dart';
import 'package:app/routes/history_memory.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/table.dart';
import 'package:app/store/select.dart';
import 'package:app/theme/theme.dart';
import 'package:app/ui/toast.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/testing.dart';

export 'kit.dart';

/// A device that keeps things in memory, and notes the themes it was told of.
base class TestDevice implements ThisDevice {
  TestDevice([Map<String, String>? kept]) : kept = {...?kept};
  final Map<String, String> kept;
  final List<FoldTheme> shown = [];
  final List<String> opened = [];
  void Function()? keptElsewhere;

  /// Whether the browser would ask before it leaves the page.
  bool holds = false;

  @override
  String? read(String key) => kept[key];
  @override
  String? stored(String key) => kept[key];
  @override
  void keep(String key, String value) => kept[key] = value;
  @override
  void forget(String key, {String? ifIs}) {
    if (ifIs == null || kept[key] == ifIs) kept.remove(key);
  }

  @override
  Future<void> written = Future.value();
  @override
  void holdLeaving(bool holds) => this.holds = holds;
  @override
  void onKeptElsewhere(void Function() changed) => keptElsewhere = changed;
  @override
  void showTheme(FoldTheme theme) => shown.add(theme);
  @override
  void open(String address) => opened.add(address);

  /// What this tab keeps, and a page loaded again still has.
  final notes = <String, String>{};

  /// Whether the browser lets a page keep a note.
  bool keepsNotes = true;
  @override
  void note(String key, String value) {
    if (keepsNotes) notes[key] = value;
  }

  @override
  String? takeNote(String key) => notes.remove(key);

  /// How often the store was opened. Null: a device whose app comes from none.
  int? visits;

  /// Whether the store opens.
  bool hasStore = true;
  @override
  Future<bool> Function()? get openStore => switch (visits) {
    null => null,
    _ => () async {
      visits = visits! + 1;
      return hasStore;
    },
  };

  /// How often the page was loaded again. Null: a device that cannot.
  int? reloads;
  @override
  void Function()? get reload => switch (reloads) {
    null => null,
    _ => () => reloads = reloads! + 1,
  };
}

/// The sizes the tests look at, one for each layout.
const phone = Size(390, 844);
const halves = Size(720, 800);
const side = Size(1000, 800);
const three = Size(1300, 900);

/// The whole app in a window of [size], on [client]. With [moves] the faces move and the pages slide, and
/// `pumpAndSettle` never ends: such a test pumps the time it needs.
Future<MemoryHistory> showApp(
  WidgetTester tester, {
  required FakeClient client,
  Size size = phone,
  String at = '#/',
  TestDevice? device,
  double textScale = 1,
  bool moves = false,
}) async {
  resize(tester, size);
  tester.platformDispatcher.textScaleFactorTestValue = textScale;
  if (!moves) {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(reduceMotion: true);
  }
  addTearDown(tester.platformDispatcher.clearAllTestValues);
  // With the real clock: a part that a test waits for on its own comes to no test after it.
  await tester.runAsync(() => everyPart.map((part) => part.fetch()).wait);
  final history = MemoryHistory(at);
  await tester.pumpWidget(FoldBotsApp(client: client, history: history, device: device ?? TestDevice()));
  moves ? await tester.pump(const Duration(seconds: 1)) : await tester.pumpAndSettle();
  return history;
}

extension AppOf on WidgetTester {
  AppRouter get router => widget<RouterScope>(find.byType(RouterScope)).router;
}

/// What the app says in passing.
Toaster toasterOf(WidgetTester tester) => tester.widget<ToastLayer>(find.byType(ToastLayer)).toaster;

void resize(WidgetTester tester, Size size) {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = size;
  addTearDown(tester.view.reset);
}

/// Loads the letters that the web build brings, in the place of the system's, so that text has a real width. Call it in `setUpAll`.
Future<void> loadFonts() async {
  const files = {
    'system-ui': ['figtree-400', 'figtree-600'],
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

/// One control on an empty screen, with what the app gives to all of them. For what a control does by itself.
Future<TestDevice> showWidget(
  WidgetTester tester,
  Widget child, {
  Size size = phone,
  FakeClient? client,
  double textScale = 1,
}) async {
  final device = TestDevice();
  tester.platformDispatcher.textScaleFactorTestValue = textScale;
  addTearDown(tester.platformDispatcher.clearAllTestValues);
  resize(tester, size);
  final themes = ThemeStore(device);
  addTearDown(themes.dispose);
  final toaster = Toaster();
  addTearDown(toaster.dispose);
  await tester.pumpWidget(
    WidgetsApp(
      color: const Color(0xFF000000),
      builder: (context, _) => Themed(
        store: themes,
        child: ClientScope(
          client: client ?? FakeClient(),
          child: DeviceScope(
            device: device,
            child: ToastLayer(
              toaster: toaster,
              child: Overlay.wrap(child: Center(child: child)),
            ),
          ),
        ),
      ),
    ),
  );
  return device;
}

/// Puts the focus on the first control in [finder], as Tab would.
void focusIn(WidgetTester tester, Finder finder) {
  final focus = find.descendant(
    of: finder,
    matching: find.byWidgetPredicate((widget) => widget is Focus && widget.focusNode != null),
  );
  tester.widget<Focus>(focus.first).focusNode!.requestFocus();
}

/// Whether [text] is on screen to be seen, and not only there for its room.
bool visible(WidgetTester tester, String text) => find.text(text).evaluate().any((element) {
  final around = element.findAncestorWidgetOfExactType<Visibility>();
  return around == null || around.visible;
});

/// A field to write in, with nothing of the app's around it.
class TextFieldForTest extends StatefulWidget {
  const TextFieldForTest(this.focus, {super.key});
  final FocusNode focus;

  @override
  State<TextFieldForTest> createState() => _TextFieldForTestState();
}

class _TextFieldForTestState extends State<TextFieldForTest> {
  final _text = TextEditingController();

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => EditableText(
    controller: _text,
    focusNode: widget.focus,
    style: const TextStyle(),
    cursorColor: const Color(0xFF000000),
    backgroundCursorColor: const Color(0xFF000000),
  );
}
