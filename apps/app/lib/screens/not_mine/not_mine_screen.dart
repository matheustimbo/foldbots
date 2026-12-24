import 'package:flutter/widgets.dart';

import '../../words/words.dart';
import '../not_ported.dart';

/// A bot in a folder that the owner did not choose: `NotMine.tsx`.
class NotMineScreen extends StatelessWidget {
  const NotMineScreen({super.key});

  @override
  Widget build(BuildContext context) => NotPorted(title: t.folderNotice.label, back: t.newBot.back);
}
