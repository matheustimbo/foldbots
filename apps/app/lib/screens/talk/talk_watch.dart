import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import 'memory.dart';

/// What the conversations do whatever page is open: that a text not sent would be lost, as `hasUnsent` of `memory.ts`,
/// and that what was half written in a channel goes with it, whoever removes it.
class TalkWatch extends StatefulWidget {
  const TalkWatch({required this.child, super.key});
  final Widget child;

  @override
  State<TalkWatch> createState() => _TalkWatchState();
}

class _TalkWatchState extends State<TalkWatch> {
  late final Shown _shown = ClientScope.of(context);
  late final TalkMemory _memory = PageMemory.of(context).one(TalkMemory.new);
  late final Cancel _release;

  @override
  void initState() {
    super.initState();
    _release = _shown.holdsUnsent(() => _memory.hasUnsent(_shown.state));
    _shown.addListener(_forget);
  }

  void _forget() {
    final state = _shown.state;
    if (_memory.drafts.isEmpty && _memory.photos.isEmpty || state.status != ConnectionStatus.live) return;
    bool isGone(ChannelId channelId) => talkIn(state, channelId) == null;
    _memory.drafts.removeWhere((channelId, _) => isGone(channelId));
    _memory.photos.removeWhere((channelId, _) => isGone(channelId));
  }

  @override
  void dispose() {
    _shown.removeListener(_forget);
    _release();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
