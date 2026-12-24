import '../generated/keys.g.dart';

/// What an avatar shows when told a state it does not know, such as one a newer server sends.
const fallbackState = FoldieState.idle;

/// The state with this name, or [fallbackState] when there is none.
FoldieState stateOrFallback(Object? name) =>
    FoldieState.values.firstWhere((s) => s.name == name, orElse: () => fallbackState);
