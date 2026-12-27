import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:app/platform/device_native.dart';
import 'package:app/platform/kept_file.dart';
import 'package:app/platform/kept_text.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late Directory folder;
  late File file;
  setUp(() {
    folder = Directory.systemTemp.createTempSync('foldbots-device');
    file = File('${folder.path}/files/kept.json');
  });
  tearDown(() => folder.deleteSync(recursive: true));

  Future<Process> anotherCopy(List<String> does) => Process.start(
    '${Platform.environment['FLUTTER_ROOT']}/bin/cache/dart-sdk/bin/dart',
    ['test/platform/kept_writer.dart', ...does],
  );

  test('keeps what it was told until the next time, in a folder it makes', () async {
    final device = NativeDevice(file)
      ..keep('foldbots.theme', 'light')
      ..keep('foldbots.dark', 'blue')
      ..keep('foldbots.theme', 'blue');
    expect(device.read('foldbots.theme'), 'blue', reason: 'at once');
    await device.written;
    final next = NativeDevice(file);
    expect((next.read('foldbots.theme'), next.read('foldbots.dark'), next.read('other')), ('blue', 'blue', null));
  });

  test('has it in the file at once: an app killed right after loses nothing', () {
    final device = NativeDevice(file)..keep('foldbots.newBot', 'a draft and its command');
    expect(NativeDevice(file).read('foldbots.newBot'), 'a draft and its command');
    device.forget('foldbots.newBot');
    expect(NativeDevice(file).read('foldbots.newBot'), isNull);
  });

  group('what a copy that died halfway through a write left', () {
    late File left;
    setUp(() {
      NativeDevice(file).keep('foldbots.theme', 'blue');
      left = File('${file.path}.4242.new')..writeAsStringSync('{"foldbots.newBot": "a dr');
    });

    test('goes at the next start, and nothing else does', () {
      final other = File('${file.parent.path}/another.new')..writeAsStringSync('x');
      expect(NativeDevice(file).read('foldbots.theme'), 'blue');
      expect((left.existsSync(), other.existsSync()), (false, true));
    });

    test('goes when something is forgotten, as when the device is removed', () {
      left.deleteSync();
      final device = NativeDevice(file);
      left.writeAsStringSync('{"foldbots.newBot": "a dr');
      device.forget('foldbots.newBot');
      expect(left.existsSync(), isFalse);
    });

    test('stays while another copy writes, whose own it may be', () async {
      final still = await anotherCopy(['hold', file.path]);
      addTearDown(still.kill);
      expect(await still.stdout.transform(utf8.decoder).first, contains('ready'));
      NativeDevice(file);
      expect(left.existsSync(), isTrue);
    });
  });

  test('starts anew from a file that someone broke', () async {
    file
      ..createSync(recursive: true)
      ..writeAsStringSync('{"foldbots.theme": "bl');
    final device = NativeDevice(file);
    expect(device.read('foldbots.theme'), isNull);
    device.keep('foldbots.theme', 'light');
    await device.written;
    expect(NativeDevice(file).read('foldbots.theme'), 'light');
  });

  test('two copies of the app open at once lose nothing of each other, and bring nothing back', () async {
    final one = NativeDevice(file)..keep('foldbots.theme', 'light');
    await one.written;
    final other = NativeDevice(file);
    one.keep('foldbots.newBot', 'a draft');
    await one.written;
    other.keep('foldbots.theme', 'blue');
    await other.written;
    String? kept(String key) => NativeDevice(file).read(key);
    expect((kept('foldbots.newBot'), kept('foldbots.theme')), ('a draft', 'blue'));
    one.forget('foldbots.newBot');
    await one.written;
    other.keep('foldbots.dark', 'blue');
    await other.written;
    expect((kept('foldbots.newBot'), kept('foldbots.dark')), (null, 'blue'));
    one.keep('foldbots.newChannel', 'kept after the other copy opened');
    await one.written;
    other.forget('foldbots.newChannel');
    await other.written;
    expect(kept('foldbots.newChannel'), isNull);
  });

  test('says what another copy of the app keeps now, and not what was there at the start', () async {
    final one = keptText(NativeDevice(file), 'foldbots.newBot');
    final other = keptText(NativeDevice(file), 'foldbots.newBot');
    one.write('a draft');
    expect(other.read(), 'a draft');
    other.write('a newer one');
    expect(one.read(), 'a newer one');
    other.write(null);
    expect(one.read(), isNull);

    // What waits for another copy to end its write is as good as kept.
    final still = await anotherCopy(['hold', file.path]);
    addTearDown(still.kill);
    expect(await still.stdout.transform(utf8.decoder).first, contains('ready'));
    one.write('written later');
    expect((one.read(), other.read()), ('written later', null));
    await one.written!();
    expect((one.read(), other.read()), ('written later', 'written later'));
  });

  group('a change that the system refused', () {
    // Where a write puts the text first.
    late Directory inTheWay;
    setUp(() {
      NativeDevice(file).keep('foldbots.newBot', 'asked');
      inTheWay = Directory('${file.path}.$pid.new')..createSync();
    });

    test('is made as soon as the text is asked for again, once it can be', () {
      final device = NativeDevice(file)..keep('foldbots.newBot', 'a draft');
      expect((device.read('foldbots.newBot'), device.stored('foldbots.newBot')), ('a draft', 'asked'));
      inTheWay.deleteSync();
      expect(device.stored('foldbots.newBot'), 'a draft');
      expect(NativeDevice(file).read('foldbots.newBot'), 'a draft');
    });

    test('never takes the place of what another copy wrote since', () async {
      final device = NativeDevice(file)
        ..keep('foldbots.newBot', 'a draft')
        ..keep('foldbots.newChannel', 'a channel');
      inTheWay.deleteSync();
      NativeDevice(file).keep('foldbots.newBot', 'asked by the other');
      device.keep('foldbots.theme', 'blue');
      await device.written;
      final next = NativeDevice(file);
      expect(
        [
          for (final key in ['newBot', 'newChannel', 'theme']) next.read('foldbots.$key'),
        ],
        ['asked by the other', 'a channel', 'blue'],
      );
      expect(device.stored('foldbots.newBot'), 'asked by the other');
      device.keep('foldbots.newBot', 'typed over it');
      expect(NativeDevice(file).read('foldbots.newBot'), 'typed over it');
    });
  });

  test('a change that waited for another copy leaves what that copy wrote', () async {
    final device = NativeDevice(file)..keep('foldbots.newBot', 'a draft');
    final still = await anotherCopy(['hold', file.path]);
    addTearDown(still.kill);
    expect(await still.stdout.transform(utf8.decoder).first, contains('ready'));
    device.keep('foldbots.newBot', 'a longer draft');
    file.writeAsStringSync('{"foldbots.newBot": "asked by the other"}');
    device.keep('foldbots.newBot', 'a draft longer still');
    await device.written;
    expect(device.stored('foldbots.newBot'), 'asked by the other');
  });

  test('a file that cannot be read now is not an empty one, and is not written over', () {
    final device = NativeDevice(file)..keep('foldbots.newBot', 'asked');
    final aside = file.renameSync('${file.path}.aside');
    Directory(file.path).createSync();
    expect(() => device.stored('foldbots.newBot'), throwsA(isA<FileSystemException>()));
    device.keep('foldbots.theme', 'blue');
    Directory(file.path).deleteSync();
    aside.renameSync(file.path);
    expect((device.stored('foldbots.newBot'), device.stored('foldbots.theme')), ('asked', 'blue'));
  });

  // Two processes, and not two isolates: the lock is between processes.
  test('two copies of the app that write at the same time lose nothing', () async {
    const many = 300;
    final copies = [
      for (final name in ['one', 'other']) await anotherCopy(['write', file.path, name, '$many']),
    ];
    final said = [for (final copy in copies) StreamIterator(copy.stdout)];
    final wrong = [for (final copy in copies) copy.stderr.transform(utf8.decoder).join()];
    for (final (i, copy) in said.indexed) {
      if (!await copy.moveNext()) fail('a copy did not start: ${await wrong[i]}');
    }
    for (final copy in copies) {
      copy.stdin.writeln();
    }
    for (final (i, copy) in copies.indexed) {
      expect(await copy.exitCode, 0, reason: await wrong[i]);
    }
    final kept = NativeDevice(file);
    final lost = [
      for (final name in ['one', 'other'])
        for (var i = 0; i < many; i++)
          if (kept.read('$name $i') == null) '$name $i',
    ];
    expect(lost, isEmpty);
    expect(
      file.parent.listSync().map((it) => it.uri.pathSegments.last),
      unorderedEquals(['kept.json', 'kept.json.lock']),
    );
  });

  testWidgets('a copy that stands still in the middle of a write holds no frame, and is not waited for long', (
    tester,
  ) async {
    await tester.runAsync(() async {
      final still = await anotherCopy(['hold', file.path]);
      addTearDown(still.kill);
      expect(await still.stdout.transform(utf8.decoder).first, contains('ready'));
      // How long the app holds the thread that draws, and when the last try began after which it waited more. Both are
      // its own doing: a slow computer draws fewer frames, and that says nothing of the app.
      final (held, waited) = (Stopwatch(), Stopwatch());
      var (tryBegan, lastWait) = (Duration.zero, Duration.zero);
      T holds<T>(T Function() does) {
        held.start();
        try {
          return does();
        } finally {
          held.stop();
        }
      }

      final timed = Zone.current.fork(
        specification: ZoneSpecification(
          createTimer: (_, parent, zone, duration, does) {
            lastWait = tryBegan;
            return parent.createTimer(zone, duration, () {
              tryBegan = waited.elapsed;
              holds(does);
            });
          },
        ),
      );
      final all = Stopwatch()..start();
      final device = timed.run(() => holds(() => NativeDevice(file)..keep('foldbots.theme', 'blue')));
      waited.start(); // After the app's own clock: what is over here is over there.
      var isWritten = false;
      unawaited(device.written.then((_) => isWritten = true));
      var frames = 0;
      while (!isWritten) {
        await tester.pumpWidget(SizedBox(width: frames.toDouble()));
        frames++;
        if (frames == 1) {
          expect(isWritten, isFalse, reason: 'the other copy still stands there');
          timed.run(() => holds(() => device.keep('foldbots.theme', 'light')));
        }
        await Future<void>.delayed(const Duration(milliseconds: 16));
      }
      expect(held.elapsed, lessThan(all.elapsed ~/ 2), reason: 'the frames have the rest');
      expect(waited.elapsed, greaterThan(KeptFile.patience * 0.9), reason: 'it does wait for the other copy');
      expect(lastWait, lessThanOrEqualTo(KeptFile.patience), reason: 'and no longer, also for what is kept meanwhile');
      expect(NativeDevice(file).read('foldbots.theme'), 'light', reason: 'what was kept last');
    });
  });

  test('writes later what could not be written at once, beside what is there by then', () async {
    final folderInTheWay = Directory(file.path)..createSync(recursive: true);
    final device = NativeDevice(file)
      ..keep('foldbots.newBot', 'a draft')
      ..forget('foldbots.dark');
    await device.written;
    folderInTheWay.deleteSync();
    file.writeAsStringSync('{"foldbots.dark": "blue", "foldbots.theme": "blue"}');
    expect((device.read('foldbots.newBot'), device.read('foldbots.dark')), ('a draft', null));
    device.keep('foldbots.other', 'x');
    await device.written;
    final next = NativeDevice(file);
    expect(
      [
        for (final key in ['newBot', 'dark', 'theme', 'other']) next.read('foldbots.$key'),
      ],
      ['a draft', 'blue', 'blue', 'x'], // What came there since stays.
    );
  });

  test('has it until the app closes where nothing can be kept', () async {
    for (final device in [NativeDevice(null), NativeDevice(File('${folder.path}/kept.json/no/kept.json'))]) {
      File('${folder.path}/kept.json').writeAsStringSync('a file where a folder should be');
      device.keep('foldbots.theme', 'light');
      await device.written;
      expect(device.read('foldbots.theme'), 'light');
    }
  });

  group('the folder', () {
    const home = {'HOME': '/home', 'APPDATA': '/data'};
    String? of(String system, {Map<String, String> env = home, bool trial = false}) =>
        folderOf(system, env: env, container: '/app', trial: trial);

    test('of a release is on every platform, on a phone with no environment', () {
      expect(of('ios', env: {}), '/app/Library/Application Support/FoldBots');
      expect(of('android', env: {}), '/app/files');
      expect(of('macos'), '/home/Library/Application Support/FoldBots');
      expect(of('linux'), '/home/.config/foldbots');
      expect(of('linux', env: {'HOME': '/home', 'XDG_CONFIG_HOME': '/kept'}), '/kept/foldbots');
      expect(of('windows'), '/data/FoldBots');
      expect(of('linux', env: {}), isNull);
    });

    test('of any other build is another one, which is not in it either', () {
      for (final system in ['ios', 'android', 'macos', 'linux', 'windows']) {
        final (real, trial) = (of(system)!, of(system, trial: true)!);
        expect(File('$trial/kept.json').path, isNot(File('$real/kept.json').path), reason: system);
        expect(trial, contains('trial'), reason: system);
      }
      expect(of('linux', env: {'XDG_CONFIG_HOME': '/kept'}, trial: true), '/kept/foldbots-trial');
      expect(of('linux', env: {}, trial: true), isNull);
    });

    test('of this build, which is no release, is the one for trials', () {
      expect(thisFolder(), contains('trial'));
    });
  });
}
