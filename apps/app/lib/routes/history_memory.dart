import 'history.dart';

PageHistory deviceHistory() => MemoryHistory();

/// Where there is no address: on a phone or a computer, and in tests.
final class MemoryHistory implements PageHistory {
  MemoryHistory([String hash = '#/']) : _entries = [(hash: hash, cameFrom: null)];

  final List<({String hash, String? cameFrom})> _entries;
  void Function()? _moved;

  int get length => _entries.length;

  @override
  String get hash => _entries.last.hash;
  @override
  String? get cameFrom => _entries.last.cameFrom;
  @override
  void push(String hash, {required String cameFrom}) => _entries.add((hash: hash, cameFrom: cameFrom));
  @override
  void replace(String hash, {required String? cameFrom}) => _entries.last = (hash: hash, cameFrom: cameFrom);
  @override
  void back() {
    if (_entries.length < 2) return;
    _entries.removeLast();
    _moved?.call();
  }

  @override
  void listen(void Function() moved) => _moved = moved;
}
