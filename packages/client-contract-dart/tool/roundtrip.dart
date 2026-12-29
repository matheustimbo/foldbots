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
  String Function(String) describe,
  Object? Function(String) roundTrip,
});

// Each decoder reads a frame's text. An event or a reply is read as a client reads any frame from
// the service, and must be the envelope recorded.
final _codecs = <String, _Codec>{
  'command': (
    describe: (text) => describeCommand(CommandEnvelope.fromText(text)),
    roundTrip: (text) => CommandEnvelope.fromText(text).toJson(),
  ),
  'event': (
    describe: (text) => describeEvent(_frame<EventEnvelope>(text)),
    roundTrip: (text) => _frame<EventEnvelope>(text).toJson(),
  ),
  'reply': (
    describe: (text) => describeReply(_frame<ReplyEnvelope>(text)),
    roundTrip: (text) => _frame<ReplyEnvelope>(text).toJson(),
  ),
  // The bodies a device sends and reads over HTTP. A label never holds what they carry.
  'pairRequest': (
    describe: (text) {
      PairRequest.fromText(text);
      return 'pairRequest';
    },
    roundTrip: (text) => PairRequest.fromText(text).toJson(),
  ),
  'sessionRequest': (
    describe: (text) {
      SessionRequest.fromText(text);
      return 'sessionRequest';
    },
    roundTrip: (text) => SessionRequest.fromText(text).toJson(),
  ),
  'pairAnswer': (
    describe: (text) {
      PairAnswer.fromText(text);
      return 'pairAnswer';
    },
    roundTrip: (text) => PairAnswer.fromText(text).toJson(),
  ),
  'entryRefused': (
    describe: (text) => describeEntryRefused(EntryRefused.fromText(text)),
    roundTrip: (text) => EntryRefused.fromText(text).toJson(),
  ),
  'fileRequest': (
    describe: (text) {
      FileRequest.fromText(text);
      return 'fileRequest';
    },
    roundTrip: (text) => FileRequest.fromText(text).toJson(),
  ),
};

T _frame<T extends ServiceFrame>(String text) => switch (ServiceFrame.fromText(text)) {
  final T frame => frame,
  _ => throw ContractDecodeError(r'$', 'expected a frame of $T'),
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
        final text = File('$golden/$version/$name.json').readAsStringSync();
        labels[name] = codec.describe(text);
        File('${into.path}/$name.json')
            .writeAsStringSync(jsonEncode(codec.roundTrip(text)));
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
          'accepted: ${codec.describe(_readFrame('$mustReject/$name.json'))}';
    } on ContractDecodeError catch (e) {
      results[name] = 'rejected: $e';
    } on FormatException catch (e) {
      results[name] = 'rejected: $e';
    }
  }
  // A refusal names the bad part, which may hold a lone surrogate. Written as is, it would make
  // the file unreadable for the Rust side, so each result is written as well-formed text.
  File('$out/must-reject.json').writeAsStringSync(
    jsonEncode({
      for (final MapEntry(:key, :value) in results.entries)
        key: String.fromCharCodes([
          for (final r in value.runes) r >= 0xd800 && r <= 0xdfff ? 0xfffd : r,
        ]),
    }),
  );
}

Object? _read(String path) => jsonDecode(File(path).readAsStringSync());

/// A frame is UTF-8 JSON text. `utf8.decode` refuses a byte that is not UTF-8 but drops a leading
/// byte order mark, which JSON does not allow, so the mark is refused first.
String _readFrame(String path) {
  final bytes = File(path).readAsBytesSync();
  if (bytes.length >= 3 &&
      bytes[0] == 0xef &&
      bytes[1] == 0xbb &&
      bytes[2] == 0xbf) {
    throw const FormatException('a frame starts with a byte order mark');
  }
  return utf8.decode(bytes);
}
