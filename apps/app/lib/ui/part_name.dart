import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// The name of a part of a page, over its rows.
class PartName extends StatelessWidget {
  const PartName(this.name, {this.aside, super.key});
  final String name;
  final Widget? aside;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(4, 2, 4, 5),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.baseline,
      textBaseline: TextBaseline.alphabetic,
      spacing: 12,
      children: [
        Expanded(
          child: Semantics(
            header: true,
            child: Text(name, style: TextStyles.group.copyWith(color: context.talk.support)),
          ),
        ),
        ?aside,
      ],
    ),
  );
}
