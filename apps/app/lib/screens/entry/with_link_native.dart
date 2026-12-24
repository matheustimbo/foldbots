import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../words/native_pt_br.dart';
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
    // Who was in waits for the computer, or asks for the place of another link. Who has only an address that a link gave may
    // have the wrong one.
    null => !way.wasIn,
    _ => true,
  };
  final askForLink = barred == null && way.wasIn ? way.askForLink : null;
  return Letters([
    said,
    if (needsLink) LinkLetter(onUse: way.use, typed: way.typed),
    if (askForLink != null) UnderLetters(nativeWords.anotherLink, onPress: askForLink),
    ..._back(way),
  ]);
}

/// [letter], which asks for the name of this device, and under it the way back from the link. Once the device is
/// [entering] there is none: the link may be used by now.
Widget withWayBack(BuildContext context, Widget letter, {required bool entering}) {
  final way = WayScope.maybeOf(context);
  return way == null ? letter : Letters([letter, if (!entering) ..._back(way)]);
}

List<Widget> _back(WayScope way) => [
  if (way case WayScope(:final goBack?) when way.canGoBack?.call() ?? false) UnderLetters.back(onPress: goBack),
];

/// Whether the page of [withLink] stays while the app tries again. With something written in its field, what is being written
/// would lose its place, and its keyboard, at each try. With a button for another way in, the button would be gone for as
/// long as a computer that is off takes to not answer, which is nearly all the time.
bool staysAtDoor(BuildContext context) {
  final way = WayScope.maybeOf(context);
  if (way == null) return false;
  if (!way.wasIn && way.typed.text.isNotEmpty) return true;
  final hasButton = way.wasIn && way.askForLink != null || (way.canGoBack?.call() ?? false);
  return hasButton && (way.isUnanswered?.call() ?? false);
}
