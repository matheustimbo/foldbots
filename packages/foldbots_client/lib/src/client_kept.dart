part of 'client.dart';

/// A text that every copy of the app on this device writes: two tabs, two windows. Each takes away
/// only what it wrote itself, and never what another asked for and has no answer to.
final class _SharedText {
  _SharedText(this._kept, this._holdsAsked);
  final KeptText _kept;

  /// A kept text holds a command, which this version can read.
  final bool Function(String? text) _holdsAsked;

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

  /// Null: this copy has nothing to keep any more.
  void keep(String? text) {
    if (text == _own) return;
    final there = _kept.read();
    if (there != _own) {
      if (text == null) {
        _own = null;
        return;
      }
      // Kept as it is, and tried again on the next change.
      if (_holdsAsked(there)) return;
    }
    _kept.write(text);
    _own = text;
  }

  /// What any copy asked for goes, for it is not for the service that this device comes into next.
  /// [without] gives the rest of a kept text.
  void dropAsked(String? Function(String text) without) {
    final there = _kept.read();
    if (there == null) return;
    final rest = without(there);
    if (rest == there) return;
    _kept.write(rest);
    if (there == _own) _own = rest;
  }

  /// This device is no longer in, and no copy of the app on it.
  void drop() {
    _kept.write(null);
    _own = null;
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

String? _withoutAskedBot(String text) =>
    encodeKept((draft: decodeKept(text).draft, asked: null));

bool _holdsBot(String? text) =>
    _envelopeOf<MakeBot>(decodeKept(text).asked?.text) != null;

bool _holdsChannel(String? text) =>
    _envelopeOf<MakeChannel>(decodeKeptChannel(text)?.text) != null;
