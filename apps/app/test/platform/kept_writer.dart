import 'dart:io';

import 'package:app/platform/kept_file.dart';

/// Another copy of the app, for `device_native_test.dart`. `write <file> <its name> <how many>` says that it is ready,
/// waits for a line, and keeps that many texts under names of its own, each in a write of its own. `hold <file>` stands
/// still in the middle of a write for twice as long as anyone waits.
Future<void> main(List<String> args) async {
  switch (args) {
    case ['write', final path, final name, final many]:
      final kept = KeptFile(File(path));
      stdout.writeln('ready');
      stdin.readLineSync();
      for (var i = 0; i < int.parse(many); i++) {
        kept.change('$name $i', 'x');
        await kept.written;
      }
    case ['hold', final path]:
      final lock = File('$path.lock')..createSync(recursive: true);
      lock.openSync(mode: FileMode.append).lockSync();
      stdout.writeln('ready');
      await stdout.flush();
      sleep(KeptFile.patience * 2);
  }
}
