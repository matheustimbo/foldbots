import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../theme/theme.dart';

/// A folder of the owner's, by the names on the way to it.
class FolderTrail extends StatelessWidget {
  const FolderTrail(this.path, {super.key});
  final FolderPath path;

  @override
  Widget build(BuildContext context) => Text.rich(trailOf(context, path));
}

/// The same, inside a sentence.
TextSpan trailOf(BuildContext context, FolderPath path) => TextSpan(
  children: [
    for (final (i, name) in namesIn(path).indexed) ...[
      // A line may end after the sign.
      if (i > 0)
        TextSpan(
          text: '\u203a\u200b',
          style: TextStyle(color: context.talk.support, letterSpacing: 5),
        ),
      TextSpan(text: isolate(displayName(name))),
    ],
  ],
);

/// As a label reads it.
String spokenPath(FolderPath path) => namesIn(path).map(displayName).join(', ');

/// As one text, where there is no room for a [FolderTrail].
String writtenPath(FolderPath path) => namesIn(path).map((name) => isolate(displayName(name))).join('\u00a0\u203a ');
