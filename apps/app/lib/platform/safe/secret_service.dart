import 'dart:convert';
import 'dart:ffi';
import 'dart:isolate';

import 'safe_place.dart';

/// Linux: the Secret Service of the desktop (GNOME Keyring, KWallet), through libsecret.
///
/// - One item for each service, in the default collection, which the login of the owner opens. The item has two
///   attributes, which are not secret: `service`, the origin, and the schema's name, `dev.foldbots.app.credential`, or
///   `dev.foldbots.app.trial` in a build that is not a release.
/// - The library is opened as the app runs, and not linked: without it the app starts, and says that it has no safe
///   place. Nothing is ever written anywhere else.
/// - Each call is made in an isolate of its own: it waits for the keyring, and for the owner to unlock it.
/// - An item is looked for before it is read. A keyring that the owner did not unlock gives no text and no error, and
///   that must not pass for a device that keeps nothing.
/// - Of an error only that there was one is told. Its text is dropped, for it may name the item.
final class SecretServicePlace implements SafePlace {
  const SecretServicePlace({this.library = 'libsecret-1.so.0'});
  final String library;

  @override
  Future<String?> read(String service) => _with(library, (secrets) => secrets.read(service));
  @override
  Future<void> write(String service, String text) => _with(library, (secrets) => secrets.write(service, text));
  @override
  Future<void> forget(String service) => _with(library, (secrets) => secrets.forget(service));

  static Future<T> _with<T>(String library, T Function(_Secrets secrets) run) => Isolate.run(() {
    try {
      return run(_Secrets(library, trial: isTrial));
    } on ArgumentError {
      throw const SafeFailure(SafeTrouble.noPlace); // No such library, or one that is too old.
    }
  });
}

typedef _P = Pointer<Void>;

final class _Secrets {
  factory _Secrets(String library, {required bool trial}) {
    if (sizeOf<IntPtr>() != 8) throw const SafeFailure(SafeTrouble.noPlace);
    return _Secrets._(DynamicLibrary.open(library), DynamicLibrary.open('libglib-2.0.so.0'), trial: trial);
  }

  _Secrets._(this._secret, this._glib, {required bool trial}) {
    // SecretSchema: its name, its flags, 32 attributes of a name and a type, and what is reserved. All of it is zero but
    // the name and the one attribute, whose type is 0, a string.
    _schema = _alloc(1, 16 + 32 * 16 + 8 + 8 * 8);
    _schema.cast<_P>()[0] = _text(trial ? 'dev.foldbots.app.trial' : 'dev.foldbots.app.credential');
    _schema.cast<_P>()[2] = _text('service');
  }

  static const _searchAll = 1 << 1; // SECRET_SEARCH_ALL, with no SECRET_SEARCH_UNLOCK

  final DynamicLibrary _secret;
  final DynamicLibrary _glib;
  late final _P _schema;

  /// `g_malloc0_n` of GLib, which ends the program rather than give nothing. What it gives is small, and there are a
  /// few calls in the life of the app: only what holds the secret is freed.
  late final _alloc = _glib.lookupFunction<_P Function(Size, Size), _P Function(int, int)>('g_malloc0_n');

  late final _search = _secret
      .lookupFunction<_P Function(_P, _P, Int32, _P, Pointer<_P>), _P Function(_P, _P, int, _P, Pointer<_P>)>(
        'secret_password_searchv_sync',
      );
  late final _lookup = _secret
      .lookupFunction<_P Function(_P, _P, _P, Pointer<_P>), _P Function(_P, _P, _P, Pointer<_P>)>(
        'secret_password_lookupv_sync',
      );
  late final _store = _secret
      .lookupFunction<
        Int32 Function(_P, _P, _P, _P, _P, _P, Pointer<_P>),
        int Function(_P, _P, _P, _P, _P, _P, Pointer<_P>)
      >('secret_password_storev_sync');
  late final _clear = _secret
      .lookupFunction<Int32 Function(_P, _P, _P, Pointer<_P>), int Function(_P, _P, _P, Pointer<_P>)>(
        'secret_password_clearv_sync',
      );

  /// Writes over the text before it frees it.
  late final _free = _secret.lookupFunction<Void Function(_P), void Function(_P)>('secret_password_free');

  _P _text(String text) {
    final bytes = utf8.encode(text);
    final made = _alloc(bytes.length + 1, 1);
    made.cast<Uint8>().asTypedList(bytes.length).setAll(0, bytes);
    return made;
  }

  _P _of(String service) {
    final table = _glib.lookupFunction<_P Function(_P, _P), _P Function(_P, _P)>('g_hash_table_new')(
      _glib.lookup<Void>('g_str_hash'),
      _glib.lookup<Void>('g_str_equal'),
    );
    _glib.lookupFunction<Int32 Function(_P, _P, _P), int Function(_P, _P, _P)>('g_hash_table_insert')(
      table,
      _text('service'),
      _text(service),
    );
    return table;
  }

  Pointer<_P> _noError() => _alloc(1, sizeOf<_P>()).cast();

  /// Whether the keyring has it, open or not. With no keyring to ask, there is no safe place.
  bool _has(_P attributes) {
    final error = _noError();
    final found = _search(_schema, attributes, _searchAll, nullptr, error);
    if (error.value != nullptr) throw const SafeFailure(SafeTrouble.noPlace);
    return found != nullptr;
  }

  String? read(String service) {
    final attributes = _of(service);
    if (!_has(attributes)) return null;
    final error = _noError();
    final found = _lookup(_schema, attributes, nullptr, error);
    if (error.value != nullptr || found == nullptr) throw const SafeFailure(SafeTrouble.shut);
    try {
      final bytes = found.cast<Uint8>();
      var length = 0;
      while (bytes[length] != 0) {
        length++;
      }
      return utf8.decode(bytes.asTypedList(length));
    } on FormatException {
      throw const SafeFailure(SafeTrouble.shut);
    } finally {
      _free(found);
    }
  }

  void write(String service, String text) {
    final attributes = _of(service);
    _has(attributes);
    final error = _noError();
    final secret = _text(text);
    // A null collection is the default one.
    final done = _store(_schema, attributes, nullptr, _text('FoldBots'), secret, nullptr, error);
    _free(secret);
    if (done == 0 || error.value != nullptr) throw const SafeFailure(SafeTrouble.shut);
  }

  void forget(String service) {
    final attributes = _of(service);
    if (!_has(attributes)) return;
    final error = _noError();
    _clear(_schema, attributes, nullptr, error);
    if (error.value != nullptr || _has(attributes)) throw const SafeFailure(SafeTrouble.shut);
  }
}
