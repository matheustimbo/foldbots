import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';

import 'peek.dart';

/// What a screen reader says as [text] changes, and nobody sees. Null: nothing. A page that is only looked at says nothing.
class Aloud extends StatefulWidget {
  const Aloud(this.text, {super.key});
  final String? text;

  @override
  State<Aloud> createState() => _AloudState();
}

class _AloudState extends State<Aloud> {
  @override
  void didUpdateWidget(Aloud old) {
    super.didUpdateWidget(old);
    final text = widget.text;
    // Android reads the live region below, and wants no announcement. The others take the announcement.
    if (text == null || text == old.text || Peek.on(context) || !MediaQuery.supportsAnnounceOf(context)) return;
    unawaited(SemanticsService.sendAnnouncement(View.of(context), text, Directionality.of(context)));
  }

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: !MediaQuery.supportsAnnounceOf(context),
    label: widget.text,
    // One with no size is left out of what is read.
    child: const SizedBox.square(dimension: 1),
  );
}
