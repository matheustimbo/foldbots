import 'dart:convert';

import '../generated/look.g.dart';

/// What a bot looks like and how it moves: the data a client stores and sends.
final class FoldieLook {
  const FoldieLook({
    required this.shape,
    required this.paint,
    required this.eyes,
    required this.mouth,
    required this.cheek,
    required this.temperament,
  });

  /// The look these parts draw as now, by their names: a part of version 1 becomes what
  /// packages/foldies/data/look-v1.json says, and a value in both versions means the same part.
  /// Throws a [FormatException] for a name no version has had.
  factory FoldieLook.upgrade({
    required String shape,
    required String paint,
    required String eyes,
    required String mouth,
    required String cheek,
    required String temperament,
  }) {
    T part<T extends Enum>(String name, List<T> values, String value) =>
        (lookV1[name]![value] ?? _named(name, values, value)) as T;
    return FoldieLook(
      shape: part('shape', FoldieShape.values, shape),
      paint: part('paint', FoldiePaint.values, paint),
      eyes: part('eyes', FoldieEyes.values, eyes),
      mouth: part('mouth', FoldieMouth.values, mouth),
      cheek: part('cheek', FoldieCheek.values, cheek),
      temperament: part('temperament', FoldieTemperament.values, temperament),
    );
  }

  /// Validates a look from storage or the wire. A version 1 look is held to version 1's own sets
  /// and returned as the look it draws as now. Throws a [FormatException] for anything else.
  factory FoldieLook.parse(Object? input) {
    if (input is! Map) throw const FormatException('a look is an object');
    for (final key in input.keys) {
      if (key != 'version' && !lookV1.containsKey(key)) {
        throw FormatException('unknown field "$key"');
      }
    }
    final version = input['version'];
    if (version != 1 && version != lookVersion) {
      throw const FormatException('version must be 1 or $lookVersion');
    }
    T part<T extends Enum>(String name, List<T> values) {
      final value = input[name];
      if (version != 1) return _named(name, values, value);
      final now = lookV1[name]![value];
      if (now == null) throw _outside(name, lookV1[name]!.keys);
      return now as T;
    }

    return FoldieLook(
      shape: part('shape', FoldieShape.values),
      paint: part('paint', FoldiePaint.values),
      eyes: part('eyes', FoldieEyes.values),
      mouth: part('mouth', FoldieMouth.values),
      cheek: part('cheek', FoldieCheek.values),
      temperament: part('temperament', FoldieTemperament.values),
    );
  }

  /// Parses a stored look. Input over [lookJsonMaxBytes] UTF-8 bytes is refused before parsing.
  factory FoldieLook.fromJson(String json) {
    // UTF-8 is never shorter than UTF-16 is long, so long strings are refused unread.
    if (json.length > lookJsonMaxBytes || utf8.encode(json).length > lookJsonMaxBytes) {
      throw const FormatException('a stored look is at most $lookJsonMaxBytes bytes');
    }
    return FoldieLook.parse(jsonDecode(json));
  }

  final FoldieShape shape;
  final FoldiePaint paint;
  final FoldieEyes eyes;
  final FoldieMouth mouth;
  final FoldieCheek cheek;
  final FoldieTemperament temperament;

  /// Always the same key order.
  String toJson() => jsonEncode({
    'version': lookVersion,
    'shape': shape.name,
    'paint': paint.name,
    'eyes': eyes.name,
    'mouth': mouth.name,
    'cheek': cheek.name,
    'temperament': temperament.name,
  });

  FoldieLook copyWith({
    FoldieShape? shape,
    FoldiePaint? paint,
    FoldieEyes? eyes,
    FoldieMouth? mouth,
    FoldieCheek? cheek,
    FoldieTemperament? temperament,
  }) => FoldieLook(
    shape: shape ?? this.shape,
    paint: paint ?? this.paint,
    eyes: eyes ?? this.eyes,
    mouth: mouth ?? this.mouth,
    cheek: cheek ?? this.cheek,
    temperament: temperament ?? this.temperament,
  );

  @override
  bool operator ==(Object other) =>
      other is FoldieLook &&
      shape == other.shape &&
      paint == other.paint &&
      eyes == other.eyes &&
      mouth == other.mouth &&
      cheek == other.cheek &&
      temperament == other.temperament;

  @override
  int get hashCode => Object.hash(shape, paint, eyes, mouth, cheek, temperament);

  @override
  String toString() => 'FoldieLook(${toJson()})';
}

FormatException _outside(String part, Iterable<String> names) =>
    FormatException('$part must be one of ${names.join(', ')}');

T _named<T extends Enum>(String part, List<T> values, Object? name) {
  for (final value in values) {
    if (value.name == name) return value;
  }
  throw _outside(part, values.map((v) => v.name));
}
