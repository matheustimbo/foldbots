// Reads every frame of the differential set with the generated Dart and writes whether each was
// taken, for `client-contract differential` to compare with the rule and with Rust.
//
//   dart run tool/differential.dart <cases.json> <out.json>

import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

void main(List<String> args) {
  if (args.length != 2) {
    stderr.writeln('usage: dart run tool/differential.dart <cases.json> <out.json>');
    exit(2);
  }
  final [from, out] = args;
  final input = jsonDecode(File(from).readAsStringSync()) as Map<String, Object?>;
  final results = <String, String>{};
  for (final entry in input['cases']! as List<Object?>) {
    final c = entry! as Map<String, Object?>;
    final text = c['text']! as String;
    // Only a refusal counts. Any other error is a bug in the decoder and stops the run.
    try {
      if (c['envelope'] == 'command') {
        CommandEnvelope.fromText(text);
      } else {
        ServiceFrame.fromText(text);
      }
      results[c['name']! as String] = 'accepted';
    } on ContractDecodeError {
      results[c['name']! as String] = 'rejected';
    }
  }
  File(out).writeAsStringSync(jsonEncode(results));
}
