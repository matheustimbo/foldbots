import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';

/// A channel in one of the app's sentences, by the name the service or the owner has for it.
String calledChannel(String name) {
  final shown = displayName(name);
  return isolate(shown.isEmpty ? t.channel.unnamed : t.channel.named(shown));
}

/// Why the service did not do what was asked of a channel.
String whyNotDone(Command command, Reason reason) {
  final ChannelPageWords(:failed, :limit) = t.channelPage;
  return switch (reason) {
    Rejected(rejection: CommandRejectionKnown.tooMany) => limit.says,
    Rejected(rejection: CommandRejectionKnown.notFound) => switch (command) {
      // An edit that names bots does not say which of them, or the channel, is not there.
      EditChannel(:final botIds) => botIds == null ? failed.channelGone : failed.channelOrBotGone,
      _ => failed.gone,
    },
    Rejected(rejection: CommandRejectionKnown.notOffered || CommandRejectionKnown.unknownCommand) => failed.notOffered,
    _ => whyNot(reason),
  };
}

/// What still misses, in one sentence. Empty: nothing.
String missingText(ChannelDraft draft) {
  final (:name, :bots) = missingIn(draft);
  final words = t.channelPage.missing;
  if (name) return bots > 0 ? words.both : words.name;
  return bots > 0 ? words.bots(bots) : '';
}
