import 'dart:math';

import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/covered.dart';
import '../../ui/glass.dart';
import 'boxes.dart';

/// The frame of a conversation: the log from the top of the page to its foot, and over it the header, and the field with
/// what stands over that.
class TalkFrame extends StatelessWidget {
  const TalkFrame({required this.head, required this.log, required this.foot, required this.jump, super.key});
  final Widget head;

  /// Finds its [LogRoom] by [LogRoomOf].
  final Widget log;
  final Widget foot;

  /// Floats over the log, beside its foot, and covers nothing that counts.
  final Widget jump;

  @override
  Widget build(BuildContext context) {
    final color = context.talk.background;
    return CoveredPage(
      head: head,
      headFade: Fades.top(color: color),
      body: log,
      foot: foot,
      footFade: Fades.foot(color: color),
      light: 26,
      jump: jump,
    );
  }
}

/// Tells [child] its [LogRoom].
class LogRoomOf extends StatelessWidget {
  const LogRoomOf({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => CoveredBy(
    builder: (context, room) =>
        LogRoom(height: max(0, room.height - room.top - room.foot), top: room.top, foot: room.foot, child: child),
  );
}
