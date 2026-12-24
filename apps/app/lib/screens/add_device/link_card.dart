import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/folded.dart';
import '../../ui/icon.dart';
import '../../words/words.dart';
import '../devices/lines.dart';

/// The card of a link that is open: a [PaperCard], and with the places at the side a wider one, where the code stands
/// beside what it is for.
class LinkCard extends StatelessWidget {
  const LinkCard({
    required this.aside,
    required this.says,
    required this.code,
    required this.then,
    required this.or,
    required this.isWide,
    super.key,
  });

  /// At the end of the head: how long it lasts.
  final Widget aside;
  final String says;

  /// Draws the code at a size. Null: there is none to point a camera at.
  final Widget Function(double size)? code;

  /// What to do with the code.
  final Widget then;

  /// The other way: the link itself.
  final Widget or;
  final bool isWide;

  static const _codeSize = 216.0;
  static const _wideCodeSize = 232.0;
  static const _gap = 24.0;
  static const _around = 18.0;

  /// The least a text beside the code is read in.
  static const _textRoom = 190.0;

  /// Whether a card in [width] has room for the code beside the text.
  static bool fits(BuildContext context, double width) =>
      width >= 2 * _around + _wideCodeSize + _gap + MediaQuery.textScalerOf(context).scale(_textRoom);

  @override
  Widget build(BuildContext context) => isWide
      ? _WideCard(aside: aside, says: says, code: code?.call(_wideCodeSize), then: then, or: or)
      : PaperCard(
          icon: Pic.link,
          head: t.link.head,
          aside: aside,
          says: says,
          focused: true,
          children: [
            if (code case final code?) ...[const SizedBox(height: 16), Center(child: code(_codeSize))],
            const SizedBox(height: 12),
            then,
            const SizedBox(height: 14),
            DashedLine(context.talk.border),
            const SizedBox(height: 14),
            or,
          ],
        );
}

/// Stand-in for a [PaperCard] that would take a width and something beside its sentence.
class _WideCard extends StatefulWidget {
  const _WideCard({required this.aside, required this.says, required this.code, required this.then, required this.or});
  final Widget aside;
  final String says;
  final Widget? code;
  final Widget then;
  final Widget or;

  @override
  State<_WideCard> createState() => _WideCardState();
}

class _WideCardState extends State<_WideCard> {
  final _says = FocusNode(debugLabel: 'the sentence of a card', skipTraversal: true);

  @override
  void initState() {
    super.initState();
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
    final text = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 13),
        Semantics(
          container: true,
          header: true,
          child: Focus(
            focusNode: _says,
            child: Text(widget.says, style: TextStyles.question),
          ),
        ),
        const SizedBox(height: 20),
        widget.then,
      ],
    );
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 660),
        child: Folded(
          color: talk.balloon,
          line: talk.border,
          flap: talk.fold,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(LinkCard._around, 16, LinkCard._around, LinkCard._around),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.only(right: 8, bottom: 11),
                  child: Row(
                    spacing: 7,
                    children: [
                      PicIcon(Pic.link, size: 17, stroke: 1.9, color: talk.letterTitle),
                      Expanded(
                        child: Text(t.link.head, style: TextStyles.noteStrong.copyWith(color: talk.letterTitle)),
                      ),
                      DefaultTextStyle.merge(
                        style: TextStyles.note.copyWith(color: talk.support),
                        child: widget.aside,
                      ),
                    ],
                  ),
                ),
                Padding(padding: const EdgeInsets.only(right: 8), child: DashedLine(talk.border)),
                if (widget.code case final code?)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: LinkCard._gap,
                    children: [
                      Padding(padding: const EdgeInsets.only(top: 18), child: code),
                      Expanded(child: text),
                    ],
                  )
                else
                  text,
                const SizedBox(height: 20),
                DashedLine(talk.border),
                const SizedBox(height: 14),
                widget.or,
              ],
            ),
          ),
        ),
      ),
    );
  }
}
