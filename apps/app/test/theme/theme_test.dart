import 'dart:io';
import 'dart:ui';

import 'package:app/theme/theme.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  void deviceIs(Brightness brightness) => binding.platformDispatcher.platformBrightnessTestValue = brightness;
  setUp(() => deviceIs(Brightness.dark));
  tearDown(binding.platformDispatcher.clearAllTestValues);

  ThemeStore open(TestDevice device) {
    final store = ThemeStore(device);
    addTearDown(store.dispose);
    return store;
  }

  test('follows the device until the owner fixes one', () {
    final store = open(TestDevice());
    expect((store.choice, store.now), (ThemeChoice.device, FoldTheme.dark));
    deviceIs(Brightness.light);
    expect(store.now, FoldTheme.light);
    store.choose(ThemeChoice.blue);
    expect(store.now, FoldTheme.blue);
  });

  test('a dark that is fixed is the one to come back to at night', () {
    final store = open(TestDevice())
      ..choose(ThemeChoice.blue)
      ..choose(ThemeChoice.device);
    expect(store.now, FoldTheme.blue);
    store.chooseDark(ThemeChoice.dark);
    expect(store.now, FoldTheme.dark);
  });

  test('keeps the choice under the names of the React app, and takes no other for one', () {
    final device = TestDevice();
    open(device).choose(ThemeChoice.blue);
    expect(device.kept, {'foldbots.theme': 'blue', 'foldbots.dark': 'blue'});
    expect(open(TestDevice(device.kept)).now, FoldTheme.blue);
    expect(open(TestDevice({'foldbots.theme': 'pink', 'foldbots.dark': 'pink'})).now, FoldTheme.dark);
  });

  test('tells the device each theme it shows, and hears another tab', () {
    final device = TestDevice();
    final store = open(device);
    var heard = 0;
    store
      ..addListener(() => heard++)
      ..choose(ThemeChoice.light);
    device.kept['foldbots.theme'] = 'dark';
    device.keptElsewhere!();
    expect(device.shown, [FoldTheme.dark, FoldTheme.light, FoldTheme.dark]);
    expect(heard, 2);
  });

  test('the tokens are what the design says now', () {
    final dart = File(Platform.resolvedExecutable).parent;
    final check = Process.runSync(_dart(dart), ['run', 'tool/tokens.dart', '--check']);
    expect(check.exitCode, 0, reason: '${check.stdout}${check.stderr}\nmise run app-tokens writes them');
  });
}

/// The `dart` of the Flutter that runs the test: the test itself runs in another program, in its cache.
String _dart(Directory from) {
  for (var folder = from; folder.parent.path != folder.path; folder = folder.parent) {
    final dart = File('${folder.path}/dart-sdk/bin/dart');
    if (dart.existsSync()) return dart.path;
  }
  return 'dart';
}
