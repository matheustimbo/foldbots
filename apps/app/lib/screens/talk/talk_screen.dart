import 'package:flutter/widgets.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../../store/channels.dart';
import '../../store/select.dart';
import '../../words/words.dart';
import '../not_ported.dart';

/// A conversation: `Conversation.tsx`.
class TalkScreen extends StatelessWidget {
  const TalkScreen(this.channelId, {super.key});
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Select(
    (state) => switch (talkIn(state, channelId)) {
      null => '',
      final talk => channelName(state, talk),
    },
    builder: (context, name, _) => NotPorted(title: name, back: t.conversation.back),
  );
}
