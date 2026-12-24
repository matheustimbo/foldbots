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
/// - An item is looked for before it is read, and one that is not found is not believed at once: a keyring that is locked
///   may give no text and no error, or say that it has nothing. [Keyring] has the owner open it first, and one that stays
///   locked did not open: it never passes for a device that keeps nothing.
/// - Of an error only that there was one is told. Its text is dropped, for it may name the item.
final class SecretServicePlace implements SafePlace {
  const SecretServicePlace({this.library = 'libsecret-1.so.0'});
  final String library;

  @override
  Future<String?> read(String service) => _with(library, (keyring) => keyring.read(service));
  @override
  Future<void> write(String service, String text) => _with(library, (keyring) => keyring.write(service, text));
  @override
  Future<void> forget(String service) => _with(library, (keyring) => keyring.forget(service));

  static Future<T> _with<T>(String library, T Function(Keyring keyring) run) => Isolate.run(() {
    try {
      return run(Keyring(_Secrets(library, trial: isTrial)));
    } on ArgumentError {
      throw const SafeFailure(SafeTrouble.noPlace); // No such library, or one that is too old.
    }
  });
}

/// What is asked of the Secret Service, one call for each. What fails throws a [SafeFailure].
abstract interface class KeyringCalls {
  /// Whether it lists an item of [service], open or not. It asks the owner nothing.
  bool finds(String service);

  /// Whether the default collection is there and locked.
  bool get isDefaultLocked;

  /// Has the owner asked for its password. Whether it is open now.
  bool unlockDefault();

  /// These have the owner asked too. Null, or false: it was not done.
  String? lookup(String service);
  bool store(String service, String text);
  bool clear(String service);
}

/// The order in which it is asked, so that a locked keyring is never taken for an empty one.
final class Keyring {
  const Keyring(this._calls);
  final KeyringCalls _calls;

  static const _shut = SafeFailure(SafeTrouble.shut);

  /// False only when the default collection is open, and so hides nothing.
  bool _has(String service) {
    if (_calls.finds(service)) return true;
    if (!_calls.isDefaultLocked) return false;
    if (!_calls.unlockDefault()) throw _shut;
    return _calls.finds(service);
  }

  String? read(String service) => _has(service) ? _calls.lookup(service) ?? (throw _shut) : null;

  void write(String service, String text) {
    _calls.finds(service); // With no keyring at all it says so, where a write would only fail.
    if (!_calls.store(service, text)) throw _shut;
  }

  void forget(String service) {
    if (!_has(service)) return;
    if (!_calls.clear(service) || _calls.finds(service)) throw _shut;
  }
}

typedef _P = Pointer<Void>;

final class _Secrets implements KeyringCalls {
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

  /// `secret_service_get_sync`: the one that this isolate's calls share.
  late final _P _service = _orShut(
    (error) => _secret.lookupFunction<_P Function(Int32, _P, Pointer<_P>), _P Function(int, _P, Pointer<_P>)>(
      'secret_service_get_sync',
    )(0, nullptr, error),
  );

  /// The default collection, or null when there is none yet.
  late final _P _default = _orShut(
    (error) =>
        _secret.lookupFunction<_P Function(_P, _P, Int32, _P, Pointer<_P>), _P Function(_P, _P, int, _P, Pointer<_P>)>(
          'secret_collection_for_alias_sync',
        )(_service, _text('default'), 0, nullptr, error),
  );

  T _orShut<T>(T Function(Pointer<_P> error) call) {
    final error = _noError();
    final answer = call(error);
    if (error.value != nullptr) throw const SafeFailure(SafeTrouble.shut);
    return answer;
  }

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

  /// With no keyring to ask, there is no safe place.
  @override
  bool finds(String service) {
    final error = _noError();
    final found = _search(_schema, _of(service), _searchAll, nullptr, error);
    if (error.value != nullptr) throw const SafeFailure(SafeTrouble.noPlace);
    return found != nullptr;
  }

  @override
  bool get isDefaultLocked =>
      _default != nullptr &&
      _secret.lookupFunction<Int32 Function(_P), int Function(_P)>('secret_collection_get_locked')(_default) != 0;

  /// By how many it opened, and not by asking the collection again, which hears of it later.
  @override
  bool unlockDefault() {
    final list = _glib.lookupFunction<_P Function(_P, _P), _P Function(_P, _P)>('g_list_append')(nullptr, _default);
    final opened = _orShut(
      (error) =>
          _secret.lookupFunction<
            Int32 Function(_P, _P, _P, Pointer<_P>, Pointer<_P>),
            int Function(_P, _P, _P, Pointer<_P>, Pointer<_P>)
          >('secret_service_unlock_sync')(_service, list, nullptr, nullptr, error),
    );
    return opened > 0;
  }

  @override
  String? lookup(String service) {
    final found = _orShut((error) => _lookup(_schema, _of(service), nullptr, error));
    if (found == nullptr) return null;
    try {
      final bytes = found.cast<Uint8>();
      var length = 0;
      while (bytes[length] != 0) {
        length++;
      }
      return utf8.decode(bytes.asTypedList(length));
    } on FormatException {
      return null;
    } finally {
      _free(found);
    }
  }

  @override
  bool store(String service, String text) {
    final secret = _text(text);
    try {
      // A null collection is the default one.
      return _orShut((error) => _store(_schema, _of(service), nullptr, _text('FoldBots'), secret, nullptr, error)) != 0;
    } finally {
      _free(secret);
    }
  }

  /// Whether nothing failed: libsecret says apart whether there was something to clear.
  @override
  bool clear(String service) {
    _orShut((error) => _clear(_schema, _of(service), nullptr, error));
    return true;
  }
}
