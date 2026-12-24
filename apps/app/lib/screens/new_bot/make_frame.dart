import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/page_frame.dart';

/// The room that the bot has over the fields, or beside them.
typedef Stage = ({double width, double height, double face});

/// A page about one bot: the bot over its fields, or beside them where there is room.
class MakeFrame extends StatelessWidget {
  const MakeFrame({
    required this.title,
    required this.back,
    required this.onBack,
    required this.bot,
    required this.fields,
    this.stage = usual,
    this.stays = false,
    this.first,
    this.under,
    this.aside,
    this.foot,
    this.scroll,
    this.ground,
    this.focused = true,
    super.key,
  });

  static const Stage usual = (width: 112, height: 112, face: 104);
  static const Stage _beside = (width: 176, height: 176, face: 168);
  static const Stage _low = (width: 76, height: 76, face: 72);

  final String title;
  final String back;
  final VoidCallback onBack;
  final Widget Function(BuildContext context, Stage stage, {required bool two}) bot;

  /// `two`: they are beside the bot, and there is room for more in a line.
  final Widget Function(BuildContext context, {required bool two}) fields;

  /// In one column.
  final Stage stage;

  /// In one column the bot is always in sight, as its face is chosen.
  final bool stays;

  /// Over both columns: what stopped the owner.
  final Widget? first;
  final String? under;

  /// At the end of the header.
  final Widget? aside;
  final Widget? foot;
  final ScrollController? scroll;

  /// The focus of what scrolls, for when the control that had it is gone.
  final FocusNode? ground;
  final bool focused;

  @override
  Widget build(BuildContext context) => AboveKeyboard(
    child: PageFrame(
      title: title,
      under: under,
      back: back,
      onBack: onBack,
      aside: aside,
      foot: foot,
      scroll: scroll,
      scrollFocus: ground,
      focused: focused,
      notice: first == null
          ? null
          : Center(
              child: ConstrainedBox(constraints: const BoxConstraints(maxWidth: 680), child: first),
            ),
      topStays: stays,
      top: Builder(
        builder: (context) {
          final two = PageFrame.hasTwoColumns(context);
          final low = stays && MediaQuery.heightOf(context) <= 700;
          return bot(
            context,
            two
                ? _beside
                : low
                ? _low
                : stage,
            two: two,
          );
        },
      ),
      child: Builder(builder: (context) => fields(context, two: PageFrame.hasTwoColumns(context))),
    ),
  );
}

/// Keeps a page, with the button at its foot, over the keyboard of a phone.
///
/// STAND-IN: neither the shell nor `PageFrame` makes room for a keyboard.
class AboveKeyboard extends StatelessWidget {
  const AboveKeyboard({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => ColoredBox(
    // The keyboard of iOS has round corners, and what is behind them is seen.
    color: context.talk.background,
    child: Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: child,
    ),
  );
}
