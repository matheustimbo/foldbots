// The rules no frame carries, against cases.json: which texts are blank, and which close reasons
// this build knows.
//
//   dart run tool/cases.dart <cases.json>

import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

void main(List<String> args) {
  if (args.length != 1) {
    stderr.writeln('usage: dart run tool/cases.dart <cases.json>');
    exit(2);
  }
  final cases =
      jsonDecode(File(args.single).readAsStringSync()) as Map<String, Object?>;
  final blank = (cases['blank']! as List<Object?>).cast<Map<String, Object?>>();
  final reasons = cases['closeReasons']! as Map<String, Object?>;
  final known = (reasons['known']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final wrong = <String>[
    if (blank.isEmpty || known.isEmpty) 'no case',
    for (final one in blank)
      if (isBlank(one['text']! as String) != one['blank'])
        'blank ${jsonEncode(one['text'])}',
    for (final one in known)
      if (CloseReason.fromJson(one['reason']) is! CloseReasonKnown)
        'known ${one['reason']}',
    for (final reason in reasons['unknown']! as List<Object?>)
      if (CloseReason.fromJson(reason) is! CloseReasonUnknown)
        'unknown $reason',
  ];
  if (wrong.isNotEmpty) {
    stderr.writeln('FAIL dart cases: ${wrong.join(', ')}');
    exit(1);
  }
  print(
    '   ok: dart agrees on ${blank.length} texts and ${known.length} close reasons',
  );
}
