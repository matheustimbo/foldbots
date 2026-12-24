import 'package:foldbots_client/foldbots_client.dart';

enum RowGroup { waiting, working, talks }

extension RowsOfGroup on HomeRows {
  List<HomeRowId> of(RowGroup group) => switch (group) {
    RowGroup.waiting => waiting,
    RowGroup.working => working,
    RowGroup.talks => talks,
  };
}

ClientState? _from;
HomeRows? _last;

/// The rows of the list, in their groups and order.
///
/// It keeps its last answer: while no list it reads changed, it gives the same object, so a `Select` may ask at every
/// event.
HomeRows groupsOf(ClientState state) {
  final (from, last) = (_from, _last);
  if (from != null &&
      last != null &&
      identical(from.requests, state.requests) &&
      identical(from.bots, state.bots) &&
      identical(from.channels, state.channels) &&
      identical(from.recent, state.recent) &&
      identical(from.removedBots, state.removedBots)) {
    return last;
  }
  final now = homeRows(state);
  _from = state;
  return _last = now == last ? last! : now;
}

/// The space has no conversation, and the service can make the first bot.
bool hasNoBotYet(ClientState state) => canMakeBots(state) && state.bots.isEmpty && state.channels.isEmpty;
