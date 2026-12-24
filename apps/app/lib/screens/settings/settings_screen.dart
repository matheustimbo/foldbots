import 'package:flutter/widgets.dart';

import '../../shell/spine.dart';
import '../../theme/theme.dart';
import '../../words/words.dart';

/// The settings, where the list stands: `Settings.tsx`.
class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context) => Spine(
    top: Align(
      alignment: AlignmentDirectional.centerStart,
      child: Semantics(header: true, child: Text(t.settings.title, style: TextStyles.space, maxLines: 1)),
    ),
    child: const SizedBox.expand(),
  );
}
