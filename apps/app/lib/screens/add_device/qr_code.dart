import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../words/words.dart';

/// The link as a code to point a camera at: dark on white in every theme, with the white around it that a camera needs.
class QrCode extends StatelessWidget {
  const QrCode(this.rows, {required this.size, super.key});

  /// As `qrSquare` gives them.
  final List<List<bool>> rows;
  final double size;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    image: true,
    label: t.link.code,
    // It is drawn once, and not at each second of the time beside it.
    child: RepaintBoundary(
      child: CustomPaint(
        size: Size.square(size),
        painter: QrPainter(rows, line: context.fold == FoldTheme.light ? context.talk.border : null),
      ),
    ),
  );
}

class QrPainter extends CustomPainter {
  const QrPainter(this.rows, {required this.line});
  final List<List<bool>> rows;

  /// Around it, on a ground as light as its own.
  final Color? line;

  static const _radius = Radius.circular(14);

  @override
  void paint(Canvas canvas, Size size) {
    final all = Offset.zero & size;
    canvas.drawRRect(RRect.fromRectAndRadius(all, _radius), Paint()..color = const Color(0xFFFFFFFF));
    final dark = Paint()
      ..color = const Color(0xFF18171A)
      // The squares of a line touch: with soft edges, a camera would see light between them.
      ..isAntiAlias = false;
    final square = size.width / (rows.length + 2 * qrMargin);
    for (final (y, row) in rows.indexed) {
      for (var x = 0; x < row.length; x++) {
        if (!row[x]) continue;
        final from = x;
        while (x + 1 < row.length && row[x + 1]) {
          x++;
        }
        canvas.drawRect(
          Rect.fromLTWH((qrMargin + from) * square, (qrMargin + y) * square, (x + 1 - from) * square, square),
          dark,
        );
      }
    }
    if (line case final line?) {
      canvas.drawRRect(
        RRect.fromRectAndRadius(all.inflate(0.5), _radius),
        Paint()
          ..color = line
          ..style = PaintingStyle.stroke,
      );
    }
  }

  @override
  bool shouldRepaint(QrPainter old) => !identical(old.rows, rows) || old.line != line;
}
