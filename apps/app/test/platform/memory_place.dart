import 'dart:async';

import 'package:app/platform/safe/safe_place.dart';

/// A safe place that lasts as long as the object, and fails when a test says so.
final class MemoryPlace implements SafePlace {
  final texts = <String, String>{};
  final asked = <String>[];

  /// What reading, writing and forgetting fail with.
  SafeTrouble? readFails;
  SafeTrouble? writeFails;
  SafeTrouble? forgetFails;

  /// What any of the three throws that is no answer of a safe place: a fault of a program.
  Error? breaks;

  /// Which of the three never answer.
  final hangs = <String>{};

  /// Every answer waits for this.
  Completer<void>? waits;

  Future<void> _ask(String what, SafeTrouble? fails) async {
    asked.add(what);
    if (hangs.contains(what)) await Completer<void>().future;
    await waits?.future;
    if (breaks case final breaks?) throw breaks;
    if (fails != null) throw SafeFailure(fails, -1);
  }

  @override
  Future<String?> read(String service) async {
    await _ask('read', readFails);
    return texts[service];
  }

  @override
  Future<void> write(String service, String text) async {
    await _ask('write', writeFails);
    texts[service] = text;
  }

  @override
  Future<void> forget(String service) async {
    await _ask('forget', forgetFails);
    texts.remove(service);
  }
}
