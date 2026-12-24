import 'package:flutter/widgets.dart';

import '../../routes/route.dart';
import '../../words/words.dart';
import '../not_ported.dart';

/// The face of a bot: `BotFace.tsx`, `FaceParts.tsx`.
class BotFaceScreen extends StatelessWidget {
  const BotFaceScreen({this.editing, super.key});

  /// The bot it is the face of. Null: the one being made.
  final EditBotRoute? editing;

  @override
  Widget build(BuildContext context) => NotPorted(title: t.face.title, back: t.newBot.back);
}
