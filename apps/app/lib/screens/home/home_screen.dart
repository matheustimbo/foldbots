import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/notices.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/groups.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';

/// The list: `Home.tsx`.
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  final _title = FocusNode(debugLabel: 'the name of the space', skipTraversal: true);

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Spine(
    strip: NoticesStrip(onLast: _title.requestFocus),
    top: Row(
      children: [
        Expanded(
          child: Select(
            (state) => state.space?.name ?? '',
            builder: (context, name, _) => Focus(
              focusNode: _title,
              child: Semantics(header: true, child: Said(name, style: TextStyles.space, lines: 1)),
            ),
          ),
        ),
        if (context.shellWidth.placesAside)
          const Padding(
            padding: EdgeInsets.only(left: 4, right: 14),
            child: PlusButton(width: Sizes.newWidthTop, height: Sizes.newHeightTop),
          ),
      ],
    ),
    child: Select(
      _channels,
      same: listEquals<ChannelId>,
      builder: (context, channels, _) => ListView.builder(
        padding: const EdgeInsets.symmetric(vertical: 4),
        itemCount: channels.length,
        itemBuilder: (context, i) => _Row(channels[i], key: ValueKey(channels[i])),
      ),
    ),
  );
}

List<ChannelId> _channels(ClientState state) {
  final groups = groupsOf(state);
  return [
    for (final group in RowGroup.values)
      for (final row in groups.of(group)) row.channelId,
  ];
}

/// One conversation. It reads itself from the state, so an event of another one does not rebuild it.
class _Row extends StatelessWidget {
  const _Row(this.channelId, {super.key});
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Select(
    (state) => talkIn(state, channelId),
    builder: (context, talk, _) {
      if (talk == null) return const SizedBox.shrink();
      final color = context.fold.color;
      return Press(
        onPress: () => RouterScope.of(context).go(TalkRoute(channelId), beside: context.shellWidth.beside),
        hoverColor: color.hover,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 8),
          child: Select(
            (state) => directBot(state, talk),
            builder: (context, bot, _) => Row(
              spacing: 12,
              children: [
                if (bot != null) Avatar(bot, size: Sizes.rowBot),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      bot == null
                          ? Said(talk.name ?? '', style: TextStyles.strong, lines: 1)
                          : Said.bot(bot, style: TextStyles.strong, lines: 1),
                      if (talk.lastMessage case final last?)
                        Said(last.text, style: TextStyles.hint.copyWith(color: color.hint), lines: 1),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}
