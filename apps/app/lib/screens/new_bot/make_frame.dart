import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/page_frame.dart';

/// Stands for the bot that is being made, whose face goes from page to page.
const newBotFace = 'the bot being made';

/// A page about one bot, in its colour: the bot over its fields.
class MakeFrame extends StatelessWidget {
  const MakeFrame({
    required this.title,
    required this.back,
    required this.onBack,
    required this.look,
    required this.bot,
    required this.fields,
    this.first,
    this.under,
    this.foot,
    this.scroll,
    this.ground,
    this.focused = true,
    super.key,
  });

  final String title;
  final String back;
  final VoidCallback onBack;
  final Look look;
  final Widget bot;
  final Widget fields;

  /// Over the bot: what stopped the owner.
  final Widget? first;
  final String? under;
  final Widget? foot;
  final ScrollController? scroll;

  /// The focus of what scrolls, for when the control that had it is gone.
  final FocusNode? ground;
  final bool focused;

  @override
  Widget build(BuildContext context) => TalkGround(
    paint: paintOf(look),
    child: PageFrame(
      title: title,
      under: under,
      back: back,
      onBack: onBack,
      foot: foot,
      scroll: scroll,
      scrollFocus: ground,
      focused: focused,
      notice: first,
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [bot, fields]),
    ),
  );
}
