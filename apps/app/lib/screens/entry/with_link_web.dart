import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

/// In a browser the owner opens the link itself: the door has nothing to add to what it says.
Widget withLink(BuildContext context, Widget letter, {EntryBarred? barred}) => letter;

Widget withWayBack(BuildContext context, Widget letter, {required bool entering}) => letter;

bool isWritingLink(BuildContext context) => false;
