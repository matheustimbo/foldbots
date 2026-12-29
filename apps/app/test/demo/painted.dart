import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show Alignment;

/// A made-up picture as a PNG, with something at each corner, so that one that is cut or turned shows it. In a widget
/// test it is called inside `tester.runAsync`.
Future<Uint8List> painted(int width, int height, {Color ground = const Color(0xFF1F6F5C)}) async {
  final recorder = PictureRecorder();
  final (w, h) = (width.toDouble(), height.toDouble());
  final canvas = Canvas(recorder)..drawRect(Offset.zero & Size(w, h), Paint()..color = ground);
  final r = (w < h ? w : h) / 7;
  for (final (at, color) in const [
    (Alignment.topLeft, Color(0xFFFFC857)),
    (Alignment.topRight, Color(0xFFE9724C)),
    (Alignment.bottomLeft, Color(0xFF9BC1BC)),
    (Alignment.bottomRight, Color(0xFFF4F1DE)),
  ]) {
    canvas.drawCircle(at.alongSize(Size(w - 2 * r, h - 2 * r)) + Offset(r, r), r * 0.8, Paint()..color = color);
  }
  for (var i = 0; i < 3; i++) {
    canvas.drawRRect(
      RRect.fromLTRBR(
        w * 0.3,
        h * (0.3 + i * 0.16),
        w * (0.7 - i * 0.1),
        h * (0.38 + i * 0.16),
        Radius.circular(r / 4),
      ),
      Paint()..color = const Color(0xFFFFFFFF),
    );
  }
  final image = await recorder.endRecording().toImage(width, height);
  final bytes = await image.toByteData(format: ImageByteFormat.png);
  image.dispose();
  return bytes!.buffer.asUint8List();
}
