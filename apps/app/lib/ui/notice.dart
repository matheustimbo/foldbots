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

/// Whether the app has something to say of its connection. While the version changes, a band over everything says why
/// there is none, between two tries and during each.
bool isToTellOfConnection(ClientState state) =>
    state.status != ConnectionStatus.live &&
    (state.status == ConnectionStatus.outdated || !isChanging(state) || closedText(state.closed) != null);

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
    (state) => isToTellOfConnection(state) ? (state.status, state.closed) : null,
    builder: (context, connection, _) {
      if (connection == null) return const SizedBox.shrink();
      final (status, closed) = connection;
      if (status == ConnectionStatus.outdated) return _on(context, const Outdated());
      final says = Semantics(container: true, liveRegion: true, child: Text(closedText(closed) ?? t.app.reconnecting));
      return _on(context, says);
    },
  );
}

/// That the page is of a version that went, and the way to another.
class Outdated extends StatelessWidget {
  const Outdated({super.key});

  @override
  Widget build(BuildContext context) {
    final says = Semantics(container: true, liveRegion: true, child: Text(t.app.outdated));
    final reload = ThisDevice.of(context).reload;
    if (reload == null) return says;
    return SharedWidth(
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
            loses: ClientScope.of(context).hasUnsent,
            onConfirm: reload,
            style: TextStyles.hintStrong.copyWith(color: context.fold.color.hintStrong),
          ),
        ),
      ],
    );
  }
}
