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

  /// The device holds what this copy wrote.
  bool get holdsOwn => _own != null && _kept.read() == _own;

  /// What is kept, which this copy goes on from. [canRead] is false for what another version of the
  /// app kept, which is not this copy's to take away.
  String? takeUp(bool Function(String text) canRead) {
    final there = _kept.read();
    return _own = there != null && canRead(there) ? there : null;
  }

  /// A kept text holds a command, which this version can read.
  bool holdsAsked(String? text) =>
      text != null && _envelopeOf<C>(_decode(text).asked?.text) != null;

  /// Null: this copy has nothing to keep any more. [byOwner]: the owner typed or pressed here, and it
  /// is not only something that this copy heard.
  void keep(String? text, {required bool byOwner}) {
    if (text == _own) return;
    final there = _kept.read();
    // The same from another copy is this one's too, to change and to take away.
    if (there != _own && there != text) {
      if (text == null) {
        _own = null;
        return;
      }
      // Kept as it is, and tried again on the next change.
      if (there != null && (!byOwner || holdsAsked(there))) return;
    }
    _write(text);
  }

  /// An app of before kept [command] with no word of the service that it was asked of: it is of the one
  /// that takes it first, which knows this device as [clientId]. Returns whether the device says so now.
  /// If not, the command is not to go: it is another service's, was answered, or could go to another one
  /// later.
  bool claim(String command, ClientId clientId) {
    final there = _kept.read();
    if (there == null) return false;
    final (:draft, :asked) = _decode(there);
    if (asked?.text != command) return false;
    if (asked?.clientId case final of?) {
      if (of == clientId) _own = there;
      return of == clientId;
    }
    _write(_encode((draft: draft, asked: (text: command, clientId: clientId))));
    if (holdsOwn) return true;
    _write(_encode((draft: draft, asked: null)));
    return false;
  }

  /// What any copy asked for goes, for it is not for the service that this device comes into next.
  void dropAsked() {
    final there = _kept.read();
    if (there == null) return;
    final rest = _encode((draft: _decode(there).draft, asked: null));
    if (rest == there) return;
    _kept.write(rest);
    if (there == _own) _own = rest;
  }

  /// This device is no longer in, and no copy of the app on it.
  void drop() => _write(null);

  void _write(String? text) {
    _kept.write(text);
    _own = text;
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
