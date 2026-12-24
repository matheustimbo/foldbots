import 'package:flutter/widgets.dart';

import '../../routes/route.dart';
import '../../words/words.dart';
import '../not_ported.dart';

/// Edits, pauses and removes a bot: `EditBot.tsx`.
class EditBotScreen extends StatelessWidget {
  const EditBotScreen(this.route, {super.key});
  final EditBotRoute route;

  @override
  Widget build(BuildContext context) => NotPorted(title: '', back: t.newBot.back);
}
