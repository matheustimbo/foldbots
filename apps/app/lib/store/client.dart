import 'package:flutter/foundation.dart';

import 'stand_in.dart';

export 'stand_in.dart' show ClientState, ConnectionStatus;

/// What the UI knows of the client: one immutable state, and that it changed. Everything under `lib/`
/// reads it through `Select`, and nothing else.
abstract interface class Client implements Listenable {
  ClientState get state;
}
