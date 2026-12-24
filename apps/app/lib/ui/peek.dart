import 'package:flutter/widgets.dart';

import '../shell/swipe_back.dart';

/// A page that may be only looked at: the one below another that a finger drags. The owner did not go to it, and may not.
class Peek extends StatefulWidget {
  const Peek({required this.isPeeked, required this.child, super.key});
  final bool isPeeked;
  final Widget child;

  /// Whether the owner only looks at what [context] is in.
  static bool on(BuildContext context) => _of(context) != null;

  static _PeekState? _of(BuildContext context) {
    if (!SwipeBack.isHere) return null;
    final peek = context.findAncestorStateOfType<_PeekState>();
    return peek != null && peek.widget.isPeeked ? peek : null;
  }

  @override
  State<Peek> createState() => _PeekState();
}

class _PeekState extends State<Peek> {
  final _waiting = <VoidCallback>[];

  /// What is below learns it in the build that makes it the page, as a page that opens does.
  @override
  void didUpdateWidget(Peek old) {
    super.didUpdateWidget(old);
    if (widget.isPeeked) return;
    for (final act in _waiting) {
      act();
    }
    _waiting.clear();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

extension OnceHere on State {
  /// What a page does because the owner came to it, such as to take the focus or to ask the service for something: [act]
  /// now, or, while they only look at the page, as they come. It may be called as this state begins.
  void onceHere(VoidCallback act) {
    final peek = Peek._of(context);
    if (peek == null) return act();
    peek._waiting.add(() {
      if (mounted) act();
    });
  }
}
