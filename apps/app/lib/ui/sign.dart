import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../words/words.dart';
import 'svg_path.dart';

/// What a paper tag tells of a bot.
enum SignKind {
  question('M5.4 5.6a2.2 2.2 0 1 1 3.2 2c-.7.4-1 .8-1 1.4M7.6 11.2h.01', SignColors.question),
  stopped('M7.5 3.6v4.6M7.5 11.2h.01', SignColors.stopped),
  finished('M4.4 7.8l2.3 2.3 4-4.6', SignColors.finished);

  const SignKind(this._mark, this._paper);
  final String _mark;
  final Color _paper;

  String get _word => switch (this) {
    question => t.home.question,
    stopped => t.home.stopped,
    finished => t.home.finished,
  };
}

/// What a row of the list says of its bot, at its end: always a word, with a paper tag. `Sign.tsx`.
class Sign extends StatelessWidget {
  const Sign(this.kind, {this.says, this.onSelected = false, super.key});
  final SignKind kind;

  /// Another word than the sign's own.
  final String? says;

  /// It is on the ground of the row that is open, or of the panel.
  final bool onSelected;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return _Marked(
      _TagPainter(kind),
      says ?? kind._word,
      color: switch (kind) {
        SignKind.question => color.question,
        SignKind.stopped => onSelected ? color.stoppedTalk : color.stopped,
        SignKind.finished => color.finished,
      },
    );
  }
}

/// At work, with a quarter of the ring drawn: the service does not say how far it is. In line: an empty ring.
class Ring extends StatelessWidget {
  const Ring(this.says, {required this.inLine, super.key});
  final String says;
  final bool inLine;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return _Marked(
      _RingPainter(track: color.ringTrack, arc: inLine ? null : color.working),
      says,
      color: inLine ? null : color.working,
    );
  }
}

class _Marked extends StatelessWidget {
  const _Marked(this.mark, this.says, {this.color});
  final CustomPainter mark;
  final String says;

  /// That of the text around it when null.
  final Color? color;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 6,
    children: [
      CustomPaint(size: const Size.square(15), painter: mark),
      Flexible(
        child: Text(says, style: TextStyles.noteStrong.copyWith(color: color), maxLines: 1),
      ),
    ],
  );
}

class _TagPainter extends CustomPainter {
  const _TagPainter(this.kind);
  final SignKind kind;

  @override
  void paint(Canvas canvas, Size size) => canvas
    ..drawPath(svgPath('M3.5 0H11.5Q15 0 15 3.5V10L10 15H3.5Q0 15 0 11.5V3.5Q0 0 3.5 0Z'), Paint()..color = kind._paper)
    ..drawPath(
      svgPath(kind._mark),
      Paint()
        ..color = SignColors.ink
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.9
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );

  @override
  bool shouldRepaint(_TagPainter old) => old.kind != kind;
}

class _RingPainter extends CustomPainter {
  const _RingPainter({required this.track, required this.arc});
  final Color track;
  final Color? arc;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = track
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    canvas.drawCircle(const Offset(7.5, 7.5), 5.8, paint);
    if (arc case final arc?) {
      canvas.drawPath(
        svgPath('M7.5 1.7A5.8 5.8 0 0 1 13.3 7.5'),
        paint
          ..color = arc
          ..strokeCap = StrokeCap.round,
      );
    }
  }

  @override
  bool shouldRepaint(_RingPainter old) => old.track != track || old.arc != arc;
}
