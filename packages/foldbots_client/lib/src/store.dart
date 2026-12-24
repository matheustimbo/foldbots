// What a screen listens to: a part of the state that tells its listeners only when it changed.
import 'dart:async';

import 'state.dart';

/// A part of what the client holds. It has the members of Flutter's `ValueListenable`, so a widget
/// takes one through an adapter of four lines (see the README). Two slices of the same part are
/// equal, so a widget may ask for one in each build.
abstract interface class Slice<T> {
  T get value;

  /// [listener] runs after [value] changed to one that is not equal, and never before it returns.
  void addListener(void Function() listener);
  void removeListener(void Function() listener);
}

/// Gives the slices, and wakes who listens to the ones that changed. Only a part that someone
/// listens to costs anything when the state changes.
final class SliceStore {
  SliceStore(this._state);
  ClientState _state;
  final _nodes = <Object, _Node<Object?>>{};

  /// The state as the listeners know it.
  ClientState get state => _state;

  /// The part [read] takes. [key] says which one it is: the same key is the same part. [inputs]:
  /// what [read] looks at, so that it runs only when one of these is another object. [isSame]: when
  /// a new value is nothing new.
  Slice<T> slice<T>(
    Object key,
    T Function(ClientState state) read, {
    List<Object?> Function(ClientState state)? inputs,
    bool Function(T before, T now)? isSame,
  }) => _Slice(this, key, read, inputs, isSame ?? _isEqual);

  /// Shows [state] to the listeners. What each listener reads while they run is already the new.
  void publish(ClientState state) {
    if (identical(state, _state)) return;
    _state = state;
    final woken = [
      for (final node in _nodes.values.toList())
        if (node.refresh(state)) node,
    ];
    for (final node in woken) {
      node.tell();
    }
  }
}

bool _isEqual(Object? before, Object? now) => before == now;

final class _Node<T> {
  _Node(this._of, ClientState state)
    : _seen = _of._inputs?.call(state),
      value = _of._read(state);
  final _Slice<T> _of;
  List<Object?>? _seen;
  T value;
  final listeners = <void Function()>[];

  /// Reads the part again when it may have changed. Returns whether it did.
  bool refresh(ClientState state) {
    final inputs = _of._inputs?.call(state);
    if (inputs != null && _areIdentical(inputs, _seen!)) return false;
    _seen = inputs;
    final now = _of._read(state);
    if (_of._isSame(value, now)) return false;
    value = now;
    return true;
  }

  void tell() {
    for (final listener in listeners.toList()) {
      if (!listeners.contains(listener)) continue; // one before it took it out
      try {
        listener();
      } on Object catch (error, stack) {
        // One that fails keeps the news from no other.
        Zone.current.handleUncaughtError(error, stack);
      }
    }
  }
}

bool _areIdentical(List<Object?> a, List<Object?> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (!identical(a[i], b[i])) return false;
  }
  return true;
}

final class _Slice<T> implements Slice<T> {
  const _Slice(this._store, this._key, this._read, this._inputs, this._isSame);
  final SliceStore _store;
  final Object _key;
  final T Function(ClientState state) _read;
  final List<Object?> Function(ClientState state)? _inputs;
  final bool Function(T before, T now) _isSame;

  _Node<T>? get _node => _store._nodes[_key] as _Node<T>?;

  @override
  T get value {
    final node = _node;
    return node == null ? _read(_store._state) : node.value;
  }

  @override
  void addListener(void Function() listener) {
    final node = _node ?? _Node<T>(this, _store._state);
    _store._nodes[_key] = node;
    node.listeners.add(listener);
  }

  @override
  void removeListener(void Function() listener) {
    final node = _node;
    if (node == null) return;
    node.listeners.remove(listener);
    if (node.listeners.isEmpty) _store._nodes.remove(_key);
  }

  @override
  bool operator ==(Object other) =>
      other is _Slice<T> &&
      identical(other._store, _store) &&
      other._key == _key;
  @override
  int get hashCode => Object.hash(identityHashCode(_store), _key);
}
