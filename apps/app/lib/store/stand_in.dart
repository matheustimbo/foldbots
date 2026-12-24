import 'package:flutter/foundation.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'client.dart';

/// What stands where `packages/foldbots_client` goes, until its branch is in: the parts of its state
/// that the shell and the list read, by the names they have in `apps/web/src/core/model.ts`.
/// `client.dart` is the only file that imports this one, and the tests.
enum ConnectionStatus { connecting, live, offline, outdated }

@immutable
final class ClientState {
  const ClientState({
    this.status = ConnectionStatus.live,
    this.space,
    this.spaceFull,
    this.owner,
    this.bots = const [],
    this.channels = const [],
    this.recent = const [],
    this.requests = const [],
    this.removedBots,
    this.away,
  });

  final ConnectionStatus status;

  /// Null until the first state read.
  final SpaceProfile? space;

  /// The service takes no text from a bot and no new request. Null when it does not tell.
  final bool? spaceFull;
  final PersonId? owner;
  final List<Bot> bots;
  final List<Channel> channels;

  /// The channels, the one with the newest message first.
  final List<ChannelId> recent;

  /// Open requests, oldest first.
  final List<RequestSummary> requests;

  /// The bots removed last, the one removed first first. Null when the service tells none.
  final List<RemovedBot>? removedBots;
  final AwayNotice? away;

  ClientState copyWith({
    ConnectionStatus? status,
    SpaceProfile? space,
    bool? spaceFull,
    PersonId? owner,
    List<Bot>? bots,
    List<Channel>? channels,
    List<ChannelId>? recent,
    List<RequestSummary>? requests,
    List<RemovedBot>? removedBots,
    AwayNotice? away,
  }) => ClientState(
    status: status ?? this.status,
    space: space ?? this.space,
    spaceFull: spaceFull ?? this.spaceFull,
    owner: owner ?? this.owner,
    bots: bots ?? this.bots,
    channels: channels ?? this.channels,
    recent: recent ?? this.recent,
    requests: requests ?? this.requests,
    removedBots: removedBots ?? this.removedBots,
    away: away ?? this.away,
  );
}

/// A client with no service: a test, or the app before there is one, puts the state in.
final class StandInClient extends ChangeNotifier implements Client {
  StandInClient([this._state = const ClientState()]);

  ClientState _state;
  @override
  ClientState get state => _state;

  void change(ClientState Function(ClientState state) to) {
    _state = to(_state);
    notifyListeners();
  }
}
