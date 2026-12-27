import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/pill.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';

// What the lists that stand where the conversations do have in common: those of the tasks and of the routines.

/// Whose things the list has. It opens the menu that changes it.
class BotFilter extends StatelessWidget {
  const BotFilter(
    this.only, {
    required this.all,
    required this.label,
    required this.focusNode,
    required this.onPress,
    super.key,
  });

  /// Null: of every bot.
  final BotId? only;

  /// What it says without [only].
  final String all;

  /// For a screen reader, with what it says now.
  final String Function(String now) label;
  final FocusNode focusNode;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Select(
    (state) => only == null ? null : writerIn(state, only!),
    builder: (context, bot, _) {
      final color = context.fold.color;
      final says = bot?.name ?? all;
      return Press(
        onPress: onPress,
        focusNode: focusNode,
        label: label(says),
        radius: PillFace.radius,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: color.wash,
            borderRadius: PillFace.radius,
            border: Border.all(color: color.edge),
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: Sizes.touch),
            child: Padding(
              padding: EdgeInsets.fromLTRB(bot == null ? 13 : 9, 6, 13, 6),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: 8,
                children: [
                  if (bot != null) Avatar.still(bot, size: 24),
                  Flexible(
                    child: Said(says, lines: 1, style: TextStyles.choice.copyWith(color: color.text)),
                  ),
                  PicIcon(Pic.chevronDown, size: 15, color: color.text),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );
}

/// A bot, in the menu of the filter.
class FilterBotRow extends StatelessWidget {
  const FilterBotRow(this.bot, {required this.onPress, super.key});
  final Bot bot;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    label: spokenName(bot),
    radius: const BorderRadius.all(Radius.circular(14)),
    hoverColor: context.fold.color.wash,
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 51),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6),
        child: Row(
          spacing: 11,
          children: [
            Avatar.still(bot, size: 30),
            Expanded(
              child: Said.bot(
                bot,
                lines: 1,
                style: TextStyles.place.copyWith(color: context.fold.color.text),
                beside: TextStyles.aside.copyWith(color: context.fold.color.hint),
              ),
            ),
          ],
        ),
      ),
    ),
  );
}

/// The name of a group of rows.
class GroupName extends StatelessWidget {
  const GroupName(this.name, {super.key});
  final String name;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(4, 20, 4, 9),
    child: Semantics(
      header: true,
      child: Text(name, style: TextStyles.group.copyWith(color: context.fold.color.hint)),
    ),
  );
}

/// Under the groups: that more is on its way, or did not come, or that there is more to read.
class UnderList extends StatelessWidget {
  const UnderList({this.says, this.act, this.onPress, this.isTrouble = false, super.key});
  final String? says;
  final String? act;
  final VoidCallback? onPress;
  final bool isTrouble;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Padding(
      padding: const EdgeInsets.only(top: 18),
      child: Column(
        children: [
          if (says case final says?)
            Semantics(
              container: true,
              liveRegion: true,
              child: Text(
                says,
                textAlign: TextAlign.center,
                style: TextStyles.hint.copyWith(color: isTrouble ? color.stoppedTalk : color.hint),
              ),
            ),
          if ((act, onPress) case (final act?, final onPress?))
            Press(
              onPress: onPress,
              radius: PillFace.radius,
              hoverColor: color.wash,
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: Sizes.touch),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
                  child: Center(
                    widthFactor: 1,
                    heightFactor: 1,
                    child: Text(act, style: TextStyles.choice.copyWith(color: color.brand)),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
