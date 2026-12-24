int _imul(int a, int b) {
  // Two halves, so that no product passes 2^53: on the web without WebAssembly an int is a double.
  final low = (a & 0xffff) * b;
  final high = ((a >>> 16) * b) & 0xffff;
  return (low + high * 0x10000) & 0xffffffff;
}

/// mulberry32: a 32-bit seeded generator, uniform in [0, 1). The same seed draws the same sequence
/// here and in TypeScript.
double Function() seeded(int seed) {
  var a = seed & 0xffffffff;
  return () {
    a = (a + 0x6d2b79f5) & 0xffffffff;
    var t = _imul(a ^ (a >>> 15), 1 | a);
    t = ((t + _imul(t ^ (t >>> 7), 61 | t)) & 0xffffffff) ^ t;
    return (t ^ (t >>> 14)) / 4294967296;
  };
}

/// A 32-bit FNV-style hash for seeding: per code point, its first UTF-16 unit is xored in, then
/// multiplied by 16777619.
int hash(String s) {
  var h = 2166136261;
  for (final rune in s.runes) {
    final unit = rune > 0xffff ? 0xd800 + ((rune - 0x10000) >> 10) : rune;
    h = _imul(h ^ unit, 16777619);
  }
  return h;
}
