import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../platform/device.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../words/sentences.dart';
import '../words/words.dart';
import 'confirm.dart';
import 'shared_width.dart';

/// What the app has to say above the list, or above a page that stands alone.
class NoticeSheet extends StatelessWidget {
  const NoticeSheet({
    required this.child,
    this.padding = const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
    super.key,
  });
  final Widget child;
  final EdgeInsets padding;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Sizes.sheetMargin, vertical: 8),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: color.sheet,
          borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetRadius)),
        ),
        child: Padding(
          padding: padding,
          child: DefaultTextStyle.merge(
            style: TextStyles.hint.copyWith(color: color.hintStrong),
            child: child,
          ),
        ),
      ),
    );
  }
}

/// That the service is not there, for as long as it is not. Nothing while it is.
class ConnectionBanner extends StatelessWidget {
  const ConnectionBanner({super.key}) : bare = false;

  /// With no sheet of its own, as in the line under the name of a conversation.
  const ConnectionBanner.bare({super.key}) : bare = true;

  final bool bare;

  Widget _on(BuildContext context, Widget child) => bare
      ? DefaultTextStyle.merge(
          style: TextStyles.hint.copyWith(color: context.fold.color.hintStrong),
          child: child,
        )
      : NoticeSheet(child: child);

  @override
  Widget build(BuildContext context) => Select(
    (state) => (state.status, state.closed),
    builder: (context, connection, _) {
      final (status, closed) = connection;
      if (status == ConnectionStatus.live) return const SizedBox.shrink();
      final says = Semantics(
        container: true,
        liveRegion: true,
        child: Text(status == ConnectionStatus.outdated ? t.app.outdated : closedText(closed) ?? t.app.reconnecting),
      );
      final reload = ThisDevice.of(context).reload;
      if (status != ConnectionStatus.outdated || reload == null) return _on(context, says);
      final shown = ClientScope.of(context);
      return _on(
        context,
        SharedWidth(
          gap: 12,
          lineGap: 0,
          children: [
            Share(from: 220, child: says),
            Share(
              of: 0,
              // What was written and not sent lives in the page.
              child: Confirm.link(
                of: 'page',
                says: t.app.reload,
                does: t.confirm.reloadDoes,
                loses: shown.hasUnsent,
                onConfirm: reload,
                style: TextStyles.hintStrong.copyWith(color: context.fold.color.hintStrong),
              ),
            ),
          ],
        ),
      );
    },
  );
}
