import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../words/words.dart';
import '../devices/lines.dart';
import '../devices/wide_card.dart';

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

  /// The least a text beside the code is read in.
  static const _textRoom = 190.0;

  /// Whether a card in [width] has room for the code beside the text.
  static bool fits(BuildContext context, double width) =>
      width >= 2 * WideCard.around + _wideCodeSize + _gap + MediaQuery.textScalerOf(context).scale(_textRoom);

  @override
  Widget build(BuildContext context) => isWide
      ? WideCard(
          icon: Pic.link,
          head: t.link.head,
          aside: aside,
          says: says,
          focused: true,
          maxWidth: 660,
          body: (sentence) {
            final text = Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [sentence, const SizedBox(height: 20), then],
            );
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (code case final code?)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: _gap,
                    children: [
                      Padding(padding: const EdgeInsets.only(top: 18), child: code(_wideCodeSize)),
                      Expanded(child: text),
                    ],
                  )
                else
                  text,
                const SizedBox(height: 20),
                DashedLine(context.talk.border),
                const SizedBox(height: 14),
                or,
              ],
            );
          },
        )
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
