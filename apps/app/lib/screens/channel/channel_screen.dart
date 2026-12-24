import 'package:flutter/widgets.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../../words/words.dart';
import '../not_ported.dart';

/// Makes a channel, or changes one: `ChannelPage.tsx`.
class ChannelScreen extends StatelessWidget {
  const ChannelScreen({this.channelId, super.key});

  /// The channel it changes. Null: a new one.
  final ChannelId? channelId;

  @override
  Widget build(BuildContext context) => NotPorted(title: t.channelPage.title, back: t.newBot.back);
}
