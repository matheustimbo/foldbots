// The messages of a conversation. One that changes in place leaves the order the same object, so a
// list of rows is built again only when a row comes or goes.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// Which messages there are, oldest first. The same object while only their contents change.
final class MessageOrder {
  MessageOrder(this.ids);
  final List<MessageId> ids;
  late final Map<MessageId, int> _places = {
    for (final (at, id) in ids.indexed) id: at,
  };

  int get length => ids.length;

  /// Where a message is, or null when it is not here.
  int? placeOf(MessageId id) => _places[id];
}

/// Consecutive messages of a channel, up to its newest.
final class History {
  History(this.messages, {required this.hasOlder})
    : order = MessageOrder([for (final m in messages) m.messageId]);
  const History._(this.messages, this.order, this.hasOlder);

  /// Oldest first.
  final List<Message> messages;
  final MessageOrder order;
  final bool hasOlder;

  Message? operator [](MessageId id) => switch (order.placeOf(id)) {
    final at? => messages[at],
    null => null,
  };

  /// The same history with one message changed in its place.
  History withChanged(Message message) {
    final at = order.placeOf(message.messageId);
    if (at == null) return this;
    return History._(
      List.of(messages, growable: false)..[at] = message,
      order,
      hasOlder,
    );
  }

  /// Other contents under the same order. [messages] has the same ids in the same places.
  History withMessages(List<Message> messages, {required bool hasOlder}) =>
      History._(messages, order, hasOlder);
}

extension ChangedMessage on Message {
  Message changed({
    String? text,
    MessageState? state,
    FailureReason? failure,
    int? fileCount,
  }) => Message(
    messageId: messageId,
    channelId: channelId,
    author: author,
    sentAt: sentAt,
    text: text ?? this.text,
    attachments: attachments,
    replyTo: replyTo,
    commandId: commandId,
    state: state ?? this.state,
    failure: failure ?? this.failure,
    fileCount: fileCount ?? this.fileCount,
  );
}
