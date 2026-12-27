import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

DateTime? _last;

/// A light tap under the finger: what the owner sent, answered or chose was taken. None with less motion, and one at
/// most for what comes together.
void tapBack(BuildContext context) {
  if (Motion.isReduced(context)) return;
  final now = DateTime.now();
  if (_last case final last? when now.difference(last) < const Duration(milliseconds: 80)) return;
  _last = now;
  unawaited(HapticFeedback.lightImpact());
}
