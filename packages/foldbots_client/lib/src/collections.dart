// Changes to lists, maps and sets that nobody changes in place. What did not change is the same object.

extension Changed<K, V> on Map<K, V> {
  Map<K, V> plus(K key, V value) => {...this, key: value};

  Map<K, V> minus(K key) => containsKey(key) ? ({...this}..remove(key)) : this;

  Map<K, V> only(bool Function(K key, V value) keep) => {
    for (final MapEntry(:key, :value) in entries)
      if (keep(key, value)) key: value,
  };
}

extension ChangedSet<T> on Set<T> {
  Set<T> minus(T value) => contains(value) ? ({...this}..remove(value)) : this;
}

extension Found<T> on Iterable<T> {
  T? find(bool Function(T each) match) {
    for (final each in this) {
      if (match(each)) return each;
    }
    return null;
  }
}

/// The same things in the same order.
bool sameList<T>(List<T>? a, List<T>? b) {
  if (identical(a, b)) return true;
  if (a == null || b == null || a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// [all] in the order of [by]. What is equal keeps its place, which `List.sort` does not promise.
List<T> sortedBy<T>(Iterable<T> all, int Function(T a, T b) by) {
  final indexed = all.indexed.toList()
    ..sort((a, b) {
      final order = by(a.$2, b.$2);
      return order != 0 ? order : a.$1.compareTo(b.$1);
    });
  return [for (final (_, each) in indexed) each];
}
