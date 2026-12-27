import 'package:flutter/widgets.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../theme/theme.dart';

const _bots = {
  FoldTheme.dark: FoldieLook(
    shape: FoldieShape.pebble,
    paint: FoldiePaint.leaf,
    eyes: FoldieEyes.line,
    mouth: FoldieMouth.none,
    cheek: FoldieCheek.plain,
    temperament: FoldieTemperament.calm,
  ),
  FoldTheme.blue: FoldieLook(
    shape: FoldieShape.kite,
    paint: FoldiePaint.sky,
    eyes: FoldieEyes.oval,
    mouth: FoldieMouth.smile,
    cheek: FoldieCheek.plain,
    temperament: FoldieTemperament.calm,
  ),
  FoldTheme.light: FoldieLook(
    shape: FoldieShape.ears,
    paint: FoldiePaint.peach,
    eyes: FoldieEyes.round,
    mouth: FoldieMouth.smile,
    cheek: FoldieCheek.plain,
    temperament: FoldieTemperament.calm,
  ),
};

/// The app in little in [theme], whatever theme the page is in: a bot, two lines of it, and the field.
class ThemePreview extends StatelessWidget {
  const ThemePreview(this.theme, {required this.bot, super.key});
  final FoldTheme theme;

  /// The bot, for who draws it to move it.
  final Widget Function(Widget still) bot;

  static const radius = BorderRadius.all(Radius.circular(20));

  @override
  Widget build(BuildContext context) {
    final color = theme.color;
    Widget line(double part) => FractionallySizedBox(
      widthFactor: part,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: color.text.withValues(alpha: 0.3),
          borderRadius: const BorderRadius.all(Radius.circular(3)),
        ),
        child: const SizedBox(height: 5),
      ),
    );
    return AspectRatio(
      aspectRatio: 0.7,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: color.listBackground,
          borderRadius: radius,
          border: Border.all(color: const Color(0x3A929DB4)),
          boxShadow: const [BoxShadow(color: Color(0x11000000), offset: Offset(0, 3), blurRadius: 8)],
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 13),
          child: Column(
            children: [
              Expanded(
                child: Center(
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    child: bot(
                      FoldieStill(look: _bots[theme]!, state: FoldieState.idle, name: '', size: 47, decorative: true),
                    ),
                  ),
                ),
              ),
              line(0.75),
              const SizedBox(height: 8),
              line(0.5),
              const SizedBox(height: 12),
              const SizedBox(
                height: 19,
                width: double.infinity,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: Color(0x2E8999B1),
                    borderRadius: BorderRadius.all(Radius.circular(15)),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
