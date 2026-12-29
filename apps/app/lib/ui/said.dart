import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../theme/theme.dart';

/// Text a bot, the service or the owner chose: its direction comes from its own first letter, and not
/// from the app's words around it.
class Said extends StatelessWidget {
  const Said(this.text, {this.style, this.lines, this.align, super.key}) : bot = null, beside = null;

  /// A bot by what it does, when its owner said so, and then its name, smaller. Else by its name.
  Said.bot(Bot this.bot, {this.style, this.lines, this.beside, super.key}) : text = bot.job ?? bot.name, align = null;

  final String text;
  final Bot? bot;
  final TextStyle? style;

  /// The most lines it takes: the rest is cut with "…". Null: as many as it needs.
  final int? lines;

  final TextAlign? align;

  /// The name after the job. [TextStyles.aside] in the theme's faint colour when null.
  final TextStyle? beside;

  /// Between the job and the name, over the space there.
  static const _apart = 3.0;

  @override
  Widget build(BuildContext context) {
    final job = bot?.job;
    final aside = beside ?? TextStyles.aside.copyWith(color: context.fold.color.faint);
    return Text.rich(
      job == null
          ? TextSpan(text: text)
          : TextSpan(
              text: '\u2068$job\u2069',
              children: [
                const TextSpan(
                  text: ' ',
                  style: TextStyle(letterSpacing: _apart),
                ),
                TextSpan(text: '\u2068${bot!.name}\u2069', style: aside),
              ],
            ),
      style: style,
      textAlign: align,
      maxLines: lines,
      overflow: lines == null ? null : TextOverflow.ellipsis,
      textDirection: directionOf(text) ?? Directionality.of(context),
    );
  }
}

final _strong = RegExp(r'\p{L}', unicode: true);
final _rightToLeft = RegExp(
  r'[\p{Script=Hebrew}\p{Script=Arabic}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}\p{Script=Adlam}]',
  unicode: true,
);

/// The direction of the first letter that has one, or null when none has.
TextDirection? directionOf(String text) {
  final first = _strong.firstMatch(text)?[0];
  if (first == null) return null;
  return _rightToLeft.hasMatch(first) ? TextDirection.rtl : TextDirection.ltr;
}
