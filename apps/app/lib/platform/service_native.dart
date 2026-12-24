import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../words/words.dart';
import 'device.dart';
import 'safe/safe_place.dart';
import 'safe/safe_store.dart';
import 'service.dart';

/// Where this device is on its way into a space.
sealed class Way {
  const Way();
}

/// It reads what it keeps.
final class WayOpening extends Way {
  const WayOpening();
}

/// It is in no space: it needs a link. [keeps]: it has a safe place for what the link gives.
final class WayAsking extends Way {
  const WayAsking({required this.keeps});
  final bool keeps;
}

/// It was let in, or has a link, and its safe place did not open. Nothing of it was changed.
final class WayShut extends Way {
  const WayShut(this.trouble);
  final SafeTrouble trouble;
}

/// The client takes it from here. [mustSay]: the login is in memory alone, and the owner was not told yet.
final class WayOpen extends Way {
  const WayOpen(this.client, {required this.mustSay});
  final FoldClient client;
  final bool mustSay;
}

/// What the owner wrote in the field of the link and did not use. The pages of the door come and go with each try to reach
/// the service, and it is not gone with them. Only in memory: a link lets a device in.
final class TypedLink {
  String text = '';

  @override
  String toString() => 'TypedLink(…)';
}

typedef PairingLink = ({Uri service, Link link});

/// How an app that no page gave gets to its service: by the link that the owner gives it, and from then on by the address
/// that it keeps. The address is not secret. The key and the token are in the [SafePlace], which is read before there is a
/// client: one that did not open is told, and never taken for a device that was not let in.
final class WayIn extends ChangeNotifier {
  WayIn(this._device, this._place, {required this.name, this.patience = SafeCredentialStore.patienceOfOwner});

  /// The origin of the last service that let this device in.
  static const serviceKey = 'foldbots.service';

  /// The origins of the service that this device is in at and of the one that a link leads to, with a space between them:
  /// from before the link is used until only one of the two has a login here. An app that was killed in between goes on
  /// from it at its next start, by [_finishMove].
  static const movingKey = 'foldbots.moving';

  final ThisDevice _device;
  final SafePlace _place;
  final String name;

  /// How long the safe place has to answer.
  final Duration patience;
  final typed = TypedLink();
  late final _store = SafeCredentialStore(_place, patience: patience, onUnkept: _unkept);
  Way _now = const WayOpening();
  FoldClient? _client;
  Cancel? _unlisten;

  /// The link that was being used when the safe place did not open. Null: there was none.
  PairingLink? _tried;
  bool _isDisposed = false;

  /// The owner was told that this device keeps no login.
  bool _isSaid = false;

  /// The service that is being opened, or is open.
  String? _origin;
  bool _asksForLink = false;

  Way get now => _now;

  /// The owner asked for the place of another link while nothing answered. The client goes on trying behind it.
  bool get asksForLink => _asksForLink && _now is WayOpen;

  void askForLink() => _askForLink(true);

  /// What was typed stays in [typed].
  void leaveLink() => _askForLink(false);

  void _askForLink(bool asks) {
    if (_isDisposed || _asksForLink == asks) return;
    _asksForLink = asks;
    notifyListeners();
  }

  /// The service that let this device in last.
  String? get _home => _device.read(serviceKey);

  /// A link leads elsewhere, and did not let this device in yet: the service of before is still there to go back to.
  bool get canGoBack => _home != null && _origin != null && _origin != _home;

  Future<void> start() async {
    _tried = null;
    _origin = null;
    if (_now is! WayOpening) _go(const WayOpening());
    try {
      await _finishMove();
    } on SafeFailure catch (failed) {
      return _go(WayShut(failed.trouble));
    }
    final service = Uri.tryParse(_home ?? '');
    final isOne = service != null && (service.isScheme('https') || service.isScheme('http')) && service.host.isNotEmpty;
    await (isOne ? _open(service, null) : _ask());
  }

  /// Uses a link, which the owner pressed the button for. The service is asked nothing before that.
  Future<void> use(PairingLink link) => _open(link.service, link.link);

  /// Gives the link up, as an app that is closed and opened again does. A login that was kept in that instant stays.
  Future<void> goBack() async {
    if (!canGoBack || _now is WayOpening) return;
    _leaveClient();
    await start();
  }

  /// The owner read that this device keeps no login, and goes on.
  void said() {
    _isSaid = true;
    if (_now case WayOpen(:final client)) _go(WayOpen(client, mustSay: false));
  }

  Future<void> tryAgain() async {
    if (_now is! WayShut) return;
    final tried = _tried;
    await (tried == null ? start() : use(tried));
  }

  Future<void> _ask() async {
    try {
      await _store.check();
      _go(const WayAsking(keeps: true));
    } on SafeFailure {
      _go(const WayAsking(keeps: false));
    }
  }

  Future<void> _open(Uri service, Link? link) async {
    if (link != null && _now is WayOpening) return; // A second press.
    _leaveClient();
    _origin = service.origin;
    _asksForLink = false;
    _tried = link == null ? null : (service: service, link: link);
    _go(const WayOpening());
    final origin = service.origin;
    CredentialStore store = _store;
    try {
      if (link == null) {
        // Its address came here by a backup, and its login did not.
        if (await _store.readToken(origin) == null) return await _ask();
      } else if (_home case final home?) {
        await _beginMove(home, origin);
      }
      await _store.settle(origin, drawnKey());
    } on SafeFailure catch (failed) {
      // With no safe place at all, a link still lets it in until the app closes. The owner was told so.
      if (failed.trouble != SafeTrouble.noPlace || link == null) return _go(WayShut(failed.trouble));
      store = MemoryCredentialStore();
      // Nothing was kept, and nothing will be.
      if (_device.read(movingKey)?.endsWith(' $origin') ?? false) _device.forget(movingKey);
    }
    bool keeps() => identical(store, _store) && _store.isKept(origin);
    final client = await clientOf(_socketOf(service), _device, store, name: name, link: link);
    if (_isDisposed) return client.stop();
    _tried = null;
    _client = client;
    _unlisten = client.listen(() => _heard(client, origin, keeps: keeps));
    client.start();
    _go(WayOpen(client, mustSay: !keeps() && !_isSaid));
  }

  void _heard(FoldClient client, String origin, {required bool Function() keeps}) {
    if (!identical(client, _client)) return;
    final ClientState(:entry, :space) = client.state;
    switch (entry) {
      case EntryBarred(
        why: BarredByService(refusal: EntryRefusalKnown.deviceRemoved || EntryRefusalKnown.deviceExpired),
      ):
        _unlisten?.call(); // Once.
        _unlisten = null;
        unawaited(_forget(origin));
      case _ when !keeps():
        break; // The next start would find no login beside the address.
      case EntryPaired() || EntryAlreadyIn():
        _remember(client, origin);
      case _ when space != null:
        _remember(client, origin);
      case _:
    }
  }

  /// The link let the device in, and the place never said that it kept the login.
  void _unkept(String origin) {
    if (_now case WayOpen(:final client) when client.origin == origin && !_isSaid) _go(WayOpen(client, mustSay: true));
  }

  /// The service let this device in, and the login is kept.
  void _remember(FoldClient client, String origin) {
    final home = _home;
    if (home == origin) return;
    if (home == null) return _device.keep(serviceKey, origin);
    unawaited(_moved(client, home, origin, carries: _move(home, origin)));
  }

  /// Notes that a link is about to be used. A login that is at [to] already is of an earlier time and says nothing of this
  /// link, so then nothing is noted before the service answers.
  Future<void> _beginMove(String home, String to) async {
    await _finishMove();
    if (_device.read(movingKey) != null) throw const SafeFailure(SafeTrouble.shut); // There is one place for the note.
    if (home == to || await _store.readToken(to) != null) return;
    _device.keep(movingKey, '$home $to');
  }

  /// Ends what [movingKey] says. The login of the new service in the safe place is the sign that its link did it: this
  /// device goes there. Without it, the link came to nothing.
  Future<void> _finishMove() async {
    if (_device.read(movingKey)?.split(' ') case [final from, final to]) {
      if (_home != to) {
        if (await _store.readToken(to) == null) return _leave(to);
        _move(from, to);
      }
      await _leave(from);
    }
  }

  /// From here on [to] is the service of this device. Returns whether something that the owner wrote came along.
  bool _move(String from, String to) {
    _device.keep(movingKey, '$from $to');
    var carries = false;
    for (final name in _ofOwner) {
      final text = _toCarry(_device.read('$name $from'));
      // What is there already is not written over, and then this one stays where it is.
      if (text == null || _device.read('$name $to') != null) continue;
      _device
        ..keep('$name $to', text)
        ..forget('$name $from');
      carries = true;
    }
    _device.keep(serviceKey, to);
    return carries;
  }

  Future<void> _moved(FoldClient client, String from, String to, {required bool carries}) async {
    await null; // The client is still telling of what it heard.
    if (_isDisposed) return;
    // A client reads what is kept as it is made.
    if (carries && identical(client, _client)) await _open(Uri.parse(to), null);
    await _leave(from);
  }

  /// Erases the login of a service that is not this device's. One that stays is tried again at the next start.
  Future<void> _leave(String origin) async {
    await _device.written; // Never before the address of the other is kept.
    try {
      await _store.forget(origin);
    } on SafeFailure {
      return;
    }
    _device
      ..forget('foldbots.removedDevices $origin')
      ..forget(movingKey);
  }

  /// The address goes last: while it is there, the next start asks the service again, hears the same, and forgets.
  Future<void> _forget(String origin) async {
    try {
      await _store.forget(origin);
    } on Object {
      return;
    }
    if (_device.read(serviceKey) == origin) _device.forget(serviceKey);
  }

  void _leaveClient() {
    _unlisten?.call();
    _unlisten = null;
    _client?.stop();
    _client = null;
  }

  void _go(Way way) {
    if (_isDisposed) return;
    _now = way;
    // The page of either says it.
    if (way is WayAsking && !way.keeps || way is WayShut && way.trouble == SafeTrouble.noPlace) _isSaid = true;
    notifyListeners();
  }

  @override
  void dispose() {
    _isDisposed = true;
    _leaveClient();
    super.dispose();
  }
}

/// What the owner filled in or asked for, which goes along to another service: names that `clientOf` gives.
const _ofOwner = ['foldbots.newBot', 'foldbots.newChannel'];

/// [text] for another service. What was asked stays in it for the owner to read that it was not done, under a name for
/// this device that no service gave: the client sends what was asked only to who knows the device by that name. Null: there
/// is nothing, or it is of another version of the app.
String? _toCarry(String? text) {
  if (text == null) return null;
  try {
    final kept = jsonDecode(text) as Map<String, Object?>;
    if (kept['version'] != 1) return null;
    if (kept['asked'] case final Map<String, Object?> asked) asked['clientId'] = drawnKey().value;
    return jsonEncode(kept);
  } on Object {
    return null;
  }
}

/// Where a service opens its socket: `SERVICE` in `crates/central/src/http.rs`. In a browser the page says it.
Uri _socketOf(Uri service) => serviceAddress(const ['/service'], service)!;

/// What this device calls itself on [system], for the owner to know it by in the list of devices.
String appName(String system) => switch (system) {
  'ios' => t.device.named(t.entry.app, 'iPhone'),
  'android' => t.device.named(t.entry.app, 'Android'),
  'macos' => t.device.named(t.entry.app, 'Mac'),
  'windows' => t.device.named(t.entry.app, 'Windows'),
  'linux' => t.device.named(t.entry.app, 'Linux'),
  _ => t.entry.app,
};
