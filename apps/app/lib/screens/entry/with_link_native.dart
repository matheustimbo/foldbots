import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../way_in/letters.dart';
import '../way_in/link_letter.dart';
import '../way_in/way_scope.dart';

/// What the door says, and under it the place for a link, which is the one way back into an app. [barred]: why this device
/// is not in. Without it, nothing answers.
Widget withLink(BuildContext context, Widget letter, {EntryBarred? barred}) {
  final way = WayScope.maybeOf(context);
  if (way == null) return letter;
  final said = barred?.why == BarredHere.notKept ? const NotKeptLetter() : letter;
  final needsLink = switch (barred?.why) {
    // It gets in by the same link, later.
    BarredByService(refusal: EntryRefusalKnown.tooManyDevices || EntryRefusalKnown.tooManyAttempts) => false,
    // Who was in waits for the computer. Who has only an address that a link gave may have the wrong one.
    null => !way.wasIn,
    _ => true,
  };
  return needsLink ? Letters([said, LinkLetter(onUse: way.use, typed: way.typed)]) : said;
}

/// Whether the owner has something written in the field that [withLink] shows while nothing answers. Then the page stays as
/// the app tries again: what is being written would lose its place, and its keyboard, at each try.
bool isWritingLink(BuildContext context) {
  final way = WayScope.maybeOf(context);
  return way != null && !way.wasIn && way.typed.text.isNotEmpty;
}
