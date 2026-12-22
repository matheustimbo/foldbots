// The rules no frame carries, against cases.json: which texts are blank, which close reasons this
// build knows, which devices leave when one is removed, and what a client does with the answer to
// `makeDeviceLink`. The last two read their devices and replies with the generated decoder.
//
//   dart run tool/cases.dart <cases.json>

import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// Who leaves when [named] is removed: it, then its chain in the order of the list. A pass that
/// finds nobody new ends it, so a loop does too.
List<String> leaving(List<Device> devices, String named) {
  final gone = {named};
  for (var before = 0; before != gone.length;) {
    before = gone.length;
    for (final d in devices) {
      if (gone.contains(d.addedBy?.value)) gone.add(d.clientId.value);
    }
  }
  return [
    named,
    for (final d in devices)
      if (d.clientId.value != named && gone.contains(d.clientId.value))
        d.clientId.value,
  ];
}

/// The devices whose author the list does not have.
List<String> ofUnknownAuthor(List<Device> devices) {
  final ids = {for (final d in devices) d.clientId.value};
  return [
    for (final d in devices)
      if (d.addedBy case final by? when !ids.contains(by.value))
        d.clientId.value,
  ];
}

/// What a client does with the answer to `makeDeviceLink`, by whether the owner still waits.
String next(Reply reply, bool waiting) => switch (reply) {
  DeviceLinkMade() => waiting ? 'show' : 'endLink',
  _ when !waiting => 'nothing',
  CommandAccepted() => 'makeAnother',
  CommandRejected(reason: CommandRejectionKnown.busy) => 'sendAgain',
  _ => 'sayWhy',
};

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
  final removals = (cases['removals']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final answers = (cases['linkAnswers']! as List<Object?>)
      .cast<Map<String, Object?>>();
  List<Device> devicesOf(Map<String, Object?> one) => [
    for (final d in one['devices']! as List<Object?>) Device.fromJson(d),
  ];
  final wrong = <String>[
    if ([blank, known, removals, answers].any((list) => list.isEmpty))
      'no case',
    for (final one in blank)
      if (isBlank(one['text']! as String) != one['blank'])
        'blank ${jsonEncode(one['text'])}',
    for (final one in known)
      if (CloseReason.fromJson(one['reason']) is! CloseReasonKnown)
        'known ${one['reason']}',
    for (final reason in reasons['unknown']! as List<Object?>)
      if (CloseReason.fromJson(reason) is! CloseReasonUnknown)
        'unknown $reason',
    for (final one in removals)
      if (jsonEncode(leaving(devicesOf(one), one['remove']! as String)) !=
              jsonEncode(one['leave']) ||
          jsonEncode(ofUnknownAuthor(devicesOf(one))) !=
              jsonEncode(one['unknownAuthor']))
        'removal: ${one['about']}',
    for (final one in answers)
      if (next(Reply.fromJson(one['reply']), one['waiting']! as bool) !=
          one['then'])
        'answer: ${one['about']}',
  ];
  if (wrong.isNotEmpty) {
    stderr.writeln('FAIL dart cases: ${wrong.join(', ')}');
    exit(1);
  }
  print(
    '   ok: dart agrees on ${blank.length} texts, ${known.length} close reasons, '
    '${removals.length} removals, and ${answers.length} answers to makeDeviceLink',
  );
}
