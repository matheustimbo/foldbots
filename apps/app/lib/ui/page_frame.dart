import 'package:flutter/widgets.dart';

import '../shell/layout.dart';
import '../theme/theme.dart';
import 'icon.dart';
import 'notice.dart';
import 'press.dart';

/// A page over the list, or beside it: its header, what scrolls, and what stays at its foot.
class PageFrame extends StatefulWidget {
  const PageFrame({
    required this.title,
    required this.back,
    required this.onBack,
    required this.child,
    this.under,
    this.aside,
    this.foot,
    this.notice,
    this.scroll,
    this.focused = true,
    super.key,
  });

  final String title;

  /// Under the title, while something goes on.
  final String? under;

  /// What the arrow says.
  final String back;

  /// Null: what is above is beside it, and there is no arrow.
  final VoidCallback? onBack;

  /// At the end of the header.
  final Widget? aside;
  final Widget? foot;

  /// What the app says above everything else, under what it says of the connection.
  final Widget? notice;
  final ScrollController? scroll;

  /// The focus goes to the title as the page opens, unless something in it takes the focus.
  final bool focused;

  /// In a column of 680 at most. A page that has a list of its own does without this frame.
  final Widget child;

  @override
  State<PageFrame> createState() => _PageFrameState();
}

class _PageFrameState extends State<PageFrame> {
  final _title = FocusNode(debugLabel: 'the title of the page', skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (!widget.focused) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _title.requestFocus();
    });
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final beside = context.shellWidth.beside;
    final safe = MediaQuery.paddingOf(context);
    final line = BorderSide(color: color.border, width: Sizes.border);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: widget.title,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: talk.background,
          border: beside ? Border(left: line) : null,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            DecoratedBox(
              decoration: BoxDecoration(
                color: talk.top,
                border: Border(bottom: line),
              ),
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: (beside ? Sizes.talkTopWide : Sizes.talkTop) + safe.top),
                child: Padding(
                  padding: EdgeInsets.fromLTRB(
                    beside ? 16 : (widget.onBack == null ? 16 : 2),
                    4 + safe.top,
                    beside ? 16 : 12,
                    4,
                  ),
                  child: Row(
                    children: [
                      if (widget.onBack case final onBack?)
                        Transform.translate(
                          offset: Offset(beside ? -12 : 0, 0),
                          child: IconButtonOf(Pic.arrowLeft, label: widget.back, onPress: onBack, size: 23, width: 46),
                        ),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Focus(
                              focusNode: _title,
                              child: Semantics(
                                header: true,
                                child: Text(widget.title, style: TextStyles.title.copyWith(color: color.text)),
                              ),
                            ),
                            if (widget.under case final under?)
                              Semantics(
                                liveRegion: true,
                                child: Text(under, style: TextStyles.situation.copyWith(color: talk.support)),
                              ),
                          ],
                        ),
                      ),
                      ?widget.aside,
                    ],
                  ),
                ),
              ),
            ),
            Expanded(
              child: SingleChildScrollView(
                controller: widget.scroll,
                padding: EdgeInsets.only(top: beside ? 18 : 12, bottom: 20 + (widget.foot == null ? safe.bottom : 0)),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    // Beside the list, the list says it.
                    if (!beside) const ConnectionBanner(),
                    ?widget.notice,
                    Center(
                      child: ConstrainedBox(constraints: const BoxConstraints(maxWidth: 680), child: widget.child),
                    ),
                  ],
                ),
              ),
            ),
            if (widget.foot case final foot?)
              DecoratedBox(
                decoration: BoxDecoration(border: Border(top: line)),
                child: Padding(padding: EdgeInsets.fromLTRB(16, 10, 16, 12 + safe.bottom), child: foot),
              ),
          ],
        ),
      ),
    );
  }
}

/// A button that is only a picture, in the room of a finger. [label] is what it says aloud.
class IconButtonOf extends StatelessWidget {
  const IconButtonOf(
    this.pic, {
    required this.label,
    required this.onPress,
    this.size = 24,
    this.stroke = 2,
    this.width = Sizes.touch,
    this.focusColor,
    this.focusNode,
    this.color,
    super.key,
  });
  final Pic pic;
  final String label;
  final VoidCallback onPress;
  final double size;
  final double stroke;
  final double width;
  final Color? focusColor;
  final FocusNode? focusNode;
  final Color? color;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    label: label,
    focusColor: focusColor,
    focusNode: focusNode,
    radius: const BorderRadius.all(Radius.circular(12)),
    child: SizedBox(
      width: width,
      height: Sizes.touch,
      child: Center(
        child: PicIcon(pic, size: size, stroke: stroke, color: color),
      ),
    ),
  );
}
