// What becomes of what the owner asks for, and why a thing had no effect.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// Why a command had no effect: the service's rejection, or what the client itself found.
sealed class Reason {
  const Reason();
}

/// The service refused.
final class Rejected extends Reason {
  const Rejected(this.rejection);
  final CommandRejection rejection;

  @override
  bool operator ==(Object other) =>
      other is Rejected && other.rejection == rejection;
  @override
  int get hashCode => rejection.hashCode;
  @override
  String toString() => 'Rejected(${rejection.toJson()})';
}

/// What the client found by itself.
enum Unheard implements Reason {
  /// The service could not read the frame.
  undecodable,

  /// A read was answered with something this build does not know.
  unknownReply,

  /// The service did not take it: there was no connection, or it ended before the answer.
  noAnswer,

  /// The answer was lost, and the service does not say how things are now.
  neverKnown,
}

/// What came so far of something the owner asked for.
sealed class ActStatus {
  const ActStatus();
}

/// The part of [ActStatus] that everything goes through. The others can be [Unsure] too.
sealed class Delivery extends ActStatus {
  const Delivery();
}

/// It is on its way, or waits for a connection.
final class Sending extends Delivery {
  const Sending();
}

/// The service did it.
final class Accepted extends Delivery {
  const Accepted();
}

/// It had no effect.
final class Failed extends Delivery {
  const Failed(this.reason, {this.folderProblem, this.botId});
  final Reason reason;

  /// Why the computer does not take the folder.
  final FolderProblem? folderProblem;

  /// The bot in the way.
  final BotId? botId;

  @override
  bool operator ==(Object other) =>
      other is Failed &&
      other.reason == reason &&
      other.folderProblem == folderProblem &&
      other.botId == botId;
  @override
  int get hashCode => Object.hash(reason, folderProblem, botId);
  @override
  String toString() => 'Failed($reason)';
}

/// The connection ended before the answer. That it was done shows as soon as the service says so,
/// and that it was not only at [until], by the client's clock, or with the next state when null.
final class Unsure extends ActStatus {
  const Unsure([this.until]);
  final int? until;

  @override
  bool operator ==(Object other) => other is Unsure && other.until == until;
  @override
  int get hashCode => until.hashCode;
}

/// It was asked for, and nobody knows yet what came of it.
bool isInAir(ActStatus? status) => status is Sending || status is Unsure;

/// The service could not take it now, and may later.
bool isRetryable(Reason reason) =>
    reason == const Rejected(CommandRejectionKnown.busy) ||
    isKeptRefusal(reason);

/// The service keeps this answer under the id, whatever changes since.
bool isKeptRefusal(Reason reason) =>
    reason == const Rejected(CommandRejectionKnown.spaceFull) ||
    reason == const Rejected(CommandRejectionKnown.waitingFull);
