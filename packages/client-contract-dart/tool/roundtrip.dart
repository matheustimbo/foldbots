// Decodes every recorded fixture with the generated Dart, encodes it again, and writes the
// result and the kinds it decoded to, for `client-contract verify` to compare with Rust.
//
//   dart run tool/roundtrip.dart <golden-dir> <out-dir>

import 'dart:convert';
import 'dart:io';

import 'package:t3_bots_client_contract/t3_bots_client_contract.dart';

import 'describe.dart';

typedef _Codec = ({
  String Function(Object?) describe,
  Object? Function(Object?) roundTrip,
});

final _codecs = <String, _Codec>{
  'command': (
    describe: (j) => describeCommand(CommandEnvelope.fromJson(j)),
    roundTrip: (j) => CommandEnvelope.fromJson(j).toJson(),
  ),
  'event': (
    describe: (j) => describeEvent(EventEnvelope.fromJson(j)),
    roundTrip: (j) => EventEnvelope.fromJson(j).toJson(),
  ),
};

void main(List<String> args) {
  if (args.length != 2) {
    stderr.writeln(
      'usage: dart run tool/roundtrip.dart <golden-dir> <out-dir>',
    );
    exit(2);
  }
  final [golden, out] = args;
  final versions = Directory(golden)
      .listSync()
      .whereType<Directory>()
      .map((d) => d.uri.pathSegments.lastWhere((s) => s.isNotEmpty))
      .where((name) => RegExp(r'^v\d+$').hasMatch(name));
  for (final version in versions) {
    final into = Directory('$out/$version')..createSync(recursive: true);
    final manifest =
        _read('$golden/$version/manifest.json') as Map<String, Object?>;
    final fixtures = manifest['fixtures'] as Map<String, Object?>;
    final labels = <String, String>{};
    for (final MapEntry(key: name, value: entry) in fixtures.entries) {
      final codec = _codecs[(entry as Map<String, Object?>)['envelope']]!;
      try {
        final json = _read('$golden/$version/$name.json');
        labels[name] = codec.describe(json);
        File('${into.path}/$name.json')
            .writeAsStringSync(jsonEncode(codec.roundTrip(json)));
      } on Object catch (e) {
        labels[name] = 'error: $e';
      }
    }
    File('${into.path}/labels.json').writeAsStringSync(jsonEncode(labels));
  }
}

Object? _read(String path) => jsonDecode(File(path).readAsStringSync());
