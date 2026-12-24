import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';

/// The notices that the service was asked to dismiss, until it says what came of it. The page still tells of them. Null:
/// nothing was asked.
final class Solving extends ValueNotifier<FolderNotices?> {
  Solving() : super(null);
  static Solving of(BuildContext context) => PageMemory.of(context).one(Solving.new);
}

/// What came of the notices that the owner asked to dismiss, whatever page is open: `useNotMine` of `App.tsx`. They
/// leave every device, which only the service can say.
class NotMineWatch extends StatefulWidget {
  const NotMineWatch({required this.child, super.key});
  final Widget child;

  @override
  State<NotMineWatch> createState() => _NotMineWatchState();
}

class _NotMineWatchState extends State<NotMineWatch> {
  late final Solving _solving = Solving.of(context);
  Shown? _shown;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown = ClientScope.of(context);
    if (identical(shown, _shown)) return;
    _shown?.removeListener(_changed);
    _shown = shown..addListener(_changed);
  }

  @override
  void dispose() {
    _shown?.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final asked = _solving.value;
    final state = _shown!.state;
    // A device that is out says nothing of the space.
    if (asked == null || state.space == null) return;
    final ids = {for (final each in asked.held) each.notice.noticeId};
    if (state.pending.values.any((c) => c is NoticeBots && c.notices.any((n) => ids.contains(n.noticeId)))) return;
    _solving.value = null;
    final words = t.folderNotice.page;
    if (state.noticesRefused.any(ids.contains)) return Toaster.of(context).say(words.refused);
    Toaster.of(context).say(words.dismissed);
    final router = RouterScope.of(context);
    if (router.value == FixedRoute.notMine) router.up();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
