import 'dart:io';

import 'package:app/platform/device_native.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late Directory folder;
  late File file;
  setUp(() {
    folder = Directory.systemTemp.createTempSync('foldbots-device');
    file = File('${folder.path}/files/kept.json');
  });
  tearDown(() => folder.deleteSync(recursive: true));

  test('keeps what it was told until the next time, in a folder it makes', () {
    NativeDevice(file)
      ..keep('foldbots.theme', 'blue')
      ..keep('foldbots.dark', 'blue');
    final next = NativeDevice(file);
    expect((next.read('foldbots.theme'), next.read('foldbots.dark'), next.read('other')), ('blue', 'blue', null));
  });

  test('starts anew from a file that someone broke', () {
    file
      ..createSync(recursive: true)
      ..writeAsStringSync('{"foldbots.theme": "bl');
    final device = NativeDevice(file);
    expect(device.read('foldbots.theme'), isNull);
    device.keep('foldbots.theme', 'light');
    expect(NativeDevice(file).read('foldbots.theme'), 'light');
  });

  test('has it until the app closes where nothing can be kept', () {
    for (final device in [NativeDevice(null), NativeDevice(File('${folder.path}/kept.json/no/kept.json'))]) {
      File('${folder.path}/kept.json').writeAsStringSync('a file where a folder should be');
      device.keep('foldbots.theme', 'light');
      expect(device.read('foldbots.theme'), 'light');
    }
  });

  test('has a folder on every platform, on a phone with no environment', () {
    String? of(String system, [Map<String, String> env = const {}]) => folderOf(system, env: env, container: '/app');
    expect(of('ios'), '/app/Library/Application Support/FoldBots');
    expect(of('android'), '/app/files');
    expect(of('macos', {'HOME': '/home'}), '/home/Library/Application Support/FoldBots');
    expect(of('linux', {'HOME': '/home'}), '/home/.config/foldbots');
    expect(of('linux', {'HOME': '/home', 'XDG_CONFIG_HOME': '/kept'}), '/kept/foldbots');
    expect(of('windows', {'APPDATA': '/data'}), '/data/FoldBots');
    expect(of('linux'), isNull);
  });
}
