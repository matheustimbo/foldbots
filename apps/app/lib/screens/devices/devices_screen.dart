import 'package:flutter/widgets.dart';

import '../../words/words.dart';
import '../not_ported.dart';

/// The devices that can open the app: `Devices.tsx`.
class DevicesScreen extends StatelessWidget {
  const DevicesScreen({super.key});

  @override
  Widget build(BuildContext context) => NotPorted(title: t.devices.title, back: t.devices.back);
}
