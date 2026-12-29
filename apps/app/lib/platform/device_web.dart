import 'dart:js_interop';

import '../theme/tokens.g.dart';
import 'device.dart';

ThisDevice openDevice() => _BrowserDevice();

final class _BrowserDevice implements ThisDevice {
  /// What the owner chose and the browser would not keep: it lasts for this visit.
  final _unkept = <String, String>{};

  // A browser set to keep nothing throws at the name itself.
  @override
  String? read(String key) => _unkept[key] ?? stored(key);

  @override
  String? stored(String key) {
    try {
      return _storage.getItem(key);
    } on Object {
      return null;
    }
  }

  @override
  void keep(String key, String value) {
    try {
      _storage.setItem(key, value);
      _unkept.remove(key);
    } on Object {
      _unkept[key] = value;
    }
  }

  @override
  void forget(String key, {String? ifIs}) {
    if (ifIs != null && read(key) != ifIs) return;
    _unkept.remove(key);
    try {
      _storage.removeItem(key);
    } on Object {
      // It kept nothing.
    }
  }

  @override
  void note(String key, String value) {
    try {
      _session.setItem(key, value);
    } on Object {
      // The page comes back without a word.
    }
  }

  @override
  String? takeNote(String key) {
    try {
      final note = _session.getItem(key);
      _session.removeItem(key);
      return note;
    } on Object {
      return null;
    }
  }

  @override
  Future<void> get written => Future.value(); // The browser has it at once.

  static final _ask = ((_Event event) => event.preventDefault()).toJS;

  @override
  void holdLeaving(bool holds) => holds
      ? _window.addEventListener('beforeunload', _ask) // The same one twice is there once.
      : _window.removeEventListener('beforeunload', _ask);

  @override
  void onKeptElsewhere(void Function() changed) => _window.addEventListener('storage', ((JSAny _) => changed()).toJS);

  /// `web/theme.js` says the same before the first frame.
  @override
  void showTheme(FoldTheme theme) {
    final light = theme == FoldTheme.light;
    _say('color-scheme', light ? 'only light' : 'only dark');
    final top = theme.color.top.toARGB32() & 0xFFFFFF;
    _say('theme-color', '#${top.toRadixString(16).padLeft(6, '0')}');
  }

  void _say(String name, String content) =>
      _document.querySelector('meta[name="$name"]')?.setAttribute('content', content);

  @override
  void open(String address) => _window.open(address, '_blank', 'noopener,noreferrer');

  @override
  Null get openStore => null;
  @override
  void Function()? get reload =>
      () => _window.location.reload();
}

@JS('localStorage')
external _Storage get _storage;
@JS('sessionStorage')
external _Storage get _session;
@JS('window')
external _Window get _window;
@JS('document')
external _Document get _document;

extension type _Storage(JSObject _) implements JSObject {
  external String? getItem(String key);
  external void setItem(String key, String value);
  external void removeItem(String key);
}

extension type _Window(JSObject _) implements JSObject {
  external void addEventListener(String type, JSFunction heard);
  external void removeEventListener(String type, JSFunction heard);
  external _Location get location;
  external JSAny? open(String address, String target, String features);
}

extension type _Event(JSObject _) implements JSObject {
  external void preventDefault();
}

extension type _Location(JSObject _) implements JSObject {
  external void reload();
}

extension type _Document(JSObject _) implements JSObject {
  external _Element? querySelector(String selectors);
}

extension type _Element(JSObject _) implements JSObject {
  external void setAttribute(String name, String value);
}
