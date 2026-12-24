import 'package:flutter/widgets.dart';

import '../../words/words.dart';
import '../not_ported.dart';

/// The theme: `Look.tsx`.
class LookScreen extends StatelessWidget {
  const LookScreen({super.key});

  @override
  Widget build(BuildContext context) => NotPorted(title: t.settings.look, back: t.devices.back);
}
