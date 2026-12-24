import 'dart:io';

import 'package:app/platform/device_native.dart';
import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/service_native.dart';
import 'package:app/platform/start_native.dart';
import 'package:app/words/native_pt_br.dart';
import 'package:app/words/words.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

/// The app itself on a desktop, with nobody at it: it starts as `lib/main.dart` does, presses by what a screen reader
/// would, says each page on a line that starts with `LOOP`, and ends. `tool/pair_loop.sh` starts it, once for each time the
/// owner opens the app. `FOLDBOTS_LOOP_LINK` is the link to type. With none it only looks.
///
/// It forgets what the last loop left, so it does not run in a release, whose names are those of the owner's own app.
Future<void> main() async {
  if (refusal(isRelease: kReleaseMode) case final why?) {
    stderr.writeln('LOOP FAIL $why');
    exit(2);
  }
  WidgetsFlutterBinding.ensureInitialized().ensureSemantics();
  final link = Platform.environment['FOLDBOTS_LOOP_LINK'];
  if (link != null) await _forgetLast();
  await start();
  if (link == null) {
    for (var i = 0; i < 15; i++) {
      SchedulerBinding.instance.scheduleForcedFrame();
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
  } else {
    // The field takes a text once the focus is in it.
    (await _node((data) => data.flagsCollection.isTextField)).act(SemanticsAction.tap);
    (await _node((data) => data.hasAction(SemanticsAction.setText))).act(SemanticsAction.setText, link);
    (await _node(_button(nativeWords.goOn))).act(SemanticsAction.tap);
    (await _node(_button(t.entry.naming.enter))).act(SemanticsAction.tap);
    await _node((data) => data.label.startsWith('bot-coral'));
  }
  debugPrintSynchronously('LOOP ${_page()}');
  exit(0);
}

/// Why the loop does not run. Null: it does.
String? refusal({required bool isRelease}) =>
    isRelease ? "a release keeps under the names of the owner's own app: build it in debug or in profile" : null;

/// What a loop that did not get to its end left.
Future<void> _forgetLast() async {
  final device = openDevice();
  final service = device.read(WayIn.serviceKey);
  if (service == null) return;
  await thisSafePlace().forget(service);
  device.forget(WayIn.serviceKey);
  await device.written;
}

/// On one line.
String _page() =>
    _all().map((node) => node.data.label.replaceAll('\n', ' ')).where((text) => text.isNotEmpty).join(' | ');

typedef _Node = ({SemanticsOwner owner, int id, SemanticsData data});

extension on _Node {
  void act(SemanticsAction action, [Object? args]) => owner.performAction(id, action, args);
}

bool Function(SemanticsData) _button(String label) =>
    (data) => data.label == label && data.hasAction(SemanticsAction.tap);

/// The first that [fits], once the page has it.
Future<_Node> _node(bool Function(SemanticsData) fits) async {
  final end = DateTime.now().add(const Duration(seconds: 15));
  while (DateTime.now().isBefore(end)) {
    // A window that nobody sees draws nothing by itself.
    SchedulerBinding.instance.scheduleForcedFrame();
    await Future<void>.delayed(const Duration(milliseconds: 200));
    for (final node in _all()) {
      if (fits(node.data)) return node;
    }
  }
  debugPrintSynchronously('LOOP FAIL not found on: ${_page()}');
  exit(1);
}

List<_Node> _all() {
  final all = <_Node>[];
  void owners(PipelineOwner from) {
    if (from.semanticsOwner case final owner?) {
      void walk(SemanticsNode node) {
        all.add((owner: owner, id: node.id, data: node.getSemanticsData()));
        node.visitChildren((child) {
          walk(child);
          return true;
        });
      }

      if (owner.rootSemanticsNode case final root?) walk(root);
    }
    from.visitChildren(owners);
  }

  owners(RendererBinding.instance.rootPipelineOwner);
  return all;
}
