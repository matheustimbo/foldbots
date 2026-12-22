// Runs the generator's Dart output for the sample schema in schema2code.test.mjs.
// Reads the cases as JSON on stdin, each a frame's text, and prints what the generated code made
// of them.
import 'dart:convert';
import 'dart:io';

import 'package:sample/sample.dart';

void main() {
  final input = jsonDecode(stdin.readLineSync() ?? '') as Map<String, Object?>;
  final cases = input['cases']! as Map<String, Object?>;
  final scan = input['scan']! as Map<String, Object?>;
  String text(String name) => cases[name]! as String;
  Object? value(String name) => jsonDecode(text(name));
  final full = Root.fromText(text('full'));
  final unknownColor = Root.fromText(text('unknownColor'));
  String? errorAt(String name) => _errorAt(() => Root.fromText(text(name)));

  stdout.write(jsonEncode({
    'roundTrip': full.toJson(),
    'contractVersion': contractVersion,
    'connection': [
      subprotocol,
      clientKeyPrefix,
      clientKeyMin,
      clientKeyMax,
      pingAfterMs,
      giveUpAfterMs,
      giveUpAfterMaxMs,
    ],
    'blank': [
      for (final value in input['blank']! as List<Object?>)
        isBlank(value! as String),
    ],
    'size': full.size.toString(),
    'name': full.name,
    'unknownColor': switch (unknownColor.color) {
      ColorUnknown(:final raw) => raw,
      ColorKnown() => null,
    },
    'unknownShape': switch (full.shapes[3]) {
      ShapeUnknown(:final raw) => raw,
      _ => null,
    },
    'noSinceError': errorAt('noSince'),
    'leadingZeroError': errorAt('leadingZero'),
    'circleAsDotError': _errorAt(() => Circle.fromJson(value('circleAsDot'))),
    'nameAstral': Root.fromText(text('nameAstral')).name,
    'nameTooLongError': errorAt('nameTooLong'),
    'ownerTooLongError': errorAt('ownerTooLong'),
    'gridTooLongError': errorAt('gridTooLong'),
    'nestedTooManyError': errorAt('nestedTooMany'),
    'nestedKeyTooLongError': errorAt('nestedKeyTooLong'),
    'scan': {
      for (final MapEntry(:key, value: frame) in scan.entries)
        key: _errorAt(() => Root.fromText(frame! as String)),
    },
    'fractionRadiusError': _errorAt(() => Circle.fromJson(value('wholeDouble'))),
    'wholeRadius': Circle.fromJson({
      ...value('wholeDouble')! as Map<String, Object?>,
      'radius': 3.0,
    }).radius,
    'unknownWhole': switch (Shape.fromJson({'shape': 'blob', 'v': -0.0})) {
      ShapeUnknown(:final raw) => raw,
      _ => null,
    },
    'unknownTooHeavyError': errorAt('unknownTooHeavy'),
    'unknownTooDeepError': errorAt('unknownTooDeep'),
    'unknownFractionError': _errorAt(() => Shape.fromJson({'shape': 'blob', 'v': 1.5})),
    'frames': [
      for (final name in ['frameTick', 'frameAnswer'])
        switch (Frame.fromText(text(name))) {
          Ping(:final tick) => 'ping $tick',
          Pong(:final answer) => 'pong ${answer.value}',
        },
    ],
    'tokenErrors': [
      for (final name in cases.keys.where((name) => name.startsWith('token')))
        errorAt(name),
    ],
    'frameErrors': [
      for (final name in ['frameBoth', 'frameNeither'])
        _errorAt(() => Frame.fromText(text(name))),
    ],
  }));
}

String? _errorAt(void Function() decode) {
  try {
    decode();
  } on ContractDecodeError catch (e) {
    return e.at;
  }
  return null;
}
