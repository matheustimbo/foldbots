import 'dart:math';

import 'package:flutter/widgets.dart';

/// Keeps [child] over a phone's keyboard, but for the [spared] at its foot, which something else has already. What is in
/// it finds no keyboard to make room for.
class AboveKeyboard extends StatelessWidget {
  const AboveKeyboard({required this.child, this.spared = 0, super.key});
  final double spared;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(bottom: max(0, MediaQuery.viewInsetsOf(context).bottom - spared)),
    child: MediaQuery.removeViewInsets(context: context, removeBottom: true, child: child),
  );
}
