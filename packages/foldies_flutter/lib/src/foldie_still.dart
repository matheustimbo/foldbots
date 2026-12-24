import 'package:flutter/widgets.dart';

import 'engine/drawing.dart';
import 'engine/engine.dart';
import 'engine/look.dart';
import 'foldie.dart';
import 'generated/keys.g.dart';
import 'generated/look.g.dart';
import 'painter.dart';
import 'strings_pt_br.dart';

/// A still frame depends only on the state, the temperament and the size class.
final _frames = <(FoldieState, FoldieTemperament, bool), Frame>{};
Frame _stillFrame(FoldieState state, FoldieTemperament temperament, double size) =>
    _frames[(state, temperament, size <= smallSize)] ??= stillFrame(state, temperament, size);

/// A face that never moves: the state's still frame, painted once. It keeps no engine, joins no
/// loop and takes no reactions or gestures, so a long list of them costs only its painting.
class FoldieStill extends StatelessWidget {
  const FoldieStill({
    super.key,
    required this.look,
    required this.state,
    required this.name,
    required this.size,
    this.decorative = false,
    this.strings = ptBR,
  });

  final FoldieLook look;
  final FoldieState state;
  final String name;

  /// Edge of the square, in logical px.
  final double size;
  final bool decorative;
  final FoldieStrings strings;

  @override
  Widget build(BuildContext context) => labelled(
    CustomPaint(size: Size.square(size), painter: _StillPainter(look, state, size)),
    name: name,
    state: state,
    decorative: decorative,
    strings: strings,
  );
}

class _StillPainter extends CustomPainter {
  const _StillPainter(this.look, this.state, this.asked);

  final FoldieLook look;
  final FoldieState state;

  /// The size asked for, which decides what a face shows, however little room it got.
  final double asked;

  @override
  void paint(Canvas canvas, Size size) {
    final drawing = Drawing(look, small: mouthless(asked))
      ..draw(_stillFrame(state, look.temperament, asked));
    paintFoldie(canvas, size.width, drawing);
  }

  @override
  bool shouldRepaint(_StillPainter old) =>
      look != old.look || state != old.state || asked != old.asked;
}
