part of 'client.dart';

/// A text that every copy of the app on this device writes: two tabs, two windows. Each takes away
/// only what it wrote itself, and never what another asked for and has no answer to. What another
/// filled in gives way only to what the owner does in this copy.
final class _SharedText<C extends Command> {
  _SharedText(this._kept, this._decode, this._encode);
  final KeptText _kept;
  final KeptDraft Function(String text) _decode;
  final String? Function(KeptDraft kept) _encode;

  /// What this copy wrote last, or went on from as it started.
  String? _own;

  /// The last of them that the device was seen to have. It is still there while a write is refused.
  String? _had;

  /// What this copy has now is not what it wrote last.
  bool _isBehind = false;

  bool _isOwn(String? there) => there == _own || there == _had;

  /// The device holds what this copy has.
  bool get holdsOwn =>
      _own != null && !_isBehind && _thereIn(_kept)?.$1 == _own;

  /// Ends when no write waits any more.
  Future<void> get written => _kept.written?.call() ?? Future.value();

  /// What is kept, which this copy goes on from. [canRead] is false for what another version of the
  /// app kept, which is not this copy's to take away.
  String? takeUp(bool Function(String text) canRead) {
    final there = _thereIn(_kept)?.$1;
    return _own = _had = there != null && canRead(there) ? there : null;
  }

  /// A kept text holds a command, which this version can read.
  bool holdsAsked(String? text) =>
      text != null && _envelopeOf<C>(_decode(text).asked?.text) != null;

  /// Null: this copy has nothing to keep any more. [byOwner]: the owner typed or pressed here, and it
  /// is not only something that this copy heard.
  void keep(String? text, {required bool byOwner}) {
    _isBehind = false;
    if (text == _own) return;
    // What is not written now is tried again on the next change.
    final read = _thereIn(_kept);
    if (read == null) {
      _isBehind = true;
      return;
    }
    final (there,) = read;
    // The same from another copy is this one's too, to change and to take away.
    if (!_isOwn(there) && there != text) {
      if (text == null) {
        _own = _had = null;
        return;
      }
      if (there != null && (!byOwner || holdsAsked(there))) {
        _isBehind = true;
        return;
      }
    }
    _write(text);
  }

  /// An app of before kept [command] with no word of the service that it was asked of: it is of the one
  /// that takes it first, which knows this device as [clientId]. Ask once all is [written], and [again]
  /// after a [_Claim.wrote]: only what the device has by then counts.
  _Claim claim(String command, ClientId clientId, {bool again = false}) {
    final read = _thereIn(_kept);
    if (read == null) return _Claim.unread;
    final (there,) = read;
    if (there == null) return _Claim.lost;
    final (:draft, :asked) = _decode(there);
    if (asked?.text != command) return _Claim.lost;
    if (asked?.clientId case final of?) {
      if (of != clientId) return _Claim.lost;
      _own = _had = there;
      return _Claim.held;
    }
    _had = there; // as it ends, [keep] takes it out of what is kept
    if (again) return _Claim.lost;
    _write(_encode((draft: draft, asked: (text: command, clientId: clientId))));
    return _Claim.wrote;
  }

  /// What any copy asked for goes, for it is not for the service that this device comes into next.
  void dropAsked() {
    final there = _thereIn(_kept)?.$1;
    if (there == null) return;
    final rest = _encode((draft: _decode(there).draft, asked: null));
    if (rest == there) return;
    _isOwn(there) ? _write(rest) : _kept.write(rest);
  }

  /// This device is no longer in, and no copy of the app on it.
  void drop() => _write(null);

  void _write(String? text) {
    _kept.write(text);
    _own = text;
    if (_thereIn(_kept) case (final there,) when there == text) _had = text;
  }
}

/// Whose a command is that was kept with no word of its service.
enum _Claim {
  /// Of the service that answers now, and the device has that.
  held,

  /// It is not to go: it is another service's, was answered, or could go to another one later.
  lost,

  /// The service was written beside it, which the device may not have taken.
  wrote,

  /// The device cannot say now.
  unread,
}

/// What the device has. Null: it cannot say now, which is not the same as nothing.
(String?,)? _thereIn(KeptText kept) {
  try {
    return (kept.read(),);
  } on Exception {
    return null;
  }
}

/// The command of a kept text, or null when it is of another kind or this version cannot read it.
CommandEnvelope? _envelopeOf<C extends Command>(String? text) {
  if (text == null) return null;
  try {
    final envelope = CommandEnvelope.fromText(text);
    return envelope.command is C ? envelope : null;
  } on ContractDecodeError {
    return null;
  }
}

bool _canReadBot(String text) => decodeKept(text) != (draft: null, asked: null);

_SharedText<MakeBot> _sharedBot(KeptText kept) =>
    _SharedText(kept, decodeKept, encodeKept);

/// Nothing that is only filled in is kept of a channel.
_SharedText<MakeChannel> _sharedChannel(KeptText kept) => _SharedText(
  kept,
  (text) => (draft: null, asked: decodeKeptChannel(text)),
  (kept) => encodeKeptChannel(kept.asked),
);
