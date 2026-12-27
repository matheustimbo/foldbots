import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';
import 'moved.dart';

import 'rows.dart';

/// A row of a [SheetRows] that opens on what is under it. Opened, it comes into view, and when what has the focus in it
/// goes away the focus comes to the row.
class Fold extends StatefulWidget {
  const Fold({
    required this.icon,
    required this.name,
    required this.open,
    required this.onToggle,
    this.says,
    this.locked = false,
    this.quiet = false,
    this.dim = false,
    this.focusNode,
    this.child,
    super.key,
  });

  final Pic icon;
  final String name;

  /// Under the name.
  final Widget? says;

  /// It opens on why it cannot change now.
  final bool locked;

  /// What it is about is done, or cannot be done: its name is faint.
  final bool quiet;

  /// It says why it does nothing: its name is faint, and it has no ground under the pointer.
  final bool dim;
  final bool open;
  final VoidCallback onToggle;
  final FocusNode? focusNode;

  /// What it opens on. Null: rows of its own come under it.
  final Widget? child;

  @override
  State<Fold> createState() => _FoldState();
}

class _FoldState extends State<Fold> with SingleTickerProviderStateMixin {
  late final _arrow = AnimationController(vsync: this, value: widget.open ? 1 : 0);
  late final _angle = _arrow.drive(CurveTween(curve: Curves.ease)).drive(Tween<double>(begin: 0, end: 0.25));
  FocusNode? _own;
  FocusNode get _row => widget.focusNode ?? (_own ??= FocusNode(debugLabel: widget.name));

  final _inside = FocusNode(debugLabel: 'what a row opened', canRequestFocus: false, skipTraversal: true);

  /// What has the focus in it.
  FocusNode? _held;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_focusMoved);
  }

  @override
  void didUpdateWidget(Fold old) {
    super.didUpdateWidget(old);
    if (widget.open == old.open) return;
    final to = widget.open ? 1.0 : 0.0;
    _arrow.animateTo(to, duration: Motion.of(context, Motion.unfold));
    if (widget.open) WidgetsBinding.instance.addPostFrameCallback((_) => _show());
  }

  void _show() {
    if (!mounted) return;
    final box = context.findRenderObject()! as RenderBox;
    // Some of the page around it stays in view.
    box.showOnScreen(rect: const EdgeInsets.fromLTRB(0, 8, 0, 12).inflateRect(Offset.zero & box.size));
  }

  void _focusMoved() {
    final now = FocusManager.instance.primaryFocus;
    final held = _held;
    _held = now != null && now.ancestors.contains(_inside) ? now : null;
    // It went away, and did not only lose the focus. Flutter gives that to whatever had it before.
    if (held == null || held.parent != null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _row.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  @override
  void dispose() {
    FocusManager.instance.removeListener(_focusMoved);
    _arrow.dispose();
    _inside.dispose();
    _own?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final side = RowPlace.maybeOf(context)?.inCard ?? false ? 18.0 : SheetRow.side;
    final arrow = RotationTransition(
      turns: _angle,
      child: PicIcon(Pic.chevronRight, size: 17, color: talk.support),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        SheetRow(
          onPress: widget.onToggle,
          expanded: widget.open,
          focusNode: _row,
          dim: widget.dim,
          lights: !widget.dim,
          padding: EdgeInsets.symmetric(horizontal: side, vertical: 9),
          lineStart: side,
          face: RowPic(widget.icon),
          end: Padding(
            padding: const EdgeInsets.only(left: 10),
            child: widget.locked
                ? Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: 6,
                    children: [
                      PicIcon(Pic.lock, size: 17, color: talk.support),
                      arrow,
                    ],
                  )
                : arrow,
          ),
          child: RowWords(name: widget.name, says: widget.says, quiet: widget.quiet || widget.dim),
        ),
        if (widget.child case final child? when widget.open)
          Padding(
            padding: EdgeInsets.fromLTRB(side, 0, side, 13),
            child: Drawing(
              listens: _arrow,
              as: (_) {
                if (!_arrow.isAnimating) return null;
                final left = 1 - Curves.easeOut.transform(_arrow.value);
                return (at: Matrix4.translationValues(0, -6 * left, 0), alpha: 1 - 0.9 * left);
              },
              child: Focus(focusNode: _inside, includeSemantics: false, child: child),
            ),
          ),
      ],
    );
  }
}
