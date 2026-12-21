// Runs the generator's Dart output for the sample schema in schema2code.test.mjs.
// Reads the cases as JSON on stdin and prints what the generated code made of them.
import 'dart:convert';
import 'dart:io';

import 'package:sample/sample.dart';

void main() {
  final cases = jsonDecode(stdin.readLineSync() ?? '') as Map<String, Object?>;
  final full = Root.fromJson(cases['full']);
  final unknownColor = Root.fromJson(cases['unknownColor']);
  String? errorAt(String name) {
    try {
      Root.fromJson(cases[name]);
    } on ContractDecodeError catch (e) {
      return e.at;
    }
    return null;
  }

  stdout.write(jsonEncode({
    'roundTrip': full.toJson(),
    'contractVersion': contractVersion,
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
    'circleAsDotError': _errorAt(() => Circle.fromJson(cases['circleAsDot'])),
    'nameAstral': Root.fromJson(cases['nameAstral']).name,
    'nameTooLongError': errorAt('nameTooLong'),
    'ownerTooLongError': errorAt('ownerTooLong'),
    'gridTooLongError': errorAt('gridTooLong'),
    'nestedTooManyError': errorAt('nestedTooMany'),
    'nestedKeyTooLongError': errorAt('nestedKeyTooLong'),
    'loneSurrogateError': errorAt('loneSurrogate'),
    'tooDeepError': errorAt('tooDeep'),
    'fractionRadiusError':
        _errorAt(() => Circle.fromJson(cases['wholeDouble'])),
    'wholeRadius': Circle.fromJson({
      ...cases['wholeDouble']! as Map<String, Object?>,
      'radius': 3.0,
    }).radius,
    'unknownWhole': switch (Root.fromJson({
      ...cases['full']! as Map<String, Object?>,
      'shapes': [
        {'shape': 'blob', 'v': -0.0},
      ],
    }).shapes[0]) {
      ShapeUnknown(:final raw) => raw,
      _ => null,
    },
    'unknownTooHeavyError': errorAt('unknownTooHeavy'),
    'unknownTooDeepError': errorAt('unknownTooDeep'),
    'unknownFractionError': errorAt('unknownFraction'),
    'frames': [
      for (final name in ['frameTick', 'frameAnswer'])
        switch (Frame.fromJson(cases[name])) {
          Ping(:final tick) => 'ping $tick',
          Pong(:final answer) => 'pong ${answer.value}',
        },
    ],
    'frameErrors': [
      for (final name in ['frameBoth', 'frameNeither'])
        _errorAt(() => Frame.fromJson(cases[name])),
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
