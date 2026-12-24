import 'package:characters/characters.dart';

/// Longest bot name, in characters as a reader sees them, that a label carries whole.
const nameLimit = 40;

final _spaces = RegExp(r'\s+');

/// The name a label reads: trimmed, [unnamed] when empty, cut with an ellipsis past [limit]
/// characters.
String boundedName(String name, String unnamed, {int limit = nameLimit}) {
  final clean = name.replaceAll(_spaces, ' ').trim();
  if (clean.isEmpty) return unnamed;
  final chars = clean.characters;
  return chars.length > limit ? '${chars.take(limit - 1).string.trimRight()}…' : clean;
}
