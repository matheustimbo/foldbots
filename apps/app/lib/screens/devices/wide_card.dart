import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/folded.dart';
import '../../ui/icon.dart';
import 'lines.dart';

/// Stand-in for a `PaperCard` that would take the room it is given, and something beside its sentence.
class WideCard extends StatefulWidget {
  const WideCard({
    required this.icon,
    required this.head,
    required this.says,
    required this.body,
    this.aside,
    this.wrong = false,
    this.focused = false,
    this.maxWidth = double.infinity,
    super.key,
  });

  final Pic icon;
  final String head;
  final Widget? aside;
  final String says;

  /// Something is wrong, and not only over.
  final bool wrong;

  /// The focus goes to its sentence as it comes, so a screen reader reads it.
  final bool focused;
  final double maxWidth;

  /// Under the head: the sentence, as it is given here, and what goes with it.
  final Widget Function(Widget sentence) body;

  /// The space at each side of what is in it.
  static const around = 18.0;

  @override
  State<WideCard> createState() => _WideCardState();
}

class _WideCardState extends State<WideCard> {
  final _says = FocusNode(debugLabel: 'the sentence of a card', skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (!widget.focused) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _says.requestFocus();
    });
  }

  @override
  void dispose() {
    _says.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final headColor = widget.wrong ? context.fold.color.stoppedTalk : talk.letterTitle;
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: widget.maxWidth),
        child: Folded(
          color: talk.balloon,
          line: talk.border,
          flap: widget.wrong ? SignColors.stopped : talk.fold,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(WideCard.around, 16, WideCard.around, WideCard.around),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.only(right: 8, bottom: 11),
                  child: Row(
                    spacing: 7,
                    children: [
                      PicIcon(widget.icon, size: 17, stroke: 1.9, color: headColor),
                      Expanded(
                        child: Text(widget.head, style: TextStyles.noteStrong.copyWith(color: headColor)),
                      ),
                      if (widget.aside case final aside?)
                        DefaultTextStyle.merge(
                          style: TextStyles.note.copyWith(color: talk.support),
                          child: aside,
                        ),
                    ],
                  ),
                ),
                Padding(padding: const EdgeInsets.only(right: 8), child: DashedLine(talk.border)),
                widget.body(
                  Padding(
                    padding: const EdgeInsets.only(top: 13),
                    child: Semantics(
                      container: true,
                      header: true,
                      child: Focus(
                        focusNode: _says,
                        child: Text(widget.says, style: TextStyles.question),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
