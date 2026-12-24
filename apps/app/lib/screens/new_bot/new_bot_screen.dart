import 'package:flutter/widgets.dart';

import '../../words/words.dart';
import '../not_ported.dart';

/// Makes a bot: `NewBot.tsx`, `QuickBot.tsx`, `GuidedBot.tsx`.
class NewBotScreen extends StatelessWidget {
  const NewBotScreen({super.key});

  @override
  Widget build(BuildContext context) => NotPorted(title: t.newBot.title, back: t.newBot.back);
}
