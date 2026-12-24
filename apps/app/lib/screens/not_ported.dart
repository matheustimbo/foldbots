import 'package:flutter/widgets.dart';

import '../routes/router.dart';
import '../ui/page_frame.dart';

/// Where a screen of the React app goes, until its thread ports it: its header, with the way back.
class NotPorted extends StatelessWidget {
  const NotPorted({required this.title, required this.back, super.key});
  final String title;
  final String back;

  @override
  Widget build(BuildContext context) =>
      PageFrame(title: title, back: back, onBack: RouterScope.of(context).up, child: const SizedBox.shrink());
}
