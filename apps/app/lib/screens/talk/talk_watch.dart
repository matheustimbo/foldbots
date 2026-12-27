import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/answerers.dart';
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
  late final Answerers _answerers = Answerers.of(context);
  late final Cancel _release;

  @override
  void initState() {
    super.initState();
    _release = _shown.holdsUnsent(() => _memory.hasUnsent(_shown.state));
    _shown.addListener(_forget);
  }

  void _forget() {
    final state = _shown.state;
    _answerers.look(state);
    if (_memory.drafts.isEmpty || state.status != ConnectionStatus.live) return;
    _memory.drafts.removeWhere((channelId, _) => talkIn(state, channelId) == null);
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
