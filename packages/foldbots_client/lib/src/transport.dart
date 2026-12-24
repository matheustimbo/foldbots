/// How the client reaches the service: the text of frames, one frame per message, both ways. The
/// client decodes and encodes them with the contract's codec, so a socket and a stand-in carry the
/// same text and the client cannot tell them apart.
abstract interface class Transport {
  /// Opens a connection, or fails when it cannot. Once [abort] is given before it opened, it gives
  /// it up and frees what it holds: a server may take a connection and never answer. After it
  /// opened, [Connection.close] ends it.
  Future<Connection> connect(TransportHandlers handlers, Abort abort);
}

final class TransportHandlers {
  const TransportHandlers({required this.frame, required this.closed});

  /// The text of one frame from the service.
  final void Function(String text) frame;

  /// The other side, or the network, ended the connection. Nothing arrives after this. `reason` is
  /// the contract's `CloseReason` when the service gave one, and empty when nobody did.
  final void Function(String reason) closed;
}

abstract interface class Connection {
  /// Sends the text of one frame. Does nothing once the connection ended.
  void send(String text);

  /// Ends the connection. `closed` is not called for it.
  void close();
}

/// Tells who waits for something that it is not wanted any more.
final class Abort {
  bool _isGiven = false;
  final _heard = <void Function()>[];

  bool get isGiven => _isGiven;

  void give() {
    if (_isGiven) return;
    _isGiven = true;
    for (final run in _heard) {
      run();
    }
    _heard.clear();
  }

  /// Runs [run] when it is given, or now when it was.
  void onGiven(void Function() run) => _isGiven ? run() : _heard.add(run);
}
