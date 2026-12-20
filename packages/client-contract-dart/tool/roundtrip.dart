// Decodes every recorded fixture with the generated Dart, encodes it again, and writes the
// result and the kinds it decoded to, for `client-contract verify` to compare with Rust. Then
// decodes every input of the must-reject corpus and writes whether it was refused.
//
//   dart run tool/roundtrip.dart <golden-dir> <must-reject-dir> <out-dir>

import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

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
  if (args.length != 3) {
    stderr.writeln(
      'usage: dart run tool/roundtrip.dart <golden-dir> <must-reject-dir> <out-dir>',
    );
    exit(2);
  }
  final [golden, mustReject, out] = args;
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

  final manifest = _read('$mustReject/manifest.json') as Map<String, Object?>;
  final cases = manifest['cases'] as Map<String, Object?>;
  final results = <String, String>{};
  for (final MapEntry(key: name, value: entry) in cases.entries) {
    final codec = _codecs[(entry as Map<String, Object?>)['envelope']]!;
    // Only a refusal counts. Any other error is a bug in the decoder and stops the run.
    try {
      results[name] =
          'accepted: ${codec.describe(_read('$mustReject/$name.json'))}';
    } on ContractDecodeError catch (e) {
      results[name] = 'rejected: $e';
    } on FormatException catch (e) {
      results[name] = 'rejected: $e';
    }
  }
  File('$out/must-reject.json').writeAsStringSync(jsonEncode(results));
}

Object? _read(String path) => jsonDecode(File(path).readAsStringSync());
