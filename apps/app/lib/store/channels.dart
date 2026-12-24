import 'package:foldbots_client/foldbots_client.dart';

import '../words/words.dart';

/// How a conversation is called in the app's sentences: by its bot, or by its own name.
String channelName(ClientState state, Channel channel) {
  final bot = directBot(state, channel);
  return bot?.name ?? ownNameOf(channel);
}

/// How a channel is called by its own name.
String ownNameOf(Channel channel) => switch (channel.name ?? '') {
  '' => t.channel.unnamed,
  final name => t.channel.named(name),
};

/// "Convites", "Convites e Site", "Convites e mais 2".
String namesOf(List<String> names) => switch (names) {
  [] => '',
  [final one] => one,
  [final one, final two] => t.names.two(one, two),
  [final first, ...] => t.names.more(first, names.length - 1),
};
