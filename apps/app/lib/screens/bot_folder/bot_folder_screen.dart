import 'package:flutter/widgets.dart';

import '../../routes/route.dart';
import '../../words/words.dart';
import '../not_ported.dart';

/// The folder of a bot: `BotFolder.tsx`.
class BotFolderScreen extends StatelessWidget {
  const BotFolderScreen({this.editing, super.key});

  /// The bot it is the folder of. Null: the one being made.
  final EditBotRoute? editing;

  @override
  Widget build(BuildContext context) => NotPorted(title: t.folders.title, back: t.newBot.back);
}
