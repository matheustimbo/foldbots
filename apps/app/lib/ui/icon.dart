import 'package:flutter/widgets.dart';

import 'svg_path.dart';

/// The icons, on a 24 grid, drawn with round caps and joins: those of `apps/web/src/ui/Icon.tsx`.
enum Pic {
  acts('M4 6.5h10M4 12h7M4 17.5h5M14 16.5l2.6 2.6L21 13.5'),
  actions('M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 17h6m-3-3v6'),
  arrowLeft('M19 12H5M11 6l-6 6 6 6'),
  arrowUp('M12 19V5M6 11l6-6 6 6'),
  alert('M12 8v5M12 16.5v.1M12 3.5a8.5 8.5 0 1 1 0 17a8.5 8.5 0 1 1 0 -17z'),
  back('M15 5l-7 7 7 7'),
  bin('M4.5 6.5h15M9 6.5V4.2h6v2.3M6.5 6.5l.9 13.3h9.2l.9-13.3M10 10.5v5.5M14 10.5v5.5'),
  bot('M6 3.5h12A2.5 2.5 0 0 1 20.5 6v9L15 20.5H6A2.5 2.5 0 0 1 3.5 18V6A2.5 2.5 0 0 1 6 3.5ZM9 9.5v1.6M15 9.5v1.6'),
  check('M5 12.5l4.5 4.5L19 7.5'),
  chevronDown('M6 9l6 6 6-6'),
  chevronRight('M9 6l6 6-6 6'),
  chevronUp('M6 15l6-6 6 6'),
  clock('M12 3.3a8.7 8.7 0 1 1 0 17.4a8.7 8.7 0 1 1 0 -17.4zM12 7v5l3.4 2.2'),
  close('M6 6l12 12M18 6L6 18'),
  code('M8 6l-6 6 6 6m8-12 6 6-6 6'),
  computer(
    'M4.8 4h14.4a1.8 1.8 0 0 1 1.8 1.8v8.4a1.8 1.8 0 0 1 -1.8 1.8h-14.4a1.8 1.8 0 0 1 -1.8 -1.8v-8.4a1.8 1.8 0 0 1 1.8 -1.8zM12 16v4M8.5 20h7',
  ),
  device(
    'M6.6 4h10.8a2.6 2.6 0 0 1 2.6 2.6v10.8a2.6 2.6 0 0 1 -2.6 2.6h-10.8a2.6 2.6 0 0 1 -2.6 -2.6v-10.8a2.6 2.6 0 0 1 2.6 -2.6zM12 11.9v.2',
  ),
  die(
    'M7.4 4h9.2a3.4 3.4 0 0 1 3.4 3.4v9.2a3.4 3.4 0 0 1 -3.4 3.4h-9.2a3.4 3.4 0 0 1 -3.4 -3.4v-9.2a3.4 3.4 0 0 1 3.4 -3.4zM9 9v.1M15 9v.1M12 12v.1M9 15v.1M15 15v.1',
  ),
  drawer('M3 5h18v14H3zM9 5v14'),
  file('M7 3h7l5 5v12a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM14 3v5h5'),
  folder(
    'M3 7.5A1.8 1.8 0 0 1 4.8 5.7h4.4l2.2 2.5h7.8A1.8 1.8 0 0 1 21 10v7.2a1.8 1.8 0 0 1-1.8 1.8H4.8A1.8 1.8 0 0 1 3 17.2z',
  ),
  letter('M3 5h18v14H3zM3 6l9 7 9-7'),
  library('M4 5h4.5v14.5H4zM8.5 5H13v14.5H8.5zM14.7 6.2l3.6-1 3.3 13.6-3.7.9z'),
  link(
    'M10 14a4 4 0 0 0 5.7 0l3.2-3.2a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0l-3.2 3.2a4 4 0 0 0 5.7 5.7l1.2-1.2',
  ),
  lock(
    'M7.2 10.5h9.6a2.2 2.2 0 0 1 2.2 2.2v5.1a2.2 2.2 0 0 1 -2.2 2.2h-9.6a2.2 2.2 0 0 1 -2.2 -2.2v-5.1a2.2 2.2 0 0 1 2.2 -2.2zM8.2 10.5V8a3.8 3.8 0 0 1 7.6 0v2.5',
  ),
  minus('M6 12h12'),
  more('M5 12h.2M12 12h.2M19 12h.2'),
  network('M4 9.5a12 12 0 0 1 16 0M7.2 13a7.4 7.4 0 0 1 9.6 0M12 17.5v.2'),
  notebook('M5 5.5h14v10H5zM2.5 19h19'),
  pause('M8.5 5.5v13M15.5 5.5v13'),
  pencil('M4 20l1-4.2L16.2 4.6a1.7 1.7 0 0 1 2.4 0l.8.8a1.7 1.7 0 0 1 0 2.4L8.2 19zM14.2 6.6l3.2 3.2'),
  people(
    'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM3 20c0-3.5 2.7-6 6-6c3.3 0 6 2.5 6 6M16 4.5a3.5 3.5 0 0 1 0 6M17.5 14.5c2.2 0.8 3.5 2.9 3.5 5.5',
  ),
  phone(
    'M9.4 2.5h5.2a2.4 2.4 0 0 1 2.4 2.4v14.2a2.4 2.4 0 0 1 -2.4 2.4h-5.2a2.4 2.4 0 0 1 -2.4 -2.4v-14.2a2.4 2.4 0 0 1 2.4 -2.4zM11 18.4h2',
  ),
  play('M8 5.2v13.6L18.5 12z'),
  plus('M12 5v14M5 12h14'),
  send('M12 15V4m-5 5 5-5 5 5M4.5 15.5v3A1.5 1.5 0 0 0 6 20h12a1.5 1.5 0 0 0 1.5-1.5v-3'),
  sliders(
    'M4 8h9M19 8h1M16 5.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM4 16h1M11 16h9M8 13.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5z',
  ),
  star('M12 3l2.8 5.8 6.4.9-4.6 4.5 1.1 6.3-5.7-3-5.7 3 1.1-6.3-4.6-4.5 6.4-.9Z'),
  stop('M8 3h8l5 5v8l-5 5H8l-5-5V8zM12 7v6M12 16v.2'),
  strength('M13 3 5 13.5h6L10 21l8.5-11h-6z'),
  search('M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4'),
  tablet(
    'M6.9 3h10.2a2.4 2.4 0 0 1 2.4 2.4v13.2a2.4 2.4 0 0 1 -2.4 2.4h-10.2a2.4 2.4 0 0 1 -2.4 -2.4v-13.2a2.4 2.4 0 0 1 2.4 -2.4zM10.8 17.9h2.4',
  ),
  tasks('M8 4h9a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3zM8.5 12.2l2.5 2.5 4.7-5.2'),
  talk('M4 5h16v11.5H11L6.5 20v-3.5H4z'),
  theme('M12 3.3a8.7 8.7 0 1 1 0 17.4a8.7 8.7 0 1 1 0 -17.4z', filled: 'M12 3.3v17.4A8.7 8.7 0 0 0 12 3.3z'),
  tv(
    'M4.3 5h15.4a1.8 1.8 0 0 1 1.8 1.8v8.9a1.8 1.8 0 0 1 -1.8 1.8h-15.4a1.8 1.8 0 0 1 -1.8 -1.8v-8.9a1.8 1.8 0 0 1 1.8 -1.8zM7 20.5h10',
  ),
  update('M20.4 10.6A8.6 8.6 0 0 0 5.4 6.6L3.4 8.7M3.4 4v4.7h4.7M3.6 13.4a8.6 8.6 0 0 0 15 4l2-2.1M20.6 20v-4.7h-4.7');

  const Pic(this.path, {this.filled});
  final String path;

  /// What of it is filled in.
  final String? filled;
}

/// An icon in the colour of the text around it. It says nothing to a screen reader: the control it is in
/// has the words.
class PicIcon extends StatelessWidget {
  const PicIcon(this.pic, {this.size = 24, this.stroke = 2, this.color, super.key});
  final Pic pic;
  final double size;
  final double stroke;
  final Color? color;

  @override
  Widget build(BuildContext context) => CustomPaint(
    size: Size.square(size),
    painter: _PicPainter(pic, stroke, color ?? DefaultTextStyle.of(context).style.color!),
  );
}

/// Draws [pic] in [size], from the origin of [canvas], which it leaves in the measure of the icon.
void paintPic(Canvas canvas, Size size, Pic pic, {required Color color, double stroke = 2}) {
  canvas.scale(size.width / 24);
  final paint = Paint()
    ..color = color
    ..style = PaintingStyle.stroke
    ..strokeWidth = stroke
    ..strokeCap = StrokeCap.round
    ..strokeJoin = StrokeJoin.round;
  canvas.drawPath(svgPath(pic.path), paint);
  if (pic.filled case final filled?) {
    canvas.drawPath(svgPath(filled), Paint()..color = color);
  }
}

class _PicPainter extends CustomPainter {
  const _PicPainter(this.pic, this.stroke, this.color);
  final Pic pic;
  final double stroke;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) => paintPic(canvas, size, pic, color: color, stroke: stroke);

  @override
  bool shouldRepaint(_PicPainter old) => old.pic != pic || old.stroke != stroke || old.color != color;
}
