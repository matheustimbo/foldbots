import 'package:foldbots_client/foldbots_client.dart';

import 'draft.dart';
import 'filled.dart';

/// The owner's answer as they gave it: the question as the letter had it, the answer in words when it has any, and when.
typedef Given = ({String question, String? words, Timestamp at});

/// A question that the app has for the owner to send. [only]: the one bot of a channel that it is for.
typedef Asks = ({String text, BotId? only});

/// What the conversations remember while the space is open, and the service does not keep: `memory.ts`. It is kept with
/// `PageMemory`.
final class TalkMemory {
  /// The text not sent yet in each conversation.
  final drafts = <ChannelId, Draft>{};

  /// The pictures chosen in each conversation and not sent yet.
  final photos = <ChannelId, List<Photo>>{};

  /// The most of them, of all the conversations: 16 MiB. The service keeps no more that wait for their message.
  static const photosMost = 32;
  int get photosWaiting => photos.values.fold(0, (count, photos) => count + photos.length);

  /// What is filled in each letter.
  final filled = <BotRequestId, Filled>{};
  final given = <BotRequestId, Given>{};

  /// What another page has the owner ask in a conversation. It goes to the field as they come to it, and is not sent.
  final asks = <ChannelId, Asks>{};

  /// The conversation whose profile led to the page that edits its bot, and which that page goes back to.
  ChannelId? profile;

  /// Whether a page that is loaded again, or shut out, loses a text or an answer half filled in. The client knows of the
  /// texts that it was given.
  bool hasUnsent(ClientState state) =>
      drafts.values.any((draft) => !isBlank(draft.text)) ||
      photos.values.any((photos) => photos.isNotEmpty) ||
      state.requests.any((request) => filled[request.requestId]?.isEmpty == false);
}
